pub(super) fn matches_jest(input: &[u8]) -> bool {
    find_subslice(input, b"Test Suites:").is_some()
        || find_subslice(input, b"Test Files").is_some()
        || input.starts_with(b"Tests:")
        || find_subslice(input, b"\nTests:").is_some()
}

pub(super) fn apply_jest(stdout: &[u8], stderr: &[u8]) -> Option<Vec<u8>> {
    let mut output = Vec::with_capacity(stdout.len() + stderr.len());
    scan_jest(stdout, &mut output);
    scan_jest(stderr, &mut output);
    if has_jest_failure(&output) {
        Some(head_tail(output, 120, 80))
    } else if has_jest_success(stdout) || has_jest_success(stderr) {
        Some(b"all tests passed\n".to_vec())
    } else {
        None
    }
}

fn has_jest_success(input: &[u8]) -> bool {
    find_subslice(input, b"Ran all test suites").is_some()
        || input.split(|byte| *byte == b'\n').any(|line| {
            find_subslice(line, b"Tests:").is_some()
                && nonzero_count_before(line, b"passed")
                && !nonzero_count_before(line, b"failed")
        })
}

fn scan_jest(input: &[u8], output: &mut Vec<u8>) {
    let mut in_error_context = false;
    for raw in input.split(|byte| *byte == b'\n') {
        let stripped = strip_ansi(raw);
        let line = stripped.trim_ascii();
        if line.is_empty() {
            in_error_context = false;
            continue;
        }
        if line.starts_with(b"PASS ") || line.starts_with(b"PASS\t") {
            in_error_context = false;
            continue;
        }
        if line.starts_with("✓ ".as_bytes())
            || line.starts_with(b"Snapshots:")
            || line.starts_with(b"Time:")
            || line.starts_with(b"Ran all")
        {
            continue;
        }
        if is_stack_location(line) {
            // Frames inside dependencies and Node internals rarely help;
            // the test's own file:line is what the agent needs.
            if !is_dependency_frame(line) {
                in_error_context = true;
                append_line(output, line);
            }
            continue;
        }
        if should_keep_jest(line) {
            in_error_context = true;
            append_line(output, line);
        } else if in_error_context {
            append_line(output, line);
        }
    }
}

fn should_keep_jest(line: &[u8]) -> bool {
    contains_any(
        line,
        &[
            b"FAIL ".as_slice(),
            b"FAIL\t",
            "● ".as_bytes(),
            b"Expected:",
            b"Received:",
            b"expect(",
            b"Error:",
            b"Test Suites:",
            b"Tests:",
            b"Test Files",
            "✗ ".as_bytes(),
            "✕ ".as_bytes(),
            b" failed",
            b"Failed",
            b">   ",
            b"E   ",
        ],
    )
}

/// A stack frame (`at fn (file:line:col)`) or vitest's `❯ file:line:col`
/// marker. Lines are trimmed before this check, so indentation is gone.
fn is_stack_location(line: &[u8]) -> bool {
    line.starts_with(b"at ") || line.starts_with("\u{276f} ".as_bytes())
}

fn is_dependency_frame(line: &[u8]) -> bool {
    find_subslice(line, b"node_modules/").is_some()
        || find_subslice(line, b"node:internal").is_some()
}

fn has_jest_failure(input: &[u8]) -> bool {
    if find_subslice(input, b"FAIL").is_some() || find_subslice(input, "●".as_bytes()).is_some() {
        return true;
    }
    input
        .split(|byte| *byte == b'\n')
        .any(|line| nonzero_count_before(line, b"failed"))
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
use super::cargo::head_tail;
use super::{append_line, contains_any, find_subslice, strip_ansi};
