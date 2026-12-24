//! Declarative line filters: a `.rules` file takes the place of a plugin
//! executable and shares its trust, binding and project-approval state.

use std::ffi::OsString;
use std::io::{self, Write};
use std::path::Path;

use super::{invalid_protocol, read_limited, sha256_bytes};
use crate::json::Value;

pub(super) fn is_rules(path: &Path) -> bool {
    path.as_os_str().as_encoded_bytes().ends_with(b".rules")
}

#[derive(Default)]
pub(super) struct Rules<'a> {
    pub(super) command: Vec<Value>,
    /// `keep` (true) and `drop` patterns.
    patterns: Vec<(bool, &'a str)>,
    collapse: bool,
    head: Option<usize>,
    tail: Option<usize>,
    empty: Option<&'a str>,
    failures: bool,
    /// Line number, sample input and expected output.
    tests: Vec<(usize, String, String)>,
}

/// Read a rule file, refusing bytes other than the `trusted` ones.
pub(super) fn read(path: &Path, trusted: Option<&str>) -> io::Result<String> {
    let bytes = read_limited(path, 1024 * 1024)?;
    if trusted.is_some_and(|trusted| trusted != sha256_bytes(&bytes)) {
        return Err(invalid_protocol("rule file changed since it was trusted"));
    }
    String::from_utf8(bytes).map_err(|_| invalid_protocol("rule file is not UTF-8"))
}

pub(super) fn parse(text: &str) -> io::Result<Rules<'_>> {
    let mut rules = Rules::default();
    let mut lines = text.lines();
    if lines.next() != Some("version 1") {
        return Err(at(1, "expected version 1"));
    }
    let mut number = 1;
    for line in lines {
        number += 1;
        if !line.starts_with('#') {
            let (key, rest) = line.split_once(' ').unwrap_or((line, ""));
            if !rules.line(number, key, rest) {
                return Err(at(number, "invalid line"));
            }
        }
    }
    if rules.command.is_empty() {
        return Err(at(number, "missing command"));
    }
    Ok(rules)
}

fn at(line: usize, problem: &str) -> io::Error {
    invalid_protocol(format!("line {line}: {problem}"))
}

/// Run the inline tests of a rule file.
pub(super) fn check(path: &Path, trusted: Option<&str>, stdout: &mut dyn Write) -> io::Result<()> {
    let text = read(path, trusted)?;
    let rules = parse(&text)?;
    for (line, input, expected) in &rules.tests {
        let actual = rules.apply([input, ""], true);
        let actual = actual.as_ref().map_or(input, |[actual, _]| actual);
        if actual != expected {
            return Err(at(*line, &format!("test failed, got:\n{actual}")));
        }
    }
    writeln!(stdout, "{} tests passed", rules.tests.len())
}

/// Whether the rule file is valid and names the command in `argv`.
pub(super) fn covers(path: &Path, argv: &[OsString]) -> bool {
    read(path, None).is_ok_and(|text| {
        parse(&text).is_ok_and(|rules| super::matches_prefix(&rules.command, argv))
    })
}

impl<'a> Rules<'a> {
    /// Take one line of the file; false when it is not valid here.
    fn line(&mut self, number: usize, key: &str, rest: &'a str) -> bool {
        let value = rest.trim_ascii_end();
        let bare = value.is_empty();
        match key {
            "<" | ">" => {
                let Some(test) = self.tests.last_mut() else {
                    return false;
                };
                let side = if key == "<" { &mut test.1 } else { &mut test.2 };
                side.push_str(rest);
                side.push('\n');
            }
            "" => return bare,
            "command" if !bare && self.command.is_empty() => {
                for word in value.split(' ').filter(|word| !word.is_empty()) {
                    self.command.push(Value::from(word));
                }
                // The first word is compared with the program's file name.
                return !value
                    .split(' ')
                    .next()
                    .is_some_and(|name| name.contains('/'));
            }
            "keep" | "drop" if !bare => self.patterns.push((key == "keep", value)),
            "head" | "tail" => {
                let limit = if key == "head" {
                    &mut self.head
                } else {
                    &mut self.tail
                };
                return limit.is_none() && {
                    *limit = value.parse().ok();
                    limit.is_some()
                };
            }
            "empty" if !bare && self.empty.is_none() => self.empty = Some(value),
            "collapse" if bare => self.collapse = true,
            "filter-failures" if bare => self.failures = true,
            "test" if bare => self.tests.push((number, String::new(), String::new())),
            _ => return false,
        }
        true
    }

