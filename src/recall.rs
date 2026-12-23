//! Opt-in companion. The normal CLI never opens this store.
use crate::filters::is_newline;
use std::fs::{self, File, OpenOptions};
use std::io::{self, IsTerminal, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

const LIMIT: usize = 1024 * 1024;
const SLOTS: usize = 8;
const TTL: Duration = Duration::from_secs(86400);
const USAGE: &str = "tapas-recall [--hint] <failures|changed> <pytest [-q|-v] [--color=no]|cargo test>\ntapas-recall list [--contains LITERAL] | purge | <show|stdout|stderr|delete> ID\ntapas-recall search <ID|--latest-match> LITERAL";

pub fn main_entry() -> i32 {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let hint = args.first().is_some_and(|s| s == "--hint");
    let args = &args[usize::from(hint)..];
    let Some(action) = args.first().and_then(|s| s.to_str()) else {
        eprintln!("{USAGE}");
        return 2;
    };
    if hint && !matches!(action, "failures" | "changed") {
        eprintln!("{USAGE}");
        return 2;
    }
    let mut out = io::stdout().lock();
    let mut err = io::stderr().lock();
    let result = match (action, &args[1..]) {
        ("--help" | "-h", []) => writeln!(out, "{USAGE}").map(|_| 0),
        ("failures" | "changed", cmd) if eligible(cmd) => {
            let mut saved = None;
            let report = crate::process::run_observed(
                cmd,
                &mut out,
                &mut err,
                Default::default(),
                |report, stdout, stderr| {
                    let selected = if action == "failures" {
                        report.exit_code != 0
                    } else {
                        report.changed
                    };
                    if selected && stdout.len() <= LIMIT && stderr.len() <= LIMIT {
                        // Recording must never change child status or write to either child stream.
                        saved = Store::open_with_retries(24)
                            .and_then(|s| s.save(report.exit_code, stdout, stderr))
                            .ok();
                    }
                },
            );
            if hint
                && err.is_terminal()
                && let Some(id) = saved
            {
                let _ = writeln!(err, "\ntapas-recall show {id}");
            }
            report.map(|report| report.exit_code)
        }
        ("list", [flag, term]) if flag == "--contains" && valid_term(term) => Store::open()
            .and_then(|s| s.read(action, None, Some(term.as_bytes()), &mut out))
            .map(|_| 0),
        ("search", [flag, term]) if flag == "--latest-match" && valid_term(term) => Store::open()
            .and_then(|s| s.read(action, None, Some(term.as_bytes()), &mut out))
            .map(|_| 0),
        ("search", [id, term]) if id.to_str().is_some_and(valid_id) && valid_term(term) => {
            Store::open()
                .and_then(|s| s.read(action, id.to_str(), Some(term.as_bytes()), &mut out))
                .map(|_| 0)
        }
        ("list" | "purge", []) => Store::open()
            .and_then(|s| s.read(action, None, None, &mut out))
            .map(|_| 0),
        ("show" | "stdout" | "stderr" | "delete", [id]) if id.to_str().is_some_and(valid_id) => {
            Store::open()
                .and_then(|s| s.read(action, id.to_str(), None, &mut out))
                .map(|_| 0)
        }
        _ => {
            let _ = writeln!(err, "{USAGE}");
            return 2;
        }
    };
    match result {
        Ok(code) => code,
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => 128 + libc::SIGPIPE,
        Err(e) => {
            let _ = writeln!(err, "tapas-recall: {e}");
            crate::process::LaunchError::exit_code(&e).unwrap_or(1)
        }
    }
}

fn eligible(cmd: &[std::ffi::OsString]) -> bool {
    let verbosity = |arg: &std::ffi::OsString| arg == "-q" || arg == "-v";
    match cmd {
        [p] => p == "pytest",
        [p, a] if p == "pytest" => verbosity(a) || a == "--color=no",
        [p, a, b] if p == "pytest" => {
            (verbosity(a) && b == "--color=no") || (a == "--color=no" && verbosity(b))
        }
        [p, a] => p == "cargo" && a == "test",
        _ => false,
    }
}

fn valid_term(term: &std::ffi::OsStr) -> bool {
    (1..=128).contains(&term.len()) && !term.as_bytes().contains(&b'\n')
}

fn valid_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

struct Store {
    root: PathBuf,
    _lock: File,
    entries: Vec<(SystemTime, String)>,
    expired: Vec<String>,
}

impl Store {
    fn open() -> io::Result<Self> {
        Self::open_with_retries(0)
            .map_err(|e| io::Error::new(e.kind(), format!("capture store unavailable: {e}")))
    }

    fn open_with_retries(mut retries: usize) -> io::Result<Self> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or(io::ErrorKind::InvalidInput)?;
        let home = home.canonicalize()?;
        // SAFETY: geteuid has no preconditions.
        let uid = unsafe { libc::geteuid() };
        let meta = home.metadata()?;
        if meta.uid() != uid || meta.mode() & 0o022 != 0 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let root = home.join(".tapas-recall");
        match fs::DirBuilder::new().mode(0o700).create(&root) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
        let lock = File::options()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
            .open(&root)?;
        let meta = lock.metadata()?;
        if meta.uid() != uid || meta.mode() & 0o077 != 0 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        // Concurrent test runs often finish together. Only writers wait, and
        // only for the lock, so a failed save can never be repeated.
        loop {
            match lock.try_lock() {
                Ok(()) => break,
                Err(fs::TryLockError::WouldBlock) if retries > 0 => {
                    retries -= 1;
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(error) => return Err(error.into()),
            }
        }
        let mut entries = Vec::new();
        let mut expired = Vec::new();
        for entry in fs::read_dir(&root)? {
            let entry = entry?;
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !name.strip_prefix("capture-").is_some_and(valid_id) && name != ".capture.pending" {
                continue;
            }
            let meta = fs::symlink_metadata(entry.path())?;
            if !meta.is_file() || meta.uid() != uid || meta.mode() & 0o077 != 0 || meta.nlink() != 1
            {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!("unsafe store entry {name}"),
                ));
            }
            let modified = meta.modified()?;
            if name == ".capture.pending" || modified.elapsed().unwrap_or(TTL) >= TTL {
                fs::remove_file(entry.path())?;
                if let Some(id) = name.strip_prefix("capture-") {
                    expired.push(id.to_owned());
                }
            } else {
                entries.push((modified, name));
            }
        }
        entries.sort_unstable();
        Ok(Self {
            root,
            _lock: lock,
            entries,
            expired,
        })
    }

    fn save(&self, status: i32, stdout: &[u8], stderr: &[u8]) -> io::Result<String> {
        if self.entries.len() > SLOTS {
            return Err(io::Error::other("store full, delete a capture or purge"));
        }
        let mut nonce = [0u8; 16];
        File::open("/dev/urandom")?.read_exact(&mut nonce)?;
        let id = format!("{:032x}", u128::from_le_bytes(nonce));
        let target = self.root.join(format!("capture-{id}"));
        if target.try_exists()? {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let pending = self.root.join(".capture.pending");
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&pending)?;
        let result = (|| {
            file.write_all(b"TPR1")?;
            file.write_all(&status.to_le_bytes())?;
            file.write_all(&(stdout.len() as u32).to_le_bytes())?;
            file.write_all(&(stderr.len() as u32).to_le_bytes())?;
            file.write_all(stdout)?;
            file.write_all(stderr)?;
            file.sync_all()?;
            fs::rename(&pending, target)?;
            for (_, name) in self
                .entries
                .iter()
                .take(self.entries.len().saturating_sub(SLOTS - 1))
            {
                fs::remove_file(self.root.join(name))?;
            }
            Ok(id)
        })();
        if result.is_err() {
            let _ = fs::remove_file(pending);
        }
        result
    }

    fn read(
        self,
        action: &str,
        id: Option<&str>,
        term: Option<&[u8]>,
        out: &mut dyn Write,
    ) -> io::Result<()> {
        let mut metadata = Vec::new();
        for (_, name) in self.entries.iter().rev() {
            let key = name.strip_prefix("capture-").unwrap();
            if id.is_some_and(|id| id != key) {
                continue;
            }
            let path = self.root.join(name);
            if action == "delete" || action == "purge" {
                fs::remove_file(path)?;
                if id.is_some() {
                    return Ok(());
                }
                continue;
            }
            let (mut file, status, a, b) = match open_record(path) {
                Ok(record) => record,
                Err(problem) if action == "list" => {
                    writeln!(metadata, "{key} error={problem}")?;
                    continue;
                }
                Err(problem) if id.is_none() => {
                    return Err(io::Error::other(format!("{problem} capture {key}")));
                }
                Err(problem) => return Err(io::Error::other(format!("{problem} capture"))),
            };
            if action == "list" && term.is_none() {
                writeln!(metadata, "{key} exit={status} stdout={a} stderr={b}")?;
                continue;
            }
            let mut data = vec![0; a + b];
            file.read_exact(&mut data)?;
            let (stdout, stderr) = data.split_at(a);
            if id.is_none()
                && let Some(term) = term
            {
                if crate::filters::find_subslice(stdout, term).is_none()
                    && crate::filters::find_subslice(stderr, term).is_none()
                {
                    continue;
                }
                if action == "list" {
                    writeln!(metadata, "{key} exit={status} stdout={a} stderr={b}")?;
                    continue;
                }
                writeln!(metadata, "capture={key}")?;
            }
            // The snapshot is complete. A slow output pipe must not hold
            // the store lock while another test run tries to save.
            drop(file);
            drop(self);
            if let Some(term) = term {
                out.write_all(&metadata)?;
                return search(stdout, stderr, term, out);
            }
            return match action {
                "stdout" => out.write_all(stdout),
                "stderr" => out.write_all(stderr),
                _ => {
                    writeln!(out, "exit={status}")?;
                    for (label, stream) in [("stdout", stdout), ("stderr", stderr)] {
                        let preview = &stream[..stream.len().min(1024)];
                        writeln!(
                            out,
                            "{label} ({}/{} bytes): {}",
                            preview.len(),
                            stream.len(),
                            preview.escape_ascii()
                        )?;
                    }
                    Ok(())
                }
            };
        }
        if let Some(id) = id {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                if self.expired.iter().any(|key| key == id) {
                    "expired capture"
                } else {
                    "unknown capture"
                },
            ));
        }
        drop(self);
        if action == "search" {
            return writeln!(out, "no matching lines");
        }
        out.write_all(&metadata)
    }
}

