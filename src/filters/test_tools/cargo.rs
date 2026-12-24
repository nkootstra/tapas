use crate::filters::is_newline;

pub(super) fn matches_cargo_test(input: &[u8]) -> bool {
    if find_subslice(input, b"test result:").is_some() {
        return true;
    }
    input.split(is_newline).any(|line| {
        let line = line.trim_ascii_start();
        line.starts_with(b"running ") && find_subslice(line, b" test").is_some()
    })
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
    output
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
        return line.ends_with(b" ... ok") || find_subslice(line, b" ... ignored").is_some();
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

pub(super) fn head_tail(input: Vec<u8>, head: usize, tail: usize) -> Vec<u8> {
    let lines: Vec<&[u8]> = input
        .split(is_newline)
        .filter(|line| !line.is_empty())
        .collect();
    if lines.len() <= head + tail {
        return input;
    }
    let omitted = lines.len() - head - tail;
    let mut output = Vec::with_capacity(input.len());
    for line in &lines[..head] {
        append_line(&mut output, line);
    }
    output.extend_from_slice(b"(tapas: omitted ");
    output.extend_from_slice(omitted.to_string().as_bytes());
    output.extend_from_slice(b" relevant lines; rerun with tapas --raw)\n");
    for line in &lines[lines.len() - tail..] {
        append_line(&mut output, line);
    }
    output
}
use super::{append_line, find_subslice, strip_ansi};
