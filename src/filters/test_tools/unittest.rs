use super::super::{append_line, find_subslice, is_newline, rfind_subslice};

/// Shortens a Python `unittest` report: passing rows, progress dots and rulers
/// go, everything a test printed or a failure says stays.
pub(super) fn compact(input: &[u8]) -> Option<Vec<u8>> {
    let summary = b"-".repeat(70);
    let end = rfind_subslice(input, b"\nRan ")?;
    if !input[..end].ends_with(&summary) {
        return None;
    }
    let progress = progress_only(&input[..end], &input[end + 5..]);
    let mut output = Vec::with_capacity(input.len() / 2);
    let mut in_failures = false;
    let mut blank = 0usize;
    let mut after_ruler = false;
    // A test with a docstring puts its name on a line of its own.
    let mut name: Option<&[u8]> = None;
    for line in input.split_inclusive(is_newline) {
        let text = line.trim_ascii_end();
        if is_ruler(text) {
            in_failures = true;
            after_ruler = true;
            blank = 0;
            continue;
        }
        if text.is_empty() {
            blank += 1;
            continue;
        }
        let held = name.take();
        if !in_failures {
            let row = is_test_name(text);
            // Two results on one line mean another test's output is in between.
            let passed = text.strip_suffix(b" ... ok").is_some_and(|test| {
                find_subslice(test, b" ... ").is_none() && (row || held.is_some())
            });
            if passed {
                blank = 0;
                continue;
            }
            if progress && is_progress(text) {
                blank = 0;
                continue;
            }
            if let Some(held) = held {
                append_line(&mut output, held);
            }
            if row && text.ends_with(b")") {
                name = Some(text);
                continue;
            }
        }
        if after_ruler && text == b"Traceback (most recent call last):" {
            after_ruler = false;
            continue;
        }
        after_ruler = false;
        if !text.starts_with(b"FAILED (") && !text.starts_with(b"OK") {
            output.resize(output.len() + blank, b'\n');
        }
        blank = 0;
        // Spaces at the end can be the difference that a failure shows.
        append_line(&mut output, line.strip_suffix(b"\n").unwrap_or(line));
    }
    Some(output)
}

fn is_progress(line: &[u8]) -> bool {
    !line.is_empty() && line.iter().all(|byte| b".sFExu".contains(byte))
}

/// Reports whether the lines of dots hold one mark for each test that ran.
/// Otherwise a test printed something that looks the same.
fn progress_only(report: &[u8], count: &[u8]) -> bool {
    let marks: usize = report
        .split(is_newline)
        .map(<[u8]>::trim_ascii_end)
        .take_while(|line| !is_ruler(line))
        .filter(|line| is_progress(line))
        .map(<[u8]>::len)
        .sum();
    let digits = count
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    find_subslice(report, b" ... ok").is_none() && count[..digits] == *marks.to_string().as_bytes()
}

fn is_ruler(line: &[u8]) -> bool {
    line.len() == 70 && matches!(line[0], b'=' | b'-') && line.iter().all(|byte| *byte == line[0])
}

/// `test_name (module.Class)`, with or without a result after it.
fn is_test_name(line: &[u8]) -> bool {
    line.starts_with(b"test") && find_subslice(line, b" (").is_some()
}
