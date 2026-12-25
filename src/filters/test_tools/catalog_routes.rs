use super::jest::{code_frame, is_source_line};
use super::{append_line, find_subslice, strip_ansi};
use crate::filters::contains_ignore_ascii_case;
use crate::filters::is_newline;
use std::borrow::Cow;

pub(super) fn ctest_route(argv: &[&[u8]]) -> bool {
    argv.first() == Some(&b"ctest".as_slice())
}

pub(super) fn matches_ctest(stdout: &[u8], stderr: &[u8]) -> bool {
    [stdout, stderr].into_iter().any(|input| {
        input.split(is_newline).any(|line| {
            line.starts_with(b"100% tests passed")
                || line.starts_with(b"Total Test time")
                || line.contains(&b'%') && line.contains(&b'#')
                || contains_ignore_ascii_case(line, b"tests failed")
        })
    })
}

/// Drops passed tests and the line that announces each test.
pub(super) fn compact_ctest(stdout: &[u8], stderr: &[u8]) -> Vec<u8> {
    let mut output = Vec::new();
    for line in [stdout, stderr]
        .into_iter()
        .flat_map(|s| s.split(is_newline))
    {
        let text = line.trim_ascii();
        if !(text.is_empty() || is_ctest_progress(text) || text.starts_with(b"Test project ")) {
            append_line(&mut output, line.trim_ascii_end());
        }
    }
    output
}

/// `Start 3: cart.total` or `3/18 Test  #3: cart.total ....   Passed    0.01 sec`
fn is_ctest_progress(text: &[u8]) -> bool {
    if let Some(started) = text.strip_prefix(b"Start ") {
        let number = started.trim_ascii_start();
        let digits = number.iter().take_while(|byte| byte.is_ascii_digit());
        let digits = digits.count();
        return digits > 0 && number[digits..].starts_with(b": ");
    }
    find_subslice(text, b" Test ").is_some_and(|at| text[at..].contains(&b'#'))
        && find_subslice(text, b".   Passed ").is_some()
}

/// Drops the passed tests of each finished ctest run and keeps every other line.
/// The summary at the end names the tests that failed.
pub(super) fn compact_ctest_in_script(input: &[u8]) -> Option<Vec<u8>> {
    find_subslice(input, b"% tests passed")?;
    let mut output = Vec::with_capacity(input.len());
    let mut run = Vec::new();
    for line in input.split_inclusive(is_newline) {
        let text = line.trim_ascii();
        if text.starts_with(b"Test project ") {
            // The run before this one has no summary, so it stays as it is.
            output.extend(run.concat());
            run = vec![line];
        } else if run.is_empty() {
            output.extend_from_slice(line);
        } else if find_subslice(text, b"% tests passed").is_some() {
            run.retain(|line| !is_ctest_progress(line.trim_ascii()));
            output.extend(run.concat());
            output.extend_from_slice(line);
            run.clear();
        } else {
            run.push(line);
        }
    }
    output.extend(run.concat());
    (output.len() < input.len()).then_some(output)
}

/// Drops the progress of browsers that Playwright downloaded. The last progress of
/// a download that stopped stays.
pub(super) fn compact_browser_downloads(input: &[u8]) -> Option<Vec<u8>> {
    find_subslice(input, "■| 100% of ".as_bytes())?;
    let mut output = Vec::with_capacity(input.len());
    let mut lines = input.split_inclusive(is_newline).peekable();
    while let Some(line) = lines.next() {
        let done = is_download_progress(line)
            && lines.peek().is_some_and(|next| {
                is_download_progress(next) || find_subslice(next, b" downloaded to ").is_some()
            });
        if !done {
            output.extend_from_slice(line);
        }
    }
    Some(output)
}

/// `|■■■■■■■■        |  50% of 1.4 MiB`
fn is_download_progress(line: &[u8]) -> bool {
    let text = strip_ansi(line);
    let text = text.trim_ascii();
    text.starts_with(b"|") && text.ends_with(b"iB") && find_subslice(text, b"% of ").is_some()
}

