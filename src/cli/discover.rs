//! `--discover`: which commands in local agent history printed the most.
//!
//! Read-only and offline. Only names listed here or in the catalog are ever
//! printed, so arguments, paths, output and private script names stay private.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, BufRead, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use crate::catalog::{AUTO_WRAP_COMMANDS, WRAPPER_COMMANDS, command_basename_bytes, piped};
use crate::filters::find_subslice;
use crate::json::{self, Value};
use crate::setup::Target;

/// Longer lines are skipped, which bounds the memory one record can take.
const MAX_LINE: u64 = 8 << 20;

/// Histories run to gigabytes, and small reads cost more than the bytes do.
const READ_BYTES: usize = 256 << 10;

const OTHER: &str = "other";

/// Common programs outside the catalog that are safe to name.
const KNOWN: &str = "awk cd chmod cp deno echo export mkdir mv npx perl poetry printf pwd \
    python python3 rm ruby rustc sed set sleep sort source ssh touch true which xargs";

/// Commands that print next to nothing, so a list is named after the others.
const INERT: &str = "cd echo export pwd set source true";

/// Per program, in the order of `Row::counts`.
const COLUMNS: &str = "calls output_bytes hook_wraps_calls hook_wraps_bytes via_tapas_calls";

/// What was read and what was skipped, in the order of `Report::counts`.
const TOTALS: &str =
    "claude_files codex_files bad_lines skipped_files codex_scripts calls_without_output";
const CLAUDE: usize = 0;
const CODEX: usize = 1;
const BAD_LINES: usize = 2;
const SKIPPED_FILES: usize = 3;
const SCRIPTS: usize = 4;
const WITHOUT_OUTPUT: usize = 5;

pub(super) struct Options {
    since: Option<String>,
    json: bool,
}

impl Options {
    pub(super) fn parse(args: &[OsString]) -> Result<Self, &'static [u8]> {
        const USAGE: &[u8] = b"--discover accepts --json and --since YYYY-MM-DD (UTC)";
        let mut options = Self {
            since: None,
            json: false,
        };
        let mut args = args.iter();
        while let Some(flag) = args.next() {
            match flag.as_bytes() {
                b"--json" if !options.json => options.json = true,
                b"--since" if options.since.is_none() => {
                    let date = args.next().and_then(|date| date.to_str());
                    let date =
                        date.filter(|date| super::stats::midnight(date.as_bytes()).is_some());
                    options.since = Some(date.ok_or(USAGE)?.to_owned());
                }
                _ => return Err(USAGE),
            }
        }
        Ok(options)
    }
}

struct Row {
    name: &'static str,
    counts: [u64; 5],
}

struct Call {
    id: Vec<u8>,
    name: &'static str,
    hook: bool,
    via_tapas: bool,
}

struct Report {
    since: Option<String>,
    rows: Vec<Row>,
    /// Ids already counted. Resumed sessions repeat earlier records.
    seen: HashSet<Vec<u8>>,
    /// Ids without a result so far. Another session may still have it.
    unanswered: HashSet<Vec<u8>>,
    counts: [u64; 6],
}

/// What one history file has said so far.
#[derive(Default)]
struct Session {
    calls: Vec<Call>,
    cwd: Vec<u8>,
    auto: bool,
}

