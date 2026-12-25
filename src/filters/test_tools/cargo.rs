use crate::filters::is_newline;
use std::collections::HashMap;

pub(super) fn matches_cargo_test(input: &[u8]) -> bool {
    if find_subslice(input, b"test result:").is_some() {
        return true;
    }
    input.split(is_newline).any(|line| {
        let line = line.trim_ascii_start();
        line.starts_with(b"running ") && find_subslice(line, b" test").is_some()
    })
}

pub(super) fn has_progress(input: &[u8]) -> bool {
    [b"\n   Compiling ".as_slice(), b"\n    Checking "]
        .iter()
        .any(|status| find_subslice(input, status).is_some())
}

pub(super) fn apply_cargo_test(stdout: &[u8], stderr: &[u8]) -> Option<Vec<u8>> {
    let mut output = compact(stdout);
    output.extend_from_slice(&compact(stderr));
    (!output.is_empty()).then_some(output)
}

/// Drops what a passing run repeats and keeps every other line, so a failing
/// test keeps its whole message and anything it printed. There is no line
/// limit, because the cause can be in the middle of a long report.
pub(super) fn compact(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let lines: Vec<&[u8]> = input.split(is_newline).collect();
    let mut index = 0;
    let mut in_report = false;
    let mut failures = 0;
    let mut reports = 0;

    while let Some(raw) = lines.get(index) {
        let stripped = strip_ansi(raw);
        let line = stripped.trim_ascii_end();
        index += 1;
        if line.is_empty() || line.starts_with(b"note: run with `RUST_BACKTRACE=") {
            continue;
        }
        if matches!(line, b"failures:" | b"successes:") {
            if let Some(names) = closing_name_list(&lines[index..]) {
                in_report = false;
                // A quiet or uncaptured run may name a failed test only here.
                if line == b"successes:" || names <= failures.max(reports) {
                    index += names;
                    continue;
                }
            } else if !in_report && line == b"failures:" {
                continue;
            }
        } else if in_report && line == b"failed tests:" {
            // Deno closes its reports with the names, and then runs the next file.
            let names = lines[index..]
                .iter()
                .take_while(|line| line.starts_with(b"    ") && line.get(4) != Some(&b' '))
                .count();
            if names <= reports {
                index += names;
                in_report = false;
                continue;
            }
            in_report = false;
        } else if line.starts_with(b"---- ") && line.ends_with(b" ----") {
            in_report = true;
            reports += 1;
        } else if line.starts_with(b"test result: ") && find_subslice(line, b" passed; ").is_some()
        {
            write_cargo_result(&mut output, line);
            continue;
        } else if !in_report {
            if line.starts_with(b"running ") && find_subslice(line, b" test").is_some() {
                failures = 0;
                reports = 0;
                continue;
            }
            if is_cargo_progress(line) {
                continue;
            }
            failures += usize::from(line.ends_with(b" ... FAILED"));
        }
        append_line(&mut output, line);
    }
    merge_manifest_warnings(&output).unwrap_or(output)
}

/// A workspace prints the same warning for the manifest of every crate. Keeps
/// the first and adds the other manifests to it.
pub(in crate::filters) fn merge_manifest_warnings(input: &[u8]) -> Option<Vec<u8>> {
    const NAMED: usize = 3;
    find_subslice(input, b"Cargo.toml: ")?;
    let lines: Vec<&[u8]> = input.split_inclusive(is_newline).collect();
    // Each message with its first line and the manifests it was printed for.
    let mut warnings: HashMap<&[u8], (usize, Vec<&[u8]>)> = HashMap::new();
    for (index, line) in lines.iter().enumerate() {
        if let Some((manifest, message)) = manifest_warning(line) {
            let (_, manifests) = warnings.entry(message).or_insert((index, Vec::new()));
            if !manifests.contains(&manifest) {
                manifests.push(manifest);
            }
        }
    }
    let mut output = Vec::with_capacity(input.len());
    let mut index = 0;
    while let Some(line) = lines.get(index) {
        let warning = manifest_warning(line).and_then(|(_, message)| warnings.get(message));
        if let Some((first, manifests)) = warning {
            if *first < index {
                // The message can go on after its first line.
                let mut next = 1;
                while first + next < index && lines.get(index + next) == Some(&lines[first + next])
                {
                    next += 1;
                }
                index += next;
                continue;
            }
            output.extend_from_slice(line.trim_ascii_end());
            for (position, manifest) in manifests.iter().skip(1).take(NAMED).enumerate() {
                output.extend_from_slice(if position == 0 { b" [also: " } else { b", " });
                output.extend_from_slice(manifest);
            }
            if manifests.len() > NAMED + 1 {
                let more = manifests.len() - NAMED - 1;
                output.extend_from_slice(format!(" and {more} more").as_bytes());
            }
            output.extend_from_slice(if manifests.len() > 1 { b"]\n" } else { b"\n" });
        } else if find_subslice(line, b"` (manifest) generated ").is_none() {
            output.extend_from_slice(line);
        }
        index += 1;
    }
    Some(output)
}