    /// The filtered stdout and stderr, or `None` to show the originals.
    pub(super) fn apply(&self, streams: [&str; 2], success: bool) -> Option<[String; 2]> {
        let mut shown = false;
        let mut omitted = 0;
        let mut output = streams.map(|input| {
            let (output, text, dropped) = self.filter(input);
            shown |= text;
            omitted += dropped;
            output
        });
        // A failed command never loses its error.
        if !success && !(self.failures && shown) {
            return None;
        }
        match self.empty {
            Some(message) if !shown => output[0] = format!("{message}\n{}", output[0]),
            _ if omitted == 0 => return None,
            _ => {}
        }
        Some(output)
    }

    /// One filtered stream, whether it still shows any text, and how many lines
    /// it leaves out.
    fn filter(&self, input: &str) -> (String, bool, usize) {
        let mut total = 0;
        let mut previous = None;
        let mut kept = Vec::new();
        for line in input.split_inclusive('\n') {
            total += 1;
            let text = line.trim_ascii_end();
            let mut wanted = true;
            let mut listed = false;
            let mut dropped = false;
            for &(keep, pattern) in &self.patterns {
                // Progress redraws a line after each carriage return. An error
                // can follow one, so drop only if every version matches.
                let mut versions = text.trim_start_matches('\r').split('\r');
                let matches =
                    |version: &str| glob(pattern.as_bytes(), version.trim_ascii_end().as_bytes());
                if keep {
                    wanted = false;
                    listed |= versions.any(matches);
                } else {
                    dropped |= versions.all(matches);
                }
            }
            if !(wanted || listed) || dropped || self.collapse && previous == Some(text) {
                continue;
            }
            previous = Some(text);
            kept.push(line);
        }
        // `head` and `tail` leave out the lines from `cut` up to `resume`.
        let length = kept.len();
        let mut cut = length;
        let mut resume = length;
        if self.head.is_some() || self.tail.is_some() {
            cut = self.head.unwrap_or(0).min(length);
            resume = length - self.tail.unwrap_or(0).min(length - cut);
            if cut == resume {
                (cut, resume) = (length, length);
            }
        }
        let omitted = total - (length - (resume - cut));
        kept.drain(cut..resume);
        let shown = kept.iter().any(|line| !line.trim_ascii().is_empty());
        let mut output = String::new();
        for line in &kept[..cut] {
            output.push_str(line);
        }
        if omitted > 0 {
            if !output.is_empty() && !output.ends_with('\n') {
                output.push('\n');
            }
            output.push_str(&format!("(tapas: omitted lines: {omitted})\n"));
        }
        for line in &kept[cut..] {
            output.push_str(line);
        }
        (output, shown, omitted)
    }
}

/// Match a whole line, where `*` stands for any run of bytes.
fn glob(pattern: &[u8], text: &[u8]) -> bool {
    let (mut p, mut t) = (0, 0);
    // Where to resume after the latest `*` when a later byte does not match.
    let mut retry = None;
    while t < text.len() {
        match pattern.get(p) {
            Some(b'*') => {
                p += 1;
                retry = Some((p, t));
            }
            Some(&byte) if byte == text[t] => {
                p += 1;
                t += 1;
            }
            _ => {
                let Some((after, from)) = retry else {
                    return false;
                };
                retry = Some((after, from + 1));
                (p, t) = (after, from + 1);
            }
        }
    }
    pattern[p..].iter().all(|&byte| byte == b'*')
}
