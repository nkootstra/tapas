pub(super) fn matches_pytest(input: &[u8]) -> bool {
    if find_subslice(input, b"test session starts").is_some()
        || find_subslice(input, b"passed in ").is_some()
        || find_subslice(input, b"failed in ").is_some()
    {
        return true;
    }
    if find_subslice(input, b"collected ").is_some() {
        return input.split(|byte| *byte == b'\n').any(|line| {
            find_subslice(line, b"collected ").is_some() && find_subslice(line, b" item").is_some()
        });
    }
    false
}

pub(super) fn apply_pytest(stdout: &[u8], stderr: &[u8]) -> Option<Vec<u8>> {
    let mut output = Vec::with_capacity(stdout.len() + stderr.len());
    scan_pytest(stdout, &mut output);
    scan_pytest(stderr, &mut output);
    if has_pytest_failure(&output) {
        Some(head_tail(output, 120, 80))
    } else if has_pytest_success(stdout) || has_pytest_success(stderr) {
        Some(b"all tests passed\n".to_vec())
    } else {
        None
    }
}

pub(super) fn compact_session(stdout: &[u8], stderr: &[u8], exit_code: i32) -> Option<Vec<u8>> {
    if exit_code != 0 || !stderr.is_empty() {
        return None;
    }
    if !stdout.starts_with(b"\x1b[") {
        return compact_mixed_report(stdout);
    }

    // Only strip pytest's color and emphasis codes. A general escape parser
    // could swallow diagnostic text after an incomplete control sequence.
    for escape in stdout.split(|b| *b == 0x1b).skip(1) {
        let params = escape.strip_prefix(b"[")?;
        if params.iter().find(|b| !b.is_ascii_digit() && **b != b';') != Some(&b'm') {
            return None;
        }
    }
    compact_mixed_report(&strip_ansi(stdout))
}

// A warning may itself contain "ERROR". Keep the report body intact instead
// of passing those lines through the traceback scanner.
pub(super) fn compact_mixed_report(stdout: &[u8]) -> Option<Vec<u8>> {
    fn banner(line: &str) -> Option<&str> {
        line.strip_prefix("====")?
            .strip_suffix("====")?
            .trim_matches('=')
            .strip_prefix(' ')?
            .strip_suffix(' ')
    }

    let report = std::str::from_utf8(stdout).ok()?.strip_suffix('\n')?;
    let (header, rest) = report.split_once('\n')?;
    let (body, footer) = rest.rsplit_once('\n')?;
    let summary = banner(footer)?;
    let (passed, _) = summary.split_once(" passed, ")?;
    if banner(header)? != "test session starts"
        || !body.starts_with("platform ")
        || passed.is_empty()
        || !passed.bytes().all(|b| b.is_ascii_digit())
        || !summary.contains(" in ")
        || summary.contains(" failed")
        || summary.contains(" error")
    {
        return None;
    }

    let mut output = Vec::with_capacity(stdout.len());
    for line in body.split('\n') {
        if banner(line) == Some("warnings summary") {
            append_line(&mut output, b"warnings summary");
        } else {
            append_line(&mut output, line.as_bytes());
        }
    }
    append_line(&mut output, summary.as_bytes());
    Some(output)
}

fn has_pytest_success(input: &[u8]) -> bool {
    // A passing count can also appear in a mixed summary or earlier test output.
    let Some(last) = input
        .split(|b| *b == b'\n')
        .rfind(|line| !line.trim_ascii().is_empty())
    else {
        return false;
    };
    let stripped = strip_ansi(last);
    let line = trim_bytes(stripped.trim_ascii(), |b| matches!(b, b'=' | b' '));
    let digits = line.iter().take_while(|b| b.is_ascii_digit()).count();
    let Some(duration) = line[digits..]
        .strip_prefix(b" passed in ")
        .and_then(|tail| tail.strip_suffix(b"s"))
    else {
        return false;
    };
    line[..digits].iter().any(|b| *b != b'0')
        && duration.first().is_some_and(u8::is_ascii_digit)
        && duration.iter().all(|b| b.is_ascii_digit() || *b == b'.')
}

fn scan_pytest(input: &[u8], output: &mut Vec<u8>) {
    let mut in_error_context = false;
    let mut after_diagnostic = false;
    for raw in input.split(|byte| *byte == b'\n') {
        let stripped = strip_ansi(raw);
        let line = stripped.trim_ascii();
        if line.is_empty() {
            in_error_context = false;
            continue;
        }
        let location = after_diagnostic && is_traceback_location(line);
        after_diagnostic = line.starts_with(b"E   ") || line.starts_with(b">   ");
        // Pytest pads each failure title to terminal width. Strip only the
        // padding outside the spaces so underscores in test IDs survive.
        if line.starts_with(b"___")
            && line.ends_with(b"___")
            && let Some(title) = trim_bytes(line, |byte| byte == b'_')
                .strip_prefix(b" ")
                .and_then(|s| s.strip_suffix(b" "))
            && !title.is_empty()
        {
            in_error_context |= should_keep_pytest(title);
            append_line(output, title);
            continue;
        }
        if should_keep_pytest(line) {
            in_error_context = true;
            if line.starts_with(b"=")
                && line.ends_with(b"=")
                && let Some(title) = trim_bytes(line, |byte| byte == b'=')
                    .strip_prefix(b" ")
                    .and_then(|s| s.strip_suffix(b" "))
                && !title.is_empty()
            {
                if !matches!(title, b"FAILURES" | b"short test summary info") {
                    append_line(output, title);
                }
            } else {
                append_line(output, line);
            }
        } else if in_error_context || location {
            append_line(output, line);
        }
    }
}

// A blank line separates the assertion from its location. Keep the location
// without opening a new block that would pull in the next test's source.
fn is_traceback_location(line: &[u8]) -> bool {
    let Some(offset) = find_subslice(line, b".py:") else {
        return false;
    };
    let suffix = &line[offset + 4..];
    let digits = suffix.iter().take_while(|b| b.is_ascii_digit()).count();
    digits > 0 && suffix[digits..].starts_with(b":")
}

fn should_keep_pytest(line: &[u8]) -> bool {
    contains_any(
        line,
        &[
            b"FAILED".as_slice(),
            b"ERROR",
            b"failed",
            b"error",
            b"assert",
            b"collected",
            b"short test summary",
            b"==== ",
            b">   ",
            b"E   ",
        ],
    )
}

fn has_pytest_failure(input: &[u8]) -> bool {
    find_subslice(input, b"FAILED").is_some()
        || find_subslice(input, b"ERROR").is_some()
        || input
            .split(|byte| *byte == b'\n')
            .any(|line| nonzero_count_before(line, b"failed"))
}

fn trim_bytes(input: &[u8], predicate: impl Fn(u8) -> bool) -> &[u8] {
    let start = input
        .iter()
        .position(|byte| !predicate(*byte))
        .unwrap_or(input.len());
    let end = input
        .iter()
        .rposition(|byte| !predicate(*byte))
        .map_or(start, |position| position + 1);
    &input[start..end]
}
use super::cargo::head_tail;
use super::jest::nonzero_count_before;
use super::{append_line, contains_any, find_subslice, strip_ansi};