/// Splits `warning: path/Cargo.toml: message` into the manifest and message.
fn manifest_warning(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let row = line.trim_ascii_end().strip_prefix(b"warning: ")?;
    let end = find_subslice(row, b"Cargo.toml: ")? + b"Cargo.toml".len();
    Some((&row[..end], &row[end + 2..]))
}

/// The length of the indented name list that closes a run's reports.
fn closing_name_list(lines: &[&[u8]]) -> Option<usize> {
    let names = lines
        .iter()
        .take_while(|line| line.starts_with(b"    "))
        .count();
    let next = lines[names..]
        .iter()
        .find(|line| !line.trim_ascii().is_empty())?;
    (names > 0 && (next.starts_with(b"test result:") || next.trim_ascii() == b"failures:"))
        .then_some(names)
}

fn is_cargo_progress(line: &[u8]) -> bool {
    if line.starts_with(b"test ") {
        // Deno prints the same rows with a time: `test name ... ok (3ms)`.
        let timed = line.ends_with(b"s)") && find_subslice(line, b" ... ok (").is_some();
        return timed
            || line.ends_with(b" ... ok")
            || find_subslice(line, b" ... ignored").is_some();
    }
    // Quiet mode prints one character for each test.
    if line.starts_with(b".") {
        return line
            .iter()
            .all(|byte| matches!(byte, b'.' | b'i' | b' ' | b'/' | b'0'..=b'9'));
    }
    // Cargo ends its status words at the twelfth column.
    [
        b"   Compiling ".as_slice(),
        b"    Checking ",
        b"    Finished ",
        b"     Running ",
        b"   Doc-tests ",
        b" Downloading ",
        b"  Downloaded ",
        b"    Blocking waiting for ",
    ]
    .iter()
    .any(|status| line.starts_with(status))
}

fn write_cargo_result(output: &mut Vec<u8>, line: &[u8]) {
    output.extend_from_slice(b"res ");
    output.extend_from_slice(number_before(line, b" passed").unwrap_or(b"0"));
    output.extend_from_slice(b"p ");
    output.extend_from_slice(number_before(line, b" failed").unwrap_or(b"0"));
    output.push(b'f');
    for field in [b" ignored".as_slice(), b" measured", b" filtered out"] {
        if let Some(count) = number_before(line, field)
            && count != b"0"
        {
            output.push(b' ');
            output.extend_from_slice(count);
            output.extend_from_slice(field);
        }
    }
    if let Some(position) = find_subslice(line, b"finished in ") {
        let duration = first_token(&line[position + b"finished in ".len()..]);
        if !duration.is_empty() {
            output.push(b' ');
            output.extend_from_slice(duration);
        }
    }
    output.push(b'\n');
}

fn number_before<'a>(line: &'a [u8], marker: &[u8]) -> Option<&'a [u8]> {
    let end = find_subslice(line, marker)?;
    let mut start = end;
    while start > 0 && line[start - 1].is_ascii_digit() {
        start -= 1;
    }
    (start < end).then_some(&line[start..end])
}

fn first_token(input: &[u8]) -> &[u8] {
    let input = input.trim_ascii();
    let end = input
        .iter()
        .position(|byte| matches!(byte, b' ' | b'\t'))
        .unwrap_or(input.len());
    &input[..end]
}

use super::{append_line, find_subslice, strip_ansi};
