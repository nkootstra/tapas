use crate::filters::{is_newline, is_space};

pub(super) fn matches_pytest(input: &[u8]) -> bool {
    if find_subslice(input, b"test session starts").is_some()
        || find_subslice(input, b"passed in ").is_some()
        || find_subslice(input, b"failed in ").is_some()
    {
        return true;
    }
    if find_subslice(input, b"collected ").is_some() {
        return input.split(is_newline).any(|line| {
            find_subslice(line, b"collected ").is_some() && find_subslice(line, b" item").is_some()
        });
    }
    false
}

pub(super) fn apply_pytest(stdout: &[u8], stderr: &[u8]) -> Option<Vec<u8>> {
    let mut output = Vec::with_capacity(stdout.len() + stderr.len());
    scan_pytest(stdout, &mut output)?;
    scan_pytest(stderr, &mut output)?;
    if has_pytest_failure(&output) {
        Some(head_tail(output, 120, 80))
    } else if has_pytest_success(stdout) || has_pytest_success(stderr) {
        Some(b"all tests passed\n".to_vec())
    } else {
        None
    }
}

pub(super) fn compact_session(stdout: &[u8], exit_code: i32, has_stderr: bool) -> Option<Vec<u8>> {
    if exit_code != 0 {
        return None;
    }
    if !stdout.starts_with(b"\x1b[") {
        return compact_report(stdout, stdout, has_stderr);
    }

    compact_report(&pytest_text(stdout)?, stdout, has_stderr)
}

// Quiet reports lack a session header. Validate progress against the final
// count and keep everything after the first complete progress block.
fn compact_quiet(stdout: &[u8], passes: usize, clean: bool) -> Option<Vec<u8>> {
    let mut dots = 0;
    let mut output = Vec::new();
    let mut rest = stdout;
    for raw in stdout.split_inclusive(|b| *b == b'\n') {
        let line = raw.strip_suffix(b"\n")?;
        let (false, marks) = file_marks(line)? else {
            return None;
        };
        let passed = marks.iter().filter(|b| **b == b'.').count();
        dots += passed;
        if passed != marks.len() {
            if clean {
                return None;
            }
            output.extend_from_slice(raw);
        }
        rest = &rest[raw.len()..];
        if line.ends_with(b"[100%]") {
            if dots != passes || output.len() + rest.len() == stdout.len() {
                return None;
            }
            output.extend_from_slice(rest);
            return Some(output);
        }
    }
    None
}

fn pytest_text(input: &[u8]) -> Option<std::borrow::Cow<'_, [u8]>> {
    // Only strip pytest's color and emphasis codes. A general escape parser
    // could swallow diagnostic text after an incomplete control sequence.
    for escape in input.split(|b| *b == 0x1b).skip(1) {
        let params = escape.strip_prefix(b"[")?;
        if params.iter().find(|b| !b.is_ascii_digit() && **b != b';') != Some(&b'm') {
            return None;
        }
    }
    Some(strip_ansi(input))
}