impl Report {
    fn walk(&mut self, directory: &Path, source: usize) {
        let Ok(entries) = fs::read_dir(directory) else {
            // A missing history is an agent that was never used.
            self.counts[SKIPPED_FILES] += u64::from(directory.is_dir());
            return;
        };
        for entry in entries {
            let Ok(entry) = entry else {
                continue;
            };
            let path = entry.path();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => self.walk(&path, source),
                // Links are not followed, so nothing is read twice or forever.
                Ok(kind) if kind.is_symlink() => self.counts[SKIPPED_FILES] += 1,
                Ok(kind) if kind.is_file() && path.as_os_str().as_bytes().ends_with(b".jsonl") => {
                    match fs::File::open(&path) {
                        Ok(file) => {
                            self.counts[source] += 1;
                            self.read(io::BufReader::with_capacity(READ_BYTES, file), source);
                        }
                        Err(_) => self.counts[SKIPPED_FILES] += 1,
                    }
                }
                _ => {}
            }
        }
    }

    fn read(&mut self, mut input: io::BufReader<fs::File>, source: usize) {
        let mut session = Session::default();
        let mut line = Vec::new();
        loop {
            line.clear();
            let Ok(length @ 1..) = (&mut input).take(MAX_LINE).read_until(b'\n', &mut line) else {
                break;
            };
            if length as u64 == MAX_LINE && line.last() != Some(&b'\n') {
                self.counts[BAD_LINES] += 1;
                if input.skip_until(b'\n').is_err() {
                    break;
                }
            // Most lines are prose. Parse only those that can matter.
            } else if ["tool_", "_call", "nMode", "_meta", "_cont"]
                .iter()
                .any(|part| find_subslice(&line, part.as_bytes()).is_some())
            {
                match json::parse(&line) {
                    Ok(record) if source == CLAUDE => self.claude(&record, &mut session),
                    Ok(record) => self.codex(&record, &mut session),
                    Err(_) => self.counts[BAD_LINES] += 1,
                }
            }
        }
        self.unanswered
            .extend(session.calls.into_iter().map(|call| call.id));
    }

    fn claude(&mut self, record: &Value, session: &mut Session) {
        if let Some(mode) = text(record, b"permissionMode") {
            session.auto = mode == b"auto";
        }
        let content = record.get(b"message").and_then(|m| m.get(b"content"));
        let Some(content) = content.and_then(Value::as_array) else {
            return;
        };
        for block in content {
            match text(block, b"type") {
                Some(b"tool_use") if text(block, b"name") == Some(b"Bash") => {
                    let (Some(id), Some(input)) = (text(block, b"id"), block.get(b"input")) else {
                        continue;
                    };
                    let Some(command) = text(input, b"command") else {
                        continue;
                    };
                    let hook = (!crate::setup::runs_in_background(input))
                        .then(|| (Target::Claude, text(record, b"cwd"), session.auto));
                    self.call(session, record, id, command, hook);
                }
                Some(b"tool_result") => {
                    if let Some(id) = text(block, b"tool_use_id") {
                        self.result(session, id, block.get(b"content"));
                    }
                }
                _ => {}
            }
        }
    }

    fn codex(&mut self, record: &Value, session: &mut Session) {
        let item = record.get(b"payload").unwrap_or(record);
        if let Some(cwd) = text(item, b"cwd") {
            session.cwd = cwd.to_vec();
        }
        let Some(id) = text(item, b"call_id") else {
            return;
        };
        match text(item, b"type") {
            Some(b"function_call_output") => {
                return self.result(session, id, item.get(b"output"));
            }
            Some(b"custom_tool_call") if text(item, b"name") == Some(b"exec") => {
                let new = self.in_range(record) && self.seen.insert(id.to_vec());
                self.counts[SCRIPTS] += u64::from(new);
                return;
            }
            Some(b"function_call")
                if matches!(
                    text(item, b"name"),
                    Some(b"exec_command" | b"shell" | b"shell_command")
                ) => {}
            _ => return,
        }
        let Some(Ok(arguments)) = text(item, b"arguments").map(json::parse) else {
            return;
        };
        let joined;
        let command = match arguments.get(b"cmd").or_else(|| arguments.get(b"command")) {
            Some(Value::String(command)) => command,
            Some(Value::Array(argv)) => {
                let words: Vec<&str> = argv.iter().filter_map(Value::as_str).collect();
                joined = match words[..] {
                    [_, "-c" | "-lc", script] => script.to_owned(),
                    _ => words.join(" "),
                };
                joined.as_bytes()
            }
            _ => return,
        };
        let mut cwd = text(&arguments, b"workdir").unwrap_or(&session.cwd);
        // A deleted checkout would otherwise read as "the hook leaves this".
        if !Path::new(OsStr::from_bytes(cwd)).is_dir() {
            cwd = b"/tmp";
        }
        let cwd = cwd.to_vec();
        let hook = (Target::Codex, Some(cwd.as_slice()), false);
        self.call(session, record, id, command, Some(hook));
    }

    fn in_range(&self, record: &Value) -> bool {
        // ISO 8601 times in UTC sort as text.
        let time = text(record, b"timestamp").unwrap_or_default();
        self.since
            .as_ref()
            .is_none_or(|since| time >= since.as_bytes())
    }

    /// `hook` is what the hook would see, unless it never looks at the call.
    fn call(
        &mut self,
        session: &mut Session,
        record: &Value,
        id: &[u8],
        command: &[u8],
        hook: Option<(Target, Option<&[u8]>, bool)>,
    ) {
        if !self.in_range(record) {
            return;
        }
        let (name, via_tapas) = describe(command);
        session.calls.push(Call {
            id: id.to_vec(),
            name,
            hook: hook.is_some_and(|(target, cwd, auto)| {
                (command.len() as u64) < crate::setup::MAX_HOOK_INPUT
                    && matches!(
                        crate::setup::hook_rewrite(target, command, cwd, auto),
                        Ok(Some(_))
                    )
            }),
            via_tapas,
        });
    }

    fn result(&mut self, session: &mut Session, id: &[u8], output: Option<&Value>) {
        let Some(index) = session.calls.iter().position(|call| call.id == id) else {
            return;
        };
        let call = session.calls.swap_remove(index);
        if !self.seen.insert(call.id) {
            return;
        }
        let bytes = match output {
            Some(Value::String(output)) => output.len(),
            Some(Value::Array(blocks)) => blocks
                .iter()
                .filter_map(|block| text(block, b"text"))
                .map(<[u8]>::len)
                .sum(),
            _ => 0,
        } as u64;
        let index = self.rows.iter().position(|row| row.name == call.name);
        let index = index.unwrap_or_else(|| {
            self.rows.push(Row {
                name: call.name,
                counts: [0; 5],
            });
            self.rows.len() - 1
        });
        let hook = u64::from(call.hook);
        let add = [1, bytes, hook, hook * bytes, u64::from(call.via_tapas)];
        for (total, add) in self.rows[index].counts.iter_mut().zip(add) {
            *total += add;
        }
    }
}

