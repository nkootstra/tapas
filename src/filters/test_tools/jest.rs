use std::borrow::Cow;
use std::collections::BTreeSet;

use crate::filters::{is_newline, starts_with_any};

pub(super) fn matches_jest(input: &[u8]) -> bool {
    find_subslice(input, b"Test Suites:").is_some()
        || find_subslice(input, b"Test Files").is_some()
        || input.starts_with(b"Tests:")
        || find_subslice(input, b"\nTests:").is_some()
}

/// Reports whether the runner's own totals are present, each on its own line.
pub(super) fn has_totals(input: &[u8]) -> bool {
    let has_line = |prefix: &[u8]| {
        input
            .split(is_newline)
            .any(|line| strip_ansi(line).trim_ascii().starts_with(prefix))
    };
    // In colour, a code stands between the two spaces.
    find_subslice(input, b"Test Files ").is_some()
        && has_line(b"Test Files  ")
        && has_line(b"Tests  ")
        || find_subslice(input, b"Test Suites: ").is_some()
            && has_line(b"Test Suites: ")
            && has_line(b"Tests: ")
}

pub(super) fn apply_jest(stdout: &[u8], stderr: &[u8]) -> Option<Vec<u8>> {
    let mut output = compact(stdout);
    output.extend_from_slice(&compact(stderr));
    if has_jest_failure(&output) {
        return Some(output);
    }
    if find_subslice(&output, b"Test Files  ").is_none()
        && !has_jest_success(stdout)
        && !has_jest_success(stderr)
    {
        return None;
    }
    let output = without_script_command(&output);
    let is_count =
        |line: &[u8]| starts_with_any(line.trim_ascii(), &[b"Tests:".as_slice(), b"Tests  "]);
    // Coverage, warnings and what the tests logged are beside the totals.
    let is_total = |line: &[u8]| {
        line.is_empty()
            || is_count(line)
            || starts_with_any(line, &[b"Test Suites: ".as_slice(), b" Test Files  "])
            || line.starts_with(b"Snapshots: ")
                && !contains_any(
                    line,
                    &[b"obsolete".as_slice(), b"written", b"updated", b"removed"],
                )
    };
    if output.is_empty() {
        return None;
    }
    // Without a passed test, the files are what shows that nothing ran.
    if output.split(is_newline).all(is_total)
        && let Some(count) = output.split(is_newline).find(|line| is_count(line))
        && nonzero_count_before(count, b"passed")
    {
        let mut summary = Vec::new();
        append_line(&mut summary, count.trim_ascii());
        return Some(summary);
    }
    Some(output)
}

/// Drops the lines with which npm, pnpm and Yarn show the script they run.
pub(super) fn without_script_command(output: &[u8]) -> Vec<u8> {
    let mut start = 0;
    for line in output.split_inclusive(is_newline) {
        if !(line.trim_ascii().is_empty()
            || starts_with_any(line, &[b"> ".as_slice(), b"$ ", b"yarn run v"]))
        {
            break;
        }
        start += line.len();
    }
    let output = &output[start..];
    let last = output
        .trim_ascii_end()
        .rsplit(is_newline)
        .next()
        .unwrap_or_default();
    let end = if start > 0 && last.starts_with(b"Done in ") {
        output.trim_ascii_end().len() - last.len()
    } else {
        output.len()
    };
    output[..end].to_vec()
}

fn has_jest_success(input: &[u8]) -> bool {
    find_subslice(input, b"Ran all test suites").is_some()
        || input.split(is_newline).any(|line| {
            find_subslice(line, b"Tests:").is_some()
                && nonzero_count_before(line, b"passed")
                && !nonzero_count_before(line, b"failed")
        })
}

/// Where a line stands in the difference between an expected and received value.
/// Blank lines matter between its lines, not below its heading.
#[derive(PartialEq)]
enum Diff {
    None,
    Heading,
    Lines,
}

/// Drops what passing tests and the runner itself repeat and keeps every other
/// line, so a failed test keeps its whole message, its diff and anything it
/// printed.
pub(super) fn compact(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let lines: Vec<_> = input.split(is_newline).map(strip_ansi).collect();
    let mut reported: Vec<&[u8]> = Vec::new();
    let mut in_report = false;
    let mut diff = Diff::None;
    let mut blank_lines = 0;
    let mut index = 0;
    // The names of the tests in a file that passed.
    let mut in_passed = false;
    while let Some(line) = lines.get(index) {
        let line = line.trim_ascii_end();
        let text = line.trim_ascii_start();
        index += 1;
        if text.is_empty() {
            blank_lines += 1;
            in_passed = false;
            continue;
        }
        in_passed = in_passed && line.starts_with(b"  ") || is_passed_file(line);
        // Skipped tests and what the tests logged have a mark.
        if in_passed
            && !starts_with_any(
                text,
                &[
                    "\u{25cb}".as_bytes(),
                    "\u{270e}".as_bytes(),
                    "\u{25cf}".as_bytes(),
                ],
            )
        {
            continue;
        }
        let blank_lines = std::mem::take(&mut blank_lines);
        if text.starts_with(b"+ Received") {
            diff = Diff::Heading;
        } else if starts_with_any(text, &[b"at ".as_slice(), "\u{276f} ".as_bytes()])
            || is_source_line(text)
            || is_progress(line, text)
        {
            diff = Diff::None;
        } else if diff == Diff::Heading {
            diff = Diff::Lines;
        } else if diff == Diff::Lines {
            output.resize(output.len() + blank_lines, b'\n');
        }
        if is_progress(line, text) || is_dependency_frame(text) {
            continue;
        }
        if text.starts_with("\u{25cf} ".as_bytes()) {
            diff = Diff::None;
            in_report = true;
            reported.push(text);
            append_line(&mut output, text);
            continue;
        }
        if line == b"Summary of all failing tests"
            && let Some(length) = repeated_reports(&lines[index..], &reported)
        {
            index += length;
            continue;
        }
        if is_source_line(text)
            && let Some((length, pointed)) = code_frame(&lines[index - 1..])
        {
            append_line(&mut output, pointed);
            index += length - 1;
            continue;
        }
        in_report &= line.starts_with(b" ");
        // Jest indents a whole report by four spaces.
        let line = if in_report {
            line.strip_prefix(b"    ").unwrap_or(line)
        } else {
            line
        };
        append_line(&mut output, line);
    }
    output
}