// Warnings may contain "ERROR" or even examples of progress output.
// Keep the detail sections out of the traceback and progress scanners.
fn compact_report(stdout: &[u8], original: &[u8], has_stderr: bool) -> Option<Vec<u8>> {
    let mut lines = stdout.strip_suffix(b"\n")?.split(is_newline);
    let last = lines.next_back()?;
    let quiet = !last.starts_with(b"=");
    let summary = if quiet {
        last
    } else {
        if framed_title(lines.next()?, b"====")? != b"test session starts"
            || !lines.clone().next()?.starts_with(b"platform ")
        {
            return None;
        }
        framed_title(last, b"====")?
    };
    let digits = summary.iter().take_while(|b| b.is_ascii_digit()).count();
    // Without stderr, clean quiet sessions already have a shorter summary.
    let clean = (!quiet || has_stderr) && has_pytest_success(summary);
    if digits == 0
        || !(clean || summary[digits..].starts_with(b" passed, "))
        || find_subslice(summary, b" in ").is_none()
        || contains_any(summary, &[b" failed", b" error"])
    {
        return None;
    }

    let passes = std::str::from_utf8(&summary[..digits])
        .ok()?
        .parse::<usize>()
        .ok();
    if quiet {
        if !matches!(summary.last(), Some(b's' | b')')) {
            return None;
        }
        return compact_quiet(stdout, passes?, clean);
    }
    let layout = complete_file_progress(lines.clone(), passes);
    let mut output = Vec::with_capacity(stdout.len());
    let mut collected = false;
    let mut in_details = false;
    let mut removed = 0usize;
    let mut trailing = false;
    for line in lines {
        let title = framed_title(line, b"====");
        in_details |= title.is_some();
        if !in_details && !collected && collection_line(line) {
            collected = true;
        } else if collected && !line.is_empty() {
            if in_details {
                trailing = true;
            } else {
                // Session-finish hooks can print examples of passing rows.
                in_details = line.ends_with(b"[100%]");
                let passing = if let Some(layout) = layout {
                    file_marks(line).is_some_and(|(named, marks)| {
                        (!named || matches!(layout, FileLayout::SingleLine))
                            && marks.iter().all(|b| *b == b'.')
                    })
                } else {
                    passing_progress(line)
                };
                if passing {
                    removed += 1;
                    continue;
                }
            }
        }
        if title == Some(b"warnings summary") {
            append_line(&mut output, b"warnings summary");
        } else {
            append_line(&mut output, line);
        }
    }
    // Keep the short summary for ordinary clean runs, including split rows.
    if clean && (removed == 0 || (!has_stderr && !trailing)) {
        return None;
    }
    // A plugin can also print a progress example during the run.
    if layout.is_none() && removed > 0 && passes != Some(removed) {
        return Some(original.to_vec());
    }
    append_line(&mut output, summary);
    Some(output)
}

// Trim only outside the spaces so padding characters in test IDs survive.
fn framed_title<'a>(line: &'a [u8], frame: &[u8]) -> Option<&'a [u8]> {
    if !line.starts_with(frame) || !line.ends_with(frame) {
        return None;
    }
    trim_bytes(line, |byte| byte == frame[0])
        .strip_prefix(b" ")?
        .strip_suffix(b" ")
        .filter(|title| !title.is_empty())
}

fn has_pytest_success(input: &[u8]) -> bool {
    // A passing count can also appear in a mixed summary or earlier test output.
    let Some(last) = input
        .split(is_newline)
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

fn collection_line(line: &[u8]) -> bool {
    line.starts_with(b"collecting ... collected ") || line.starts_with(b"collected ")
}

#[derive(Clone, Copy)]
enum FileLayout {
    SingleLine,
    Wrapped,
}

// Keep filenames in wrapped runs so a later skip still has a file.
// Count dots on retained rows too, up to the end of pytest progress.
fn complete_file_progress<'a>(
    mut lines: impl Iterator<Item = &'a [u8]>,
    passes: Option<usize>,
) -> Option<FileLayout> {
    lines.find(|line| collection_line(line))?;
    let mut dots = 0;
    let mut layout = FileLayout::SingleLine;
    for (index, line) in lines.skip_while(|line| line.is_empty()).enumerate() {
        let (named, marks) = file_marks(line)?;
        if !named {
            if index == 0 {
                return None;
            }
            layout = FileLayout::Wrapped;
        }
        dots += marks.iter().filter(|b| **b == b'.').count();
        if line.ends_with(b"[100%]") {
            return (passes == Some(dots)).then_some(layout);
        }
    }
    None
}

