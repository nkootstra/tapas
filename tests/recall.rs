#![cfg(feature = "recall")]

use std::fs;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "tapas-recall-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        let pytest = path.join("pytest");
        fs::write(
            &pytest,
            b"#!/bin/sh\necho run >> count\n/bin/cat out\n/bin/cat err >&2\nexit 1\n",
        )
        .unwrap();
        fs::set_permissions(pytest, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(path.join("out"),b"F\n>   assert n == 2\nE   assert 1 == 2\n\ntest.py:3: AssertionError\nFAILED test.py::test_n\n1 failed in 0.01s\n").unwrap();
        fs::write(path.join("err"), b"").unwrap();
        Self(path)
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_tapas-recall"));
        command
            .current_dir(&self.0)
            .env_clear()
            .env("HOME", &self.0)
            .env("PATH", &self.0)
            .args(args);
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn recover_a_compacted_failure_without_repeating_the_command() {
    let home = Home::new();
    let run = home.run(&["failures", "pytest", "-q"]);
    assert_eq!(run.status.code(), Some(1));
    let raw = fs::read(home.0.join("out")).unwrap();
    assert!(run.stdout.len() < raw.len() && run.stdout.windows(9).any(|s| s == b"test.py:3"));
    let listing = String::from_utf8(home.run(&["list"]).stdout).unwrap();
    let id = listing.split_whitespace().next().unwrap();
    assert_eq!(home.run(&["stdout", id]).stdout, raw);
    assert_eq!(fs::read(home.0.join("count")).unwrap(), b"run\n");
    assert!(home.run(&["delete", id]).status.success());
    assert!(!home.run(&["stdout", id]).status.success());
}

#[test]
fn colorless_pytest_capture_preserves_arguments_and_rejects_extra_options() {
    let home = Home::new();
    fs::write(
        home.0.join("pytest"),
        b"#!/bin/sh\nprintf '%s\\n' \"$@\" >> args\n/bin/cat out\nexit 1\n",
    )
    .unwrap();
    let rejected = home.run(&["failures", "pytest", "--color=no", "-s"]);
    assert_eq!(rejected.status.code(), Some(2));
    assert!(!home.0.join("args").exists());

    for options in [
        &["--color=no"][..],
        &["-q", "--color=no"],
        &["--color=no", "-v"],
    ] {
        let run = home.run(&[&["failures", "pytest"][..], options].concat());
        assert_eq!(run.status.code(), Some(1));
    }
    let list = String::from_utf8(home.run(&["list"]).stdout).unwrap();
    assert_eq!(list.lines().count(), 3);
    assert_eq!(
        fs::read(home.0.join("args")).unwrap(),
        b"--color=no\n-q\n--color=no\n--color=no\n-v\n"
    );
}

#[test]
fn failure_capture_keeps_exact_streams_and_escapes_preview_controls() {
    let home = Home::new();
    fs::write(home.0.join("err"), b"\x1b[2J\xff\0").unwrap();
    let run = home.run(&["failures", "pytest"]);
    assert_eq!(run.stderr, b"\x1b[2J\xff\0");
    let list = String::from_utf8(home.run(&["list"]).stdout).unwrap();
    let id = list.split_whitespace().next().unwrap();
    assert_eq!(home.run(&["stderr", id]).stdout, b"\x1b[2J\xff\0");
    let preview = home.run(&["show", id]);
    assert!(preview.status.success());
    assert!(!preview.stdout.contains(&27));
    assert!(preview.stdout.windows(4).any(|s| s == b"\\x1b"));
}

#[test]
fn unsafe_storage_never_changes_child_status_or_writes_through_links() {
    let home = Home::new();
    let target = home.0.join("other");
    fs::DirBuilder::new().mode(0o700).create(&target).unwrap();
    std::os::unix::fs::symlink(&target, home.0.join(".tapas-recall")).unwrap();
    let output = home.run(&["failures", "pytest"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.starts_with(b">   assert"));
    assert!(output.stderr.is_empty());
    assert_eq!(fs::read_dir(target).unwrap().count(), 0);
    let list = home.run(&["list"]);
    assert!(!list.status.success());
    assert!(
        list.stderr
            .starts_with(b"tapas-recall: capture store unavailable")
    );
}

#[test]
fn skip_unchanged_output_in_changed_mode_and_oversized_failures() {
    let home = Home::new();
    fs::write(home.0.join("out"), b"unknown\n").unwrap();
    for (mode, data) in [
        ("changed", b"unknown\0".to_vec()),
        ("failures", vec![b'x'; 1024 * 1024 + 1]),
    ] {
        fs::write(home.0.join("err"), data).unwrap();
        assert_eq!(home.run(&[mode, "pytest"]).status.code(), Some(1));
        assert!(!home.0.join(".tapas-recall").exists());
    }
}

#[test]
fn history_evicts_oldest_expires_on_access_and_purges() {
    use std::time::{Duration, SystemTime};
    let home = Home::new();
    let root = home.0.join(".tapas-recall");
    let capture = || {
        assert_eq!(
            home.run(&["changed", "pytest", "-q"]).status.code(),
            Some(1)
        )
    };
    capture();
    let first = fs::read_dir(&root).unwrap().next().unwrap().unwrap().path();

    fs::File::options()
        .write(true)
        .open(&first)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(90000))
        .unwrap();
    let id = first
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .strip_prefix("capture-")
        .unwrap();
    let expired = home.run(&["show", id]);
    assert_eq!(expired.stderr, b"tapas-recall: expired capture\n");
    assert!(!first.exists());
    assert_eq!(
        home.run(&["show", id]).stderr,
        b"tapas-recall: unknown capture\n"
    );
    for _ in 0..9 {
        capture();
    }
    assert_eq!(
        String::from_utf8(home.run(&["list"]).stdout)
            .unwrap()
            .lines()
            .count(),
        8
    );
    assert!(home.run(&["purge"]).status.success());
    assert_eq!(fs::read_dir(root).unwrap().count(), 0);
}

#[test]
fn paused_retrieval_does_not_prevent_saving_another_failure() {
    use std::io::Read;
    use std::process::Stdio;

    let home = Home::new();
    let original = vec![b'x'; 1024 * 1024];
    fs::write(home.0.join("out"), &original).unwrap();
    assert_eq!(home.run(&["failures", "pytest"]).status.code(), Some(1));
    let list = String::from_utf8(home.run(&["list"]).stdout).unwrap();
    let id = list.split_whitespace().next().unwrap();
    let mut reader = home
        .command(&["stdout", id])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    // Read one byte to synchronize, then leave the output pipe full.
    let mut first = [0];
    reader
        .stdout
        .as_mut()
        .unwrap()
        .read_exact(&mut first)
        .unwrap();
    assert!(reader.try_wait().unwrap().is_none());

    fs::write(home.0.join("out"), b"second failure").unwrap();
    let second = home.run(&["failures", "pytest"]);
    let rest = reader.wait_with_output().unwrap();
    assert!(rest.status.success());
    assert_eq!(first[0], original[0]);
    assert_eq!(rest.stdout, original[1..]);
    assert_eq!(second.status.code(), Some(1));
    let saved = home.run(&["list", "--contains", "second failure"]);
    assert!(saved.status.success() && !saved.stdout.is_empty());
}

#[test]
fn locked_store_skips_capture_then_cleans_interrupted_write_on_next_access() {
    let home = Home::new();
    let root = home.0.join(".tapas-recall");
    assert!(home.run(&["list"]).status.success());
    let lock = fs::File::open(&root).unwrap();
    lock.lock().unwrap();
    let pending = root.join(".capture.pending");
    fs::write(&pending, b"partial").unwrap();
    fs::set_permissions(&pending, fs::Permissions::from_mode(0o600)).unwrap();
    let run = home.run(&["failures", "pytest"]);
    assert_eq!(run.status.code(), Some(1));
    assert!(run.stdout.starts_with(b">   assert"));
    assert!(run.stderr.is_empty());
    assert!(pending.exists());
    // A concurrent test may fork and briefly share the descriptor before exec.
    lock.unlock().unwrap();
    let list = home.run(&["list"]);
    assert!(list.status.success() && list.stdout.is_empty(), "{list:?}");
    assert!(!pending.exists());
}

#[test]
fn filtered_history_lists_metadata_and_searches_only_the_newest_match() {
    let home = Home::new();
    let capture = |out: &str, err: &str| {
        fs::write(home.0.join("out"), out).unwrap();
        fs::write(home.0.join("err"), err).unwrap();
        assert_eq!(home.run(&["failures", "pytest"]).status.code(), Some(1));
    };
    capture("job.7 secret", "");
    capture("jobX7", "job.7 secret");
    let expected = home.run(&["list"]).stdout;
    assert_eq!(expected.iter().filter(|&&b| b == b'\n').count(), 2);
    // Neither a regex lookalike nor a match across streams should qualify.
    capture("jobX7 job.", "7");
    let matches = home.run(&["list", "--contains", "job.7"]);
    assert!(matches.status.success());
    assert_eq!(matches.stdout, expected);

    let listing = String::from_utf8(expected).unwrap();
    let id = listing.split_whitespace().next().unwrap();
    let direct = home.run(&["search", id, "job.7"]);
    assert!(direct.status.success());
    let latest = home.run(&["search", "--latest-match", "job.7"]);
    assert!(latest.status.success());
    assert_eq!(
        latest.stdout,
        [format!("capture={id}\n").as_bytes(), &direct.stdout].concat()
    );
    assert_eq!(
        home.run(&["search", "--latest-match", "absent"]).stdout,
        b"no matching lines\n"
    );
    assert_eq!(fs::read(home.0.join("count")).unwrap(), b"run\nrun\nrun\n");
}

#[test]
fn literal_search_finds_late_matches_in_both_streams_without_reexecution() {
    let home = Home::new();
    fs::write(
        home.0.join("out"),
        format!("{}\naXb\na.b\n", "x".repeat(1500)),
    )
    .unwrap();
    fs::write(home.0.join("err"), b"\x1ba.b\xff").unwrap();
    home.run(&["failures", "pytest"]);
    let list = String::from_utf8(home.run(&["list"]).stdout).unwrap();
    let id = list.split_whitespace().next().unwrap();
    let search = |term| home.run(&["search", id, term]);
    let found = search("a.b");
    assert!(found.status.success(), "{found:?}");
    assert_eq!(found.stdout, b"stdout:3: a.b\nstderr:1: \\x1ba.b\\xff\n");
    assert_eq!(search("A.B").stdout, b"no matching lines\n");
    for invalid in ["", "a\nb", &"a".repeat(129)] {
        assert_eq!(search(invalid).status.code(), Some(2));
        assert_eq!(
            home.run(&["list", "--contains", invalid]).status.code(),
            Some(2)
        );
    }
    assert_eq!(fs::read(home.0.join("count")).unwrap(), b"run\n");
}

#[test]
fn search_limits_context_and_reports_hidden_lines_per_stream() {
    let home = Home::new();
    let log = format!("{}hit{}\n", "x".repeat(2000), "y".repeat(2000)).repeat(7);
    fs::write(home.0.join("out"), log).unwrap();
    fs::write(home.0.join("err"), b"hit").unwrap();
    home.run(&["failures", "pytest"]);
    let list = String::from_utf8(home.run(&["list"]).stdout).unwrap();
    let id = list.split_whitespace().next().unwrap();
    let result = home.run(&["search", id, "hit"]);
    let text = String::from_utf8(result.stdout).unwrap();
    assert_eq!(text.matches("hit").count(), 5);
    assert!(text.len() < 600);
    assert!(text.ends_with("stdout: 3 more matching lines\nstderr:1: hit\n"));
}

#[test]
fn hints_identify_completed_captures_only_on_an_opted_in_terminal() {
    use std::io::{BufRead, BufReader, Write};
    use std::os::fd::FromRawFd;
    use std::ptr::null_mut;

    let home = Home::new();
    let terminal = |args: &[&str]| {
        let (mut master, mut slave) = (-1, -1);
        // SAFETY: openpty receives two writable descriptors and no optional settings.
        assert_eq!(
            unsafe { libc::openpty(&mut master, &mut slave, null_mut(), null_mut(), null_mut()) },
            0
        );
        // SAFETY: openpty succeeded and each descriptor is taken exactly once.
        let (reader, mut writer) =
            unsafe { (fs::File::from_raw_fd(master), fs::File::from_raw_fd(slave)) };
        let run = home
            .command(args)
            .stderr(writer.try_clone().unwrap())
            .output()
            .unwrap();
        assert_eq!(run.status.code(), Some(1));
        let mut bytes = Vec::new();
        // Closing the last slave can discard queued bytes on macOS. Keep it
        // open and mark the end of the child's output after it has exited.
        writer.write_all(&[0]).unwrap();
        BufReader::new(reader).read_until(0, &mut bytes).unwrap();
        assert_eq!(bytes.pop(), Some(0));
        String::from_utf8(bytes).unwrap()
    };
    let args = ["--hint", "failures", "pytest"];
    let hint = terminal(&args);
    let list = String::from_utf8(home.run(&["list"]).stdout).unwrap();
    let id = list.split_whitespace().next().unwrap();
    assert_eq!(hint.trim(), format!("tapas-recall show {id}"));
    assert!(terminal(&["failures", "pytest"]).is_empty());
    assert!(home.run(&args).stderr.is_empty());
    fs::set_permissions(
        home.0.join(".tapas-recall"),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    assert!(terminal(&args).is_empty());
}

#[test]
fn damaged_records_are_identifiable_without_hiding_healthy_captures_or_exposing_partial_bytes() {
    let home = Home::new();
    home.run(&["failures", "pytest"]);
    let list = String::from_utf8(home.run(&["list"]).stdout).unwrap();
    let healthy = list.split_whitespace().next().unwrap();
    for problem in ["incomplete", "corrupt"] {
        home.run(&["failures", "pytest"]);
        let list = String::from_utf8(home.run(&["list"]).stdout).unwrap();
        let id = list
            .lines()
            .map(|line| line.split_whitespace().next().unwrap())
            .find(|&id| id != healthy)
            .unwrap();
        let path = home.0.join(".tapas-recall").join(format!("capture-{id}"));
        let mut bytes = fs::read(&path).unwrap();
        if problem == "incomplete" {
            bytes.pop();
        } else {
            bytes[0] = 0;
        }
        fs::write(path, bytes).unwrap();
        let raw = home.run(&["stdout", id]);
        assert!(!raw.status.success() && raw.stdout.is_empty());
        assert_eq!(
            raw.stderr,
            format!("tapas-recall: {problem} capture\n").as_bytes()
        );
        let list = home.run(&["list"]);
        assert!(list.status.success());
        let text = String::from_utf8(list.stdout).unwrap();
        assert!(text.contains(&format!("{healthy} exit=1")));
        assert!(text.contains(&format!("{id} error={problem}")));
        let lookup = home.run(&["search", "--latest-match", "absent"]);
        assert!(!lookup.status.success() && lookup.stdout.is_empty());
        assert_eq!(
            lookup.stderr,
            format!("tapas-recall: {problem} capture {id}\n").as_bytes()
        );
        assert!(home.run(&["delete", id]).status.success());
    }
}