fn open_record(path: PathBuf) -> Result<(File, i32, usize, usize), &'static str> {
    let mut file = File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| "unavailable")?;
    let mut header = [0; 16];
    file.read_exact(&mut header).map_err(|e| match e.kind() {
        io::ErrorKind::UnexpectedEof => "incomplete",
        _ => "unavailable",
    })?;
    let status = i32::from_le_bytes(header[4..8].try_into().unwrap());
    let a = u32::from_le_bytes(header[8..12].try_into().unwrap()) as usize;
    let b = u32::from_le_bytes(header[12..].try_into().unwrap()) as usize;
    if &header[..4] != b"TPR1" || a > LIMIT || b > LIMIT {
        return Err("corrupt");
    }
    let size = file.metadata().map_err(|_| "unavailable")?.len();
    match size.cmp(&((16 + a + b) as u64)) {
        std::cmp::Ordering::Less => Err("incomplete"),
        std::cmp::Ordering::Greater => Err("corrupt"),
        std::cmp::Ordering::Equal => Ok((file, status, a, b)),
    }
}

fn search(stdout: &[u8], stderr: &[u8], term: &[u8], out: &mut dyn Write) -> io::Result<()> {
    const MAX_LINES: usize = 4;
    const CONTEXT: usize = 48;
    let mut found = false;
    for (label, stream) in [("stdout", stdout), ("stderr", stderr)] {
        let mut count = 0;
        for (index, line) in stream.split(is_newline).enumerate() {
            let Some(pos) = crate::filters::find_subslice(line, term) else {
                continue;
            };
            found = true;
            count += 1;
            if count > MAX_LINES {
                continue;
            }
            let start = pos.saturating_sub(CONTEXT);
            let end = (pos + term.len() + CONTEXT).min(line.len());
            let before = if start > 0 { "..." } else { "" };
            let after = if end < line.len() { "..." } else { "" };
            writeln!(
                out,
                "{label}:{}: {before}{}{after}",
                index + 1,
                line[start..end].escape_ascii()
            )?;
        }
        if count > MAX_LINES {
            writeln!(out, "{label}: {} more matching lines", count - MAX_LINES)?;
        }
    }
    if !found {
        writeln!(out, "no matching lines")?;
    }
    Ok(())
}