/// Without `--reporter` the output tells whether a text reporter ran.
pub(super) fn playwright_route(argv: &[&[u8]]) -> bool {
    reporter(argv).is_none_or(|reporter| matches!(reporter, b"list" | b"line" | b"dot"))
}

pub(super) fn matches_playwright(input: &[u8]) -> bool {
    let mut lines = input.split(is_newline).map(|line| line.trim_ascii());
    lines.any(playwright_running_line) && lines.any(playwright_summary)
}

/// Shortens the runs of Playwright between what other tools printed.
pub(super) fn compact_playwright_in_script(input: &[u8]) -> Option<Vec<u8>> {
    find_subslice(input, b"Running ")?;
    let text = strip_ansi(input);
    let lines: Vec<_> = text.split_inclusive(is_newline).collect();
    let mut output = Vec::with_capacity(text.len());
    let mut rest = 0;
    for (start, line) in lines.iter().enumerate() {
        if start < rest || !playwright_running_line(line) {
            continue;
        }
        let run = &lines[start + 1..];
        let run = &run[..run
            .iter()
            .position(|line| playwright_running_line(line))
            .unwrap_or(run.len())];
        if let Some(last) = run.iter().rposition(|line| playwright_summary(line)) {
            let end = start + last + 2;
            output.extend(lines[rest..start].concat());
            output.extend(compact_playwright(&lines[start..end].concat()));
            rest = end;
        }
    }
    (rest > 0).then(|| {
        output.extend(lines[rest..].concat());
        output
    })
}

/// Drops passed tests, progress and the source around a failing line. What the
/// tests printed, failure blocks and the names in the summary stay.
pub(super) fn compact_playwright(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::new();
    let mut in_failure = false;
    let lines: Vec<_> = input.split(is_newline).map(Cow::Borrowed).collect();
    let mut index = 0;
    while let Some(line) = lines.get(index) {
        let line = line.trim_ascii_end();
        let text = line.trim_ascii_start();
        index += 1;
        let title = without_rule(text);
        if title.len() < text.len() {
            // The end of an attachment is only a rule.
            if !title.is_empty() {
                in_failure = true;
                output.extend_from_slice(&line[..line.len() - text.len()]);
                append_line(&mut output, title);
            }
            continue;
        }
        in_failure &= !playwright_summary(text);
        // A title that fills the line has no rule.
        in_failure |= is_failure_title(text);
        // A failure message can hold a table, which has no `^` below a line.
        if in_failure
            && is_source_line(text)
            && let Some((length, _)) = code_frame(&lines[index - 1..])
        {
            for line in &lines[index - 1..index - 1 + length] {
                if line.trim_ascii_start().starts_with(b">") {
                    append_line(&mut output, line.trim_ascii_end());
                }
            }
            index += length - 1;
            continue;
        }
        if !is_dot_reporter_passes(text)
            && !text.starts_with("✓".as_bytes())
            && !is_line_reporter_progress(text)
        {
            append_line(&mut output, line);
        }
    }
    without_equal_retries(&output)
}

/// Prints an error once when each retry of a test failed with the same one. The
/// files that a retry attached stay, without the command that opens a trace.
fn without_equal_retries(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let mut lines = input.split_inclusive(is_newline).peekable();
    let mut first: Option<Vec<&[u8]>> = None;
    while let Some(line) = lines.next() {
        let text = line.trim_ascii();
        // `Usage:` and `npx playwright show-trace FILE`, below the line with FILE.
        if text == b"Usage:"
            && let Some(file) = output.trim_ascii_end().rsplit(is_newline).next()
            && let file = file.trim_ascii()
            && lines
                .next_if(|line| {
                    let line = line.trim_ascii();
                    find_subslice(line, b"playwright show-trace ").is_some() && line.ends_with(file)
                })
                .is_some()
        {
            continue;
        }
        let retry = text
            .strip_prefix(b"Retry #")
            .is_some_and(|number| !number.is_empty() && number.iter().all(u8::is_ascii_digit));
        output.extend_from_slice(line);
        if !retry && !is_failure_title(text) {
            continue;
        }
        let mut error = Vec::new();
        while let Some(line) = lines.next_if(|line| !ends_error(line.trim_ascii())) {
            error.push(line);
        }
        if retry && !error.is_empty() && first.as_ref() == Some(&error) {
            output.truncate(output.trim_ascii_end().len());
            output.extend_from_slice(b": the same error\n");
            continue;
        }
        output.extend(error.concat());
        if !retry {
            first = Some(error);
        }
    }
    output
}