fn file_marks(line: &[u8]) -> Option<(bool, &[u8])> {
    // Pytest pads the percentage to three columns and separates it from the marks.
    if !matches!(line, [.., b' ', b'[', _, _, _, b'%', b']']) {
        return None;
    }
    let body = progress_body(line)?;
    let (named, marks) = match body.iter().position(|b| b.is_ascii_whitespace()) {
        Some(space) if body[..space].ends_with(b".py") => (true, &body[space + 1..]),
        Some(_) => return None,
        None => (false, body),
    };
    (!marks.is_empty() && marks.iter().all(|b| matches!(b, b'.' | b's' | b'x' | b'X')))
        .then_some((named, marks))
}

fn progress_body(line: &[u8]) -> Option<&[u8]> {
    let body = line.strip_suffix(b"%]")?;
    let index = body.iter().rposition(|b| *b == b'[')?;
    let percent = body[index + 1..].trim_ascii_start();
    matches!(percent, [b'0'..=b'9'] | [b'0'..=b'9', b'0'..=b'9'] | b"100")
        .then(|| body[..index].trim_ascii_end())
}

// Verbose progress rows can follow a failure without a separating blank
// line. Only discard a complete passing row within the test run.
fn passing_progress(line: &[u8]) -> bool {
    let Some(node) = progress_body(line).and_then(|body| body.strip_suffix(b" PASSED")) else {
        return false;
    };
    find_subslice(node, b".py::")
        .is_some_and(|end| end > 0 && !node[..end].iter().any(u8::is_ascii_whitespace))
}

// Quiet reports have no session header. Only discard plain progress before
// a clean summary: captured output and plugin messages can look like failures.
fn quiet_has_details(input: &[u8]) -> bool {
    let mut lines = input.split(is_newline);
    let Some(last) = lines.rfind(|line| !line.trim_ascii().is_empty()) else {
        return false;
    };
    let Some(summary) = pytest_text(last) else {
        return true;
    };
    let summary = summary.trim_ascii();
    if summary.starts_with(b"=") || !has_pytest_success(summary) {
        return false;
    }

    let mut dots = 0;
    for line in lines {
        let Some(plain) = pytest_text(line) else {
            return true;
        };
        let line = plain.strip_suffix(b"\r").unwrap_or(&plain);
        let marks = match file_marks(line) {
            Some((false, marks)) => marks,
            _ => line,
        };
        if marks.is_empty() || !marks.iter().all(|b| *b == b'.') {
            return true;
        }
        dots += marks.len();
    }
    let count = summary.split(is_space).next().unwrap_or_default();
    dots != 0 && std::str::from_utf8(count).ok().and_then(|n| n.parse().ok()) != Some(dots)
}

fn scan_pytest(input: &[u8], output: &mut Vec<u8>) -> Option<()> {
    if quiet_has_details(input) {
        return None;
    }
    let mut in_error_context = false;
    let mut after_diagnostic = false;
    let mut running = false;
    for raw in input.split(is_newline) {
        let stripped = strip_ansi(raw);
        let line = stripped.trim_ascii();
        if line.is_empty() {
            in_error_context = false;
            continue;
        }
        // Configuration can request timings without --durations in argv.
        if line.starts_with(b"=")
            && framed_title(line, b"=").is_some_and(|title| {
                title.starts_with(b"slowest ") && title.ends_with(b" durations")
            })
        {
            return None;
        }
        if collection_line(line) {
            running = true;
        } else if line.starts_with(b"====") || line.starts_with(b"___") {
            running = false;
        } else if running && passing_progress(line) {
            continue;
        }
        let location = after_diagnostic && is_traceback_location(line);
        after_diagnostic = line.starts_with(b"E   ") || line.starts_with(b">   ");
        if let Some(title) = framed_title(line, b"___") {
            in_error_context |= should_keep_pytest(title);
            append_line(output, title);
            continue;
        }
        if should_keep_pytest(line) {
            in_error_context = true;
            if let Some(title) = framed_title(line, b"=") {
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
    Some(())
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
            .split(is_newline)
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
