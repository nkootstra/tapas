use super::append_line;
use crate::filters::{find_subslice, is_newline, starts_with_any, strip_ansi_csi};

pub(super) fn route(argv: &[&[u8]]) -> bool {
    matches!(
        argv,
        [b"nextest", b"run", ..] | [b"cargo", b"nextest", b"run", ..]
    )
}

/// Drops passed tests, build progress and rules. Compiler warnings, slow and
/// leaky tests and the output of failed tests stay.
pub(super) fn compact(input: &[u8]) -> Option<Vec<u8>> {
    let mut has_start = false;
    let mut has_summary = false;
    let mut output = Vec::new();
    // Inside what a failed test printed, with the blank lines not shown yet.
    let mut in_test_output = false;
    let mut blank_lines = 0;
    for raw in input.split(is_newline) {
        let clean = strip_ansi_csi(raw);
        let line = clean.trim_ascii();
        if line.starts_with(b"Starting ")
            && (find_subslice(line, b" tests across ").is_some()
                || find_subslice(line, b" test across ").is_some())
        {
            has_start = true;
            continue;
        }
        has_summary |= line.starts_with(b"Summary [");
        if is_output_heading(line) {
            in_test_output = true;
            blank_lines = 0;
        } else if is_status(line) || !line.is_empty() && is_rule(line) {
            in_test_output = false;
        } else if in_test_output {
            if line.is_empty() {
                blank_lines += 1;
            } else {
                output.resize(output.len() + std::mem::take(&mut blank_lines), b'\n');
                append_line(&mut output, clean.trim_ascii_end());
            }
            continue;
        }
        if !is_noise(line) {
            append_line(&mut output, clean.trim_ascii_end());
        }
    }
    (has_start && has_summary).then(|| super::backtrace::compact(&output).unwrap_or(output))
}

fn is_noise(line: &[u8]) -> bool {
    line.is_empty()
        || starts_with_any(
            line,
            &[
                b"PASS [".as_slice(),
                b"Nextest run ID ",
                b"Compiling ",
                b"Checking ",
                b"Finished ",
            ],
        )
        || is_rule(line)
}

fn is_rule(line: &[u8]) -> bool {
    line.chunks(3).all(|character| character == "─".as_bytes())
}

/// `stdout ───`, or `--- STDOUT:   crate test ---` from older versions.
fn is_output_heading(line: &[u8]) -> bool {
    [
        "stdout ─",
        "stderr ─",
        "output ─",
        "--- STDOUT: ",
        "--- STDERR: ",
    ]
    .iter()
    .any(|heading| line.starts_with(heading.as_bytes()))
}

/// `FAIL [   0.005s] crate test`, `TRY 2 PASS [` or `Summary [`
fn is_status(line: &[u8]) -> bool {
    let Some(end) = find_subslice(line, b" [") else {
        return false;
    };
    let time = line[end + 2..].trim_ascii_start();
    (line[..end] == *b"Summary" || !line[..end].iter().any(u8::is_ascii_lowercase))
        && line[..end].iter().any(u8::is_ascii_uppercase)
        && time
            .first()
            .is_some_and(|byte| byte.is_ascii_digit() || *byte == b'>')
        && find_subslice(time, b"s] ").is_some()
}