/// Whether what a test attached, its next retry or the next failure starts here.
fn ends_error(line: &[u8]) -> bool {
    line.starts_with(b"attachment #")
        || line.starts_with(b"Error Context: ")
        || line.starts_with(b"Retry #")
        || is_failure_title(line)
        || playwright_summary(line)
}

/// `1) a.spec.js:3:1 › name ─────` without the rule at the end.
fn without_rule(line: &[u8]) -> &[u8] {
    let mut title = line;
    while let Some(rest) = title.strip_suffix("─".as_bytes()) {
        title = rest;
    }
    title.trim_ascii_end()
}

/// `1) a.spec.js:3:1 › name`
fn is_failure_title(line: &[u8]) -> bool {
    let digits = line.iter().take_while(|byte| byte.is_ascii_digit()).count();
    digits > 0
        && line[digits..].starts_with(b") ")
        && find_subslice(line, " › ".as_bytes()).is_some()
}

/// An empty line or one of only `·`.
fn is_dot_reporter_passes(line: &[u8]) -> bool {
    line.chunks(2).all(|dot| dot == "·".as_bytes())
}

/// `[2/3] a.spec.js:3:1 › name`
fn is_line_reporter_progress(line: &[u8]) -> bool {
    let digits = |text: &[u8]| !text.is_empty() && text.iter().all(u8::is_ascii_digit);
    let Some(rest) = line.strip_prefix(b"[") else {
        return false;
    };
    let count = rest.split(|byte| *byte == b']').next().unwrap_or_default();
    count.len() < rest.len()
        && count
            .iter()
            .position(|byte| *byte == b'/')
            .is_some_and(|slash| digits(&count[..slash]) && digits(&count[slash + 1..]))
}

fn reporter<'a>(argv: &'a [&'a [u8]]) -> Option<&'a [u8]> {
    let args = crate::invocation_policy::options(argv);
    let mut reporter = None;
    for (index, argument) in args.iter().enumerate() {
        if *argument == b"--reporter" {
            let value = args.get(index + 1).copied()?;
            if reporter.replace(value).is_some() {
                return None;
            }
        }
        if let Some(value) = argument.strip_prefix(b"--reporter=")
            && reporter.replace(value).is_some()
        {
            return None;
        }
    }
    reporter
}

fn playwright_running_line(line: &[u8]) -> bool {
    let mut words = line
        .split(u8::is_ascii_whitespace)
        .filter(|word| !word.is_empty());
    words.next() == Some(b"Running".as_slice())
        && words
            .next()
            .is_some_and(|word| word.iter().all(u8::is_ascii_digit))
        && words
            .next()
            .is_some_and(|word| matches!(word, b"test" | b"tests"))
        && words.next() == Some(b"using".as_slice())
        && words
            .next()
            .is_some_and(|word| word.iter().all(u8::is_ascii_digit))
        && words
            .next()
            .is_some_and(|word| matches!(word, b"worker" | b"workers"))
        && words.next().is_none()
}

fn playwright_summary(line: &[u8]) -> bool {
    let mut words = line
        .split(u8::is_ascii_whitespace)
        .filter(|word| !word.is_empty());
    let count = words
        .next()
        .is_some_and(|word| word.iter().all(u8::is_ascii_digit));
    let status = words
        .next()
        .is_some_and(|word| matches!(word, b"passed" | b"failed" | b"skipped" | b"flaky"));
    let suffix = words.next();
    count
        && status
        && suffix.is_none_or(|word| word.starts_with(b"(") && word.ends_with(b")"))
        && words.next().is_none()
}