#[inline(never)]
fn text<'a>(value: &'a Value, key: &[u8]) -> Option<&'a [u8]> {
    match value.get(key) {
        Some(Value::String(text)) => Some(text),
        _ => None,
    }
}

/// Cuts a command at newlines, `;`, `&` and `|` outside quotes and comments.
/// The `&` of a redirect such as `2>&1` or `&>file` does not cut.
fn parts(command: &[u8]) -> Vec<&[u8]> {
    let (mut parts, mut start, mut quote, mut escaped) = (Vec::new(), 0, None, false);
    let mut first = b' ';
    for (index, &byte) in command.iter().enumerate() {
        if std::mem::take(&mut escaped) {
            continue;
        }
        if first.is_ascii_whitespace() {
            first = byte;
        }
        let cut = match byte {
            _ if first == b'#' => byte == b'\n',
            b'\\' if quote != Some(b'\'') => {
                escaped = true;
                false
            }
            b'\'' | b'"' => {
                if quote.is_none() {
                    quote = Some(byte);
                } else if quote == Some(byte) {
                    quote = None;
                }
                false
            }
            _ if quote.is_some() => false,
            b'&' => {
                !(index > 0 && matches!(command[index - 1], b'>' | b'<'))
                    && command.get(index + 1) != Some(&b'>')
            }
            _ => matches!(byte, b'\n' | b';' | b'|'),
        };
        if cut {
            parts.push(&command[start..index]);
            start = index + 1;
            first = b' ';
        }
    }
    parts.push(&command[start..]);
    parts
}

