use super::super::{append_line, find_subslice, starts_with_any, strip_ansi};

/// Whether a stream holds the end of a `deno test` run.
pub(super) fn has_report(input: &[u8]) -> bool {
    find_subslice(input, b" passed").is_some()
        && input
            .split(|byte| *byte == b'\n')
            .filter(|line| find_subslice(line, b" passed").is_some())
            .any(|line| is_summary(&strip_ansi(line)))
}

/// Drops the passed tests of `deno test`, with the headers of files and groups
/// that nothing is left of, the frames of Deno's own test runner and the list
/// that repeats the names of the errors above it. What tests printed stays.
pub(super) fn compact(input: &[u8]) -> Option<Vec<u8>> {
    if !has_report(input) {
        return None;
    }
    let mut output = Vec::with_capacity(input.len() / 4);
    // Headers that nothing was printed under so far.
    let mut open: Vec<Vec<u8>> = Vec::new();
    let mut part = Part::Outside;
    let mut printed = false;
    let mut errors = 0;
    for line in input
        .strip_suffix(b"\n")
        .unwrap_or(input)
        .split(|byte| *byte == b'\n')
    {
        let text = strip_ansi(line);
        let text = text.trim_ascii_end();
        if printed {
            printed = !text.ends_with(b"output end -----");
            append_line(&mut output, text);
            continue;
        }
        if is_summary(text) {
            close(&mut output, &mut open);
            append_line(&mut output, text);
            part = Part::Outside;
            continue;
        }
        match part {
            Part::Errors if text == b" FAILURES" => {
                part = Part::Failures;
                continue;
            }
            Part::Errors => {
                if find_subslice(text, b"(ext:cli/40_test").is_none() {
                    append_line(&mut output, text);
                }
                continue;
            }
            Part::Failures => {
                if text.is_empty() {
                    continue;
                }
                // The names have the order of the errors.
                match find_subslice(&output[errors..], text) {
                    Some(at) => errors += at,
                    None => append_line(&mut output, text),
                }
                continue;
            }
            Part::Outside | Part::Tests => {}
        }
        if text == b" ERRORS" {
            close(&mut output, &mut open);
            part = Part::Errors;
            errors = output.len();
            append_line(&mut output, text);
        } else if is_file_header(text) {
            close(&mut output, &mut open);
            part = Part::Tests;
            open.push(text.to_vec());
        } else if part == Part::Tests && text.ends_with(b" ...") {
            open.push(text.to_vec());
        } else if (part == Part::Tests || text.starts_with(b"./"))
            && let Some(header) = passed_test(text)
        {
            if open.last().is_some_and(|last| last == header) {
                open.pop();
            }
        } else if !(is_progress(text) || part == Part::Tests && text.is_empty()) {
            printed = text.starts_with(b"------- ") && text.ends_with(b"output -------");
            for header in open.drain(..) {
                append_line(&mut output, &header);
            }
            append_line(&mut output, text);
        }
    }
    for header in open {
        append_line(&mut output, &header);
    }
    Some(output)
}

/// Drops the files that Deno downloaded and checked, which it prints to the
/// other stream than its report.
pub(super) fn without_progress(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    for line in input.split_inclusive(|byte| *byte == b'\n') {
        if !is_progress(strip_ansi(line).trim_ascii_end()) {
            output.extend_from_slice(line);
        }
    }
    output
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Outside,
    Tests,
    Errors,
    Failures,
}

/// Forgets the header of a finished file. A group that never ended stays.
fn close(output: &mut Vec<u8>, open: &mut Vec<Vec<u8>>) {
    if open.len() > 1 {
        for header in open.iter() {
            append_line(output, header);
        }
    }
    open.clear();
}

/// `ok | 7 passed (8 steps) | 0 failed | 1 ignored (56ms)`
fn is_summary(text: &[u8]) -> bool {
    text.strip_prefix(b"ok | ")
        .or_else(|| text.strip_prefix(b"FAILED | "))
        .is_some_and(|rest| {
            rest.first().is_some_and(u8::is_ascii_digit)
                && find_subslice(rest, b" passed").is_some()
                && find_subslice(rest, b" failed").is_some()
        })
}

/// `running 6 tests from ./a_test.ts`
fn is_file_header(text: &[u8]) -> bool {
    text.strip_prefix(b"running ").is_some_and(|rest| {
        let rest = &rest[rest.iter().take_while(|byte| byte.is_ascii_digit()).count()..];
        rest.starts_with(b" test from ") || rest.starts_with(b" tests from ")
    })
}

/// The header `adds ...` that `adds ... ok (140µs)` ends.
fn passed_test(text: &[u8]) -> Option<&[u8]> {
    const RESULT: &[u8] = b" ok (";
    let time = text.iter().rposition(|byte| *byte == b'(')? + 1;
    let header = text[..time].strip_suffix(RESULT)?;
    let time = text[time..].strip_suffix(b")")?;
    (header.ends_with(b" ...")
        && time.first().is_some_and(u8::is_ascii_digit)
        && time.ends_with(b"s")
        && !time.contains(&b' '))
    .then_some(header)
}

/// `Check a_test.ts` or `Download https://jsr.io/@std/assert/meta.json`
fn is_progress(text: &[u8]) -> bool {
    let is_module = |file: &[u8]| {
        !file.contains(&b' ')
            && [
                &b".ts"[..],
                b".tsx",
                b".mts",
                b".cts",
                b".js",
                b".jsx",
                b".mjs",
                b".cjs",
            ]
            .iter()
            .any(|kind| file.ends_with(kind))
    };
    let is_registry = |url: &[u8]| {
        starts_with_any(
            url,
            &[&b"https://jsr.io/"[..], b"https://registry.npmjs.org/"],
        )
    };
    text.strip_prefix(b"Check ").is_some_and(is_module)
        || text
            .strip_prefix(b"Download ")
            .is_some_and(|url| is_module(url) || is_registry(url))
}
