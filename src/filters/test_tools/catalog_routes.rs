use super::append_line;
use crate::filters::contains_ignore_ascii_case;
use crate::filters::is_newline;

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

pub(super) fn compact_ctest(stdout: &[u8], stderr: &[u8]) -> Vec<u8> {
    let mut output = Vec::new();
    for input in [stdout, stderr] {
        for raw in input.split(is_newline) {
            let line = raw.trim_ascii_end().trim_ascii_start();
            if line.starts_with(b"100% tests passed")
                || line.starts_with(b"Total Test time")
                || contains_ignore_ascii_case(line, b"tests failed")
                || contains_ignore_ascii_case(line, b"error")
                || line.contains(&b'%')
                    && line.contains(&b'#')
                    && !line.windows(b"Passed".len()).any(|part| part == b"Passed")
            {
                append_line(&mut output, line);
            }
        }
    }
    output
}

pub(super) fn playwright_route(argv: &[&[u8]]) -> bool {
    argv.get(1) == Some(&b"test".as_slice())
        && reporter(argv).is_some_and(|reporter| matches!(reporter, b"list" | b"line" | b"dot"))
}

pub(super) fn matches_playwright(stdout: &[u8], stderr: &[u8]) -> bool {
    [stdout, stderr].into_iter().any(|input| {
        let mut lines = input.split(is_newline).map(|line| line.trim_ascii());
        let has_run = lines.clone().any(playwright_running_line);
        has_run && lines.any(playwright_summary)
    })
}

/// Drops passed tests, progress and the source around a failing line. What the
/// tests printed, failure blocks and the names in the summary stay.
pub(super) fn compact_playwright(stdout: &[u8], stderr: &[u8]) -> Vec<u8> {
    let mut output = Vec::new();
    for input in [stdout, stderr] {
        let mut in_failure = false;
        for raw in input.split(is_newline) {
            let line = raw.trim_ascii_end();
            let text = line.trim_ascii_start();
            let title = without_rule(text);
            if title.len() < text.len() {
                in_failure = true;
                let indent = line.len() - text.len();
                output.extend_from_slice(&line[..indent]);
                append_line(&mut output, title);
                continue;
            }
            in_failure &= !playwright_summary(text);
            if !is_dot_reporter_passes(text)
                && !text.starts_with("✓".as_bytes())
                && !is_line_reporter_progress(text)
                && !(in_failure && is_source_context(text))
            {
                append_line(&mut output, line);
            }
        }
    }
    output
}

/// `1) a.spec.js:3:1 › name ─────` without the rule at the end.
fn without_rule(line: &[u8]) -> &[u8] {
    let mut title = line;
    while let Some(rest) = title.strip_suffix("─".as_bytes()) {
        title = rest;
    }
    title.trim_ascii_end()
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

/// `2 | code` and `  |   ^` around the marked line `> 3 | code`.
fn is_source_context(line: &[u8]) -> bool {
    let digits = line.iter().take_while(|byte| byte.is_ascii_digit()).count();
    line[digits..].trim_ascii_start().starts_with(b"|")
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