/// `PASS src/cart.test.js`, with a space before it in colour.
fn is_passed_file(line: &[u8]) -> bool {
    line.strip_prefix(b" ")
        .unwrap_or(line)
        .starts_with(b"PASS ")
}

fn is_progress(line: &[u8], text: &[u8]) -> bool {
    if text.starts_with("\u{23af}".as_bytes()) && text.ends_with("\u{23af}".as_bytes()) {
        // Vitest's rules hold a title or the position of the failure above.
        let title = text
            .iter()
            .position(|byte| byte.is_ascii())
            .map_or(b"".as_slice(), |start| text[start..].trim_ascii_start());
        return title.is_empty() || title.starts_with(b"[") || title.starts_with(b"Failed Tests ");
    }
    text.starts_with("\u{2713} ".as_bytes())
        || line == b"Snapshots:   0 total"
        || starts_with_any(
            line,
            &[
                b"Time:        ".as_slice(),
                b"Ran all test suites",
                b" RUN  v",
                b"   Start at  ",
                b"   Duration  ",
            ],
        )
}

/// After a long run, jest prints every failure a second time. Returns how many
/// lines that takes when each of those reports was already shown.
fn repeated_reports(lines: &[Cow<'_, [u8]>], reported: &[&[u8]]) -> Option<usize> {
    let length = lines
        .iter()
        .position(|line| line.starts_with(b"Test Suites:"))?;
    let reported: BTreeSet<_> = reported.iter().copied().collect();
    lines[..length]
        .iter()
        .map(|line| line.trim_ascii())
        .filter(|line| line.starts_with("\u{25cf} ".as_bytes()))
        .all(|line| reported.contains(line))
        .then_some(length)
}

/// Longer than any excerpt jest or vitest prints. Without a limit, a long table
/// that looks like source would be read again from each of its lines.
const MAX_FRAME_LINES: usize = 32;

/// Reads the source excerpt that starts at `lines[0]`. Returns its length and
/// the line its caret points at; the rest can be read from the file, whose
/// position the report also names.
pub(super) fn code_frame<'a>(lines: &'a [Cow<'_, [u8]>]) -> Option<(usize, &'a [u8])> {
    let mut pointed = None;
    let mut length = 0;
    for line in lines
        .iter()
        .take(MAX_FRAME_LINES)
        .map(|line| line.trim_ascii())
    {
        if line
            .strip_prefix(b"|")
            .is_some_and(|rest| rest.trim_ascii().starts_with(b"^"))
        {
            if pointed.is_some() || length == 0 {
                return None;
            }
            pointed = Some(lines[length - 1].trim_ascii());
        } else if !is_source_line(line) {
            break;
        }
        length += 1;
    }
    Some((length, pointed?))
}

/// `12 | code`, or `> 12 | code` for the line jest marks.
pub(super) fn is_source_line(line: &[u8]) -> bool {
    let line = line.strip_prefix(b">").unwrap_or(line).trim_ascii_start();
    let digits = line.iter().take_while(|byte| byte.is_ascii_digit()).count();
    digits > 0 && line[digits..].trim_ascii_start().starts_with(b"|")
}

/// A stack frame (`at fn (file:line:col)`) or vitest's `❯ file:line:col`
/// inside a dependency or Node itself. They rarely help; the test's own
/// file:line does. A frame that opens an object also holds the error's fields.
pub(super) fn is_dependency_frame(line: &[u8]) -> bool {
    (line.starts_with(b"at ") || line.starts_with("\u{276f} ".as_bytes()))
        && !line.ends_with(b"{")
        && contains_any(line, &[b"node_modules/".as_slice(), b"(node:", b"at node:"])
}

fn has_jest_failure(input: &[u8]) -> bool {
    if find_subslice(input, b"FAIL").is_some() || find_subslice(input, "●".as_bytes()).is_some() {
        return true;
    }
    input
        .split(is_newline)
        .any(|line| nonzero_count_before(line, b"failed") || line.starts_with(b"     Errors  "))
}

pub(super) fn nonzero_count_before(line: &[u8], marker: &[u8]) -> bool {
    let Some(end) = find_subslice(line, marker) else {
        return false;
    };
    if end < 2 || line[end - 1] != b' ' {
        return false;
    }
    let mut start = end - 1;
    while start > 0 && line[start - 1].is_ascii_digit() {
        start -= 1;
    }
    start < end - 1 && line[start..end - 1].iter().any(|byte| *byte != b'0')
}
use super::{append_line, contains_any, find_subslice, strip_ansi};