/// The name to count a shell call under, and whether it already used Tapas.
fn describe(command: &[u8]) -> (&'static str, bool) {
    let (mut name, mut via_tapas) = (None, false);
    for part in parts(command) {
        let words: Vec<OsString> = part
            .split(u8::is_ascii_whitespace)
            .filter(|word| !word.is_empty())
            // Leading `NAME=value` words set the environment.
            .skip_while(|word| word.contains(&b'=') && !word.starts_with(b"-"))
            .map(|word| OsStr::from_bytes(word).to_owned())
            .collect();
        let mut words = words.as_slice();
        let Some(first) = words.first() else {
            continue;
        };
        if first.as_bytes().starts_with(b"#") {
            continue;
        }
        let program = command_basename_bytes(first.as_bytes());
        // A hook quotes the launcher's path.
        let program = program.strip_suffix(b"'").unwrap_or(program);
        if program == b"tapas" || program.starts_with(b"tapas-") {
            via_tapas = true;
            words = &words[1..];
            while let [flag, rest @ ..] = words
                && flag.as_bytes().starts_with(b"-")
            {
                words = rest;
            }
            if words.is_empty() {
                continue;
            }
        }
        let logical = crate::process::invocation::classify(words).logical_argv;
        let Some(program) = logical.first() else {
            continue;
        };
        let program = command_basename_bytes(program.as_bytes());
        let known = piped!(AUTO_WRAP_COMMANDS)
            .split('|')
            .chain(piped!(WRAPPER_COMMANDS).split('|'))
            .chain(KNOWN.split(' '))
            .find(|known| known.as_bytes() == program)
            .unwrap_or(OTHER);
        // The first program that prints names the whole list.
        if name.is_none() || name.is_some_and(|name| INERT.split(' ').any(|inert| inert == name)) {
            name = Some(known);
        }
    }
    (name.unwrap_or(OTHER), via_tapas)
}

pub(super) fn run(
    options: Options,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> io::Result<i32> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        stderr.write_all(b"tapas: --discover: HOME is not set\n")?;
        return Ok(1);
    };
    let directory = |variable: &str, default: &str| {
        std::env::var_os(variable)
            .filter(|value| !value.is_empty())
            .map_or_else(|| home.join(default), PathBuf::from)
    };
    let mut report = Report {
        since: options.since,
        rows: Vec::new(),
        seen: HashSet::new(),
        unanswered: HashSet::new(),
        counts: [0; 6],
    };
    report.walk(
        &directory("CLAUDE_CONFIG_DIR", ".claude").join("projects"),
        CLAUDE,
    );
    report.walk(&directory("CODEX_HOME", ".codex").join("sessions"), CODEX);
    report.counts[WITHOUT_OUTPUT] = report.unanswered.difference(&report.seen).count() as u64;
    write_report(report, options.json, stdout)?;
    Ok(0)
}

fn write_report(mut report: Report, json: bool, out: &mut dyn Write) -> io::Result<()> {
    let [mut calls, mut bytes] = [0, 0];
    for row in &report.rows {
        calls += row.counts[0];
        bytes += row.counts[1];
    }
    // Both formats list the same names and numbers: `"key":value` or `key=value`.
    let [quote, equals, comma]: [&str; 3] = if json {
        ["\"", "\":", ",\""]
    } else {
        ["", "=", "  "]
    };
    out.write_all(if json {
        b"{\"opencode_read\":false"
    } else {
        b"Output recorded in local agent history (OpenCode is not read).\n"
    })?;
    if let Some(since) = &report.since {
        write!(out, "{comma}since{equals}{quote}{since}{quote}")?;
    }
    let totals = ["calls", "output_bytes"]
        .into_iter()
        .chain(TOTALS.split(' '));
    for (key, count) in totals.zip([calls, bytes].into_iter().chain(report.counts)) {
        write!(out, "{comma}{key}{equals}{count}")?;
    }
    out.write_all(if json { b",\"programs\":[" } else { b"\n\n" })?;
    let mut separator = "";
    // Largest output first.
    while let Some(index) = (0..report.rows.len()).max_by_key(|&index| report.rows[index].counts[1])
    {
        let Row { name, counts } = report.rows.swap_remove(index);
        let supported = piped!(AUTO_WRAP_COMMANDS)
            .split('|')
            .any(|command| command == name);
        if json {
            write!(out, "{separator}{{\"program\":\"{name}\"")?;
            separator = ",";
        } else {
            write!(out, "{name}:")?;
        }
        for (key, count) in COLUMNS.split(' ').zip(counts) {
            write!(out, "{comma}{key}{equals}{count}")?;
        }
        write!(out, "{comma}supported{equals}{supported}")?;
        out.write_all(if json { b"}" } else { b"\n" })?;
    }
    out.write_all(if json {
        b"]}\n"
    } else {
        b"\nSizes, not savings: history keeps commands as written, so output a hook\n\
          already shortened looks like any other.\n"
    })
}
