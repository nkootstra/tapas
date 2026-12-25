use std::collections::{HashMap, VecDeque};

use crate::filters::{is_newline, is_space, starts_with_any};

pub(super) fn matches_pytest(input: &[u8]) -> bool {
    if find_subslice(input, b"test session starts").is_some()
        || find_subslice(input, b"passed in ").is_some()
        || find_subslice(input, b"failed in ").is_some()
        || find_subslice(input, b"short test summary info").is_some()
        || has_failure_section(input)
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

/// Whether pytest's details start here. Options can hide its summary.
fn has_failure_section(input: &[u8]) -> bool {
    contains_any(input, &[b"== FAILURES ==", b"== ERRORS =="])
}

/// Shortens the report of a failed run and keeps what other tools printed.
pub(super) fn compact_failed(input: &[u8]) -> Option<Vec<u8>> {
    (matches_pytest(input) && has_failure(input) && !quiet_has_details(input))
        .then(|| compact_failures(input))
}

/// Shortens the runs that passed in the output of a script and keeps what other
/// tools printed around them.
pub(super) fn compact_passed(input: &[u8]) -> Option<Vec<u8>> {
    let mut output = Vec::with_capacity(input.len());
    let mut session = None;
    let mut kept = 0;
    let mut end = 0;
    for line in input.split_inclusive(is_newline) {
        let start = end;
        end += line.len();
        let text = strip_ansi(line);
        let Some(title) = framed_title(text.trim_ascii_end(), b"====") else {
            continue;
        };
        if title == b"test session starts" {
            session = Some(start);
        } else if find_subslice(title, b" passed").is_some()
            && find_subslice(title, b" in ").is_some()
            && let Some(start) = session.take()
            && let Some(report) = compact_session(&input[start..end], 0, true)
        {
            output.extend_from_slice(&input[kept..start]);
            output.extend(report);
            kept = end;
        }
    }
    output.extend_from_slice(&input[kept..]);
    (kept > 0).then_some(output)
}

pub(super) fn apply_pytest(stdout: &[u8], stderr: &[u8]) -> Option<Vec<u8>> {
    if quiet_has_details(stdout) || quiet_has_details(stderr) {
        return None;
    }
    let mut output = compact_failures(stdout);
    output.extend(compact_failures(stderr));
    if has_failure(&output) {
        Some(output)
    } else if has_pytest_success(stdout) || has_pytest_success(stderr) {
        Some(without_header(&output))
    } else {
        None
    }
}

/// `--tb=long` asks for the whole source of each function in a traceback.
pub(super) fn requests_sources(argv: &[&[u8]]) -> bool {
    argv.contains(&b"--tb=long".as_slice())
        || argv
            .windows(2)
            .any(|pair| pair == [b"--tb".as_slice(), b"long"])
}

/// Shortens only what is above the failures.
pub(super) fn compact_above_failures(stdout: &[u8]) -> Option<Vec<u8>> {
    let mut start = 0;
    for line in stdout.split_inclusive(is_newline) {
        let title = strip_ansi(line);
        if matches!(
            framed_title(title.trim_ascii_end(), b"===="),
            Some(b"FAILURES" | b"ERRORS")
        ) {
            let mut output = compact_failures(&stdout[..start]);
            output.extend_from_slice(&stdout[start..]);
            return Some(output);
        }
        start += line.len();
    }
    None
}

/// Drops what pytest tells about itself above the tests. A plugin can print
/// other lines there.
fn without_header(report: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(report.len());
    let mut in_header = true;
    for line in report.split_inclusive(is_newline) {
        let known = starts_with_any(
            line,
            &[
                b"platform ".as_slice(),
                b"rootdir: ",
                b"configfile: ",
                b"testpaths: ",
                b"plugins: ",
                b"asyncio: ",
            ],
        );
        let collected = collection_line(line.trim_ascii_end());
        if !(in_header && (known || collected)) {
            output.extend_from_slice(line);
        }
        in_header &= !collected;
    }
    output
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
    let finished = finished_in_workers(stdout);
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
                // The parts of a test that passed, and the line with which a
                // worker starts one.
                if matches!(test_row(line), Some((b"SUBPASSED", _)))
                    || finished.binary_search(&line.trim_ascii_end()).is_ok()
                {
                    continue;
                }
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
    let Some(tail) = line[digits..].strip_prefix(b" passed") else {
        return false;
    };
    let tail = match tail.strip_prefix(b", ") {
        Some(subtests) => {
            let digits = subtests.iter().take_while(|b| b.is_ascii_digit()).count();
            let name = &subtests[digits..];
            name.strip_prefix(b" subtests passed")
                .or_else(|| name.strip_prefix(b" subtest passed"))
                .unwrap_or_default()
        }
        None => tail,
    };
    let Some(duration) = tail.strip_prefix(b" in ") else {
        return false;
    };
    // `75.31s (0:01:15)`
    let duration = duration
        .strip_suffix(b")")
        .and_then(|long| Some(&long[..find_subslice(long, b" (")?]))
        .unwrap_or(duration);
    let Some(duration) = duration.strip_suffix(b"s") else {
        return false;
    };
    line[..digits].iter().any(|b| *b != b'0')
        && duration.first().is_some_and(u8::is_ascii_digit)
        && duration.iter().all(|b| b.is_ascii_digit() || *b == b'.')
}

fn collection_line(line: &[u8]) -> bool {
    line.starts_with(b"collecting ... collected ")
        || line.starts_with(b"collected ")
        // `8 workers [120 items]`
        || line.first().is_some_and(u8::is_ascii_digit)
            && contains_any(line, &[b" worker [", b" workers ["])
            && (line.ends_with(b" items]") || line.ends_with(b" item]"))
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
    let line = line.strip_suffix(b"]")?;
    let index = line.iter().rposition(|b| *b == b'[')?;
    let progress = line[index + 1..].trim_ascii_start();
    let is_number = |text: &[u8]| !text.is_empty() && text.iter().all(u8::is_ascii_digit);
    // `[ 65/12641]` with the count style.
    let valid = match progress.iter().position(|b| *b == b'/') {
        Some(slash) => is_number(&progress[..slash]) && is_number(&progress[slash + 1..]),
        None => matches!(
            progress,
            [b'0'..=b'9', b'%'] | [b'0'..=b'9', b'0'..=b'9', b'%'] | b"100%"
        ),
    };
    valid.then(|| line[..index].trim_ascii_end())
}

// Verbose progress rows can follow a failure without a separating blank
// line. Only discard a complete passing row within the test run.
fn passing_progress(line: &[u8]) -> bool {
    matches!(test_row(line), Some((b"PASSED" | b"SUBPASSED", _)))
}

/// The result and test of a verbose row: `a.py::test_one PASSED [ 50%]`, or
/// `[gw0] [ 50%] PASSED a.py::test_one` from a worker of pytest-xdist. The
/// classic progress style has no percentages.
fn test_row(line: &[u8]) -> Option<(&[u8], &[u8])> {
    const RESULTS: [&[u8]; 4] = [b"PASSED", b"SUBPASSED", b"FAILED", b"ERROR"];
    let is_test = |test: &[u8]| {
        find_subslice(test, b".py::")
            .is_some_and(|end| end > 0 && !test[..end].iter().any(u8::is_ascii_whitespace))
    };
    if let Some(worker) = line.strip_prefix(b"[gw") {
        let row = &worker[worker.iter().position(|b| *b == b']')? + 1..];
        let row = row.trim_ascii();
        let row = match row.iter().position(|b| *b == b']') {
            Some(end) if progress_body(&row[..=end]) == Some(b"") => row[end + 1..].trim_ascii(),
            _ => row,
        };
        let result = row.iter().position(|b| !b.is_ascii_uppercase())?;
        let (result, test) = (&row[..result], row[result..].trim_ascii());
        // What a part of a test is about stands before the test.
        let known = result == b"SUBPASSED" && find_subslice(test, b".py::").is_some()
            || RESULTS.contains(&result) && is_test(test);
        return known.then_some((result, test));
    }
    let body = progress_body(line).unwrap_or(line);
    if let Some(end) = find_subslice(body, b" SUBPASSED") {
        let about = &body[end + b" SUBPASSED".len()..];
        return (is_test(&body[..end]) && matches!(about, [] | [b'[' | b' ' | b'(', ..]))
            .then_some((b"SUBPASSED", &body[..end]));
    }
    let space = body.iter().rposition(|b| *b == b' ')?;
    let (test, result) = (&body[..space], &body[space + 1..]);
    (RESULTS.contains(&result) && is_test(test)).then_some((result, test))
}

/// The tests that a worker of pytest-xdist finished, sorted. It prints the name
/// of a test when it starts one, so a name without a result can be a hang.
fn finished_in_workers(input: &[u8]) -> Vec<&[u8]> {
    let mut finished: Vec<_> = input
        .split(is_newline)
        .filter(|line| line.starts_with(b"[gw"))
        .filter_map(|line| Some(test_row(line)?.1))
        .collect();
    finished.sort_unstable();
    finished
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

/// Shortens a report line by line. Dropped are blank lines, frames, progress
/// that the summary repeats, the source above a failing line, underlines of a
/// whole expression, the link to pytest's manual, reasons in the summary that
/// the details already show, and log records on stderr that the log repeats.
/// Everything else stays, including what the tests printed.
fn compact_failures(input: &[u8]) -> Vec<u8> {
    let text = strip_ansi(input);
    let mut reported = Vec::new();
    let mut reasons = Vec::new();
    for line in text.split(is_newline) {
        if let Some((test, _)) = summary_entry(line) {
            reported.push(test);
        } else if let Some(reason) = line.strip_prefix(b"E   ") {
            reasons.push(reason.trim_ascii());
        }
    }
    reported.sort_unstable();
    reasons.sort_unstable();
    let finished = finished_in_workers(&text);

    let mut output = Vec::with_capacity(text.len());
    let mut running = true;
    let mut captured = false;
    let mut summary = false;
    // The phase and start of the last captured stderr, and the start of its log.
    let mut stderr: Option<(&[u8], usize)> = None;
    let mut log = None;
    // Where the source above a possible failing line starts in the output.
    let mut source = None;
    let mut previous: &[u8] = b"";
    for line in text.split(is_newline) {
        let line = line.trim_ascii_end();
        if line.is_empty() || line.starts_with(b"_ _ _") && line.iter().all(|b| b"_ ".contains(b)) {
            continue;
        }
        if let Some(title) = wide_title(line, b"==").or_else(|| wide_title(line, b"__")) {
            drop_logged_records(&mut output, stderr.take(), log.take());
            running = title == b"test session starts";
            captured = false;
            summary = title == b"short test summary info";
            source = None;
            if !(running || summary || matches!(title, b"FAILURES" | b"ERRORS")) {
                append_line(&mut output, title);
            }
            continue;
        }
        if let Some(title) = framed_title(line, b"---") {
            if log.is_some() {
                drop_logged_records(&mut output, stderr.take(), log.take());
            }
            if let Some(phase) = title.strip_prefix(b"Captured stderr ") {
                stderr = Some((phase, output.len()));
            } else if let Some(phase) = title.strip_prefix(b"Captured log ")
                && stderr.is_some_and(|(shown, _)| shown == phase)
            {
                log = Some(output.len());
            }
            captured |= title.starts_with(b"Captured ");
            source = None;
            append_line(&mut output, title);
            continue;
        }
        if captured {
            append_line(&mut output, line);
            continue;
        }
        if running
            && (line.starts_with(b"cachedir: ")
                || is_repeated_progress(line, &reported)
                || finished.binary_search(&line).is_ok())
        {
            continue;
        }
        if line == b"E"
            || line.starts_with(b"-- Docs: https://docs.pytest.org/")
            || is_whole_underline(line, previous)
        {
            continue;
        }
        if line.starts_with(b">   ") {
            if let Some(start) = source.take() {
                output.truncate(start);
            }
        } else if line.starts_with(b"    ") {
            source.get_or_insert(output.len());
        } else {
            source = None;
        }
        previous = line;
        match summary_entry(line) {
            Some((_, reason)) if summary && is_shown(reason, &reasons) => {
                append_line(&mut output, &line[..line.len() - reason.len() - 3]);
            }
            _ => append_line(&mut output, line),
        }
    }
    drop_logged_records(&mut output, stderr, log);
    fold_log_runs(output)
}

/// Shortens a long run of log records from one source line. Warnings and
/// errors stay, and so does a run with other lines in it.
fn fold_log_runs(output: Vec<u8>) -> Vec<u8> {
    const SHOWN: usize = 3;
    const LONG: usize = 10;
    if [b"INFO ".as_slice(), b"DEBUG "]
        .iter()
        .all(|level| find_subslice(&output, level).is_none())
    {
        return output;
    }
    let lines: Vec<&[u8]> = output.split_inclusive(is_newline).collect();
    let mut folded = Vec::with_capacity(output.len());
    let mut start = 0;
    while start < lines.len() {
        let source = info_source(lines[start]);
        let mut end = start + 1;
        while source.is_some() && end < lines.len() && info_source(lines[end]) == source {
            end += 1;
        }
        let hidden = match source {
            Some((_, source)) if end - start >= LONG => Some((start + SHOWN..end - SHOWN, source)),
            _ => None,
        };
        for (index, line) in lines.iter().enumerate().take(end).skip(start) {
            match &hidden {
                Some((range, source)) if range.contains(&index) => {
                    if index == range.start {
                        let count = format!("[{} more from ", range.len());
                        folded.extend_from_slice(count.as_bytes());
                        folded.extend_from_slice(source);
                        folded.extend_from_slice(b"]\n");
                    }
                }
                _ => folded.extend_from_slice(line),
            }
        }
        start = end;
    }
    folded
}

/// The level and `logger:file.py:12` of a record below a warning.
fn info_source(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let line = line.trim_ascii_end();
    let (level, _, message) = logged_record(line)?;
    let before = &line[..line.len() - message.len() - 1];
    let start = before.iter().rposition(|b| *b == b' ')? + 1;
    matches!(level, b"DEBUG" | b"INFO").then_some((level, &before[start..]))
}

/// Drops the records of `Captured stderr` that the `Captured log` after it
/// repeats with their source line. Equal records are paired in order, so
/// their number stays visible.
fn drop_logged_records(output: &mut Vec<u8>, stderr: Option<(&[u8], usize)>, log: Option<usize>) {
    let (Some((_, start)), Some(log)) = (stderr, log) else {
        return;
    };
    let mut logged = HashMap::<_, VecDeque<_>>::new();
    let (_, records) = split_records(&output[log..], logged_record);
    for (record, rest) in records {
        logged.entry(record).or_default().push_back(rest);
    }
    let (title, records) = split_records(&output[start..log], stderr_record);
    let mut kept = title.to_vec();
    for (record, rest) in records {
        let repeated = logged.get_mut(&record).and_then(VecDeque::pop_front);
        if let Some(rest) = repeated.and_then(|repeated| rest.strip_prefix(repeated)) {
            kept.extend_from_slice(rest);
        } else {
            let (level, name, message) = record;
            append_line(&mut kept, &[level, name, message].join(&b':'));
            kept.extend_from_slice(rest);
        }
    }
    // Only the title is left.
    if kept.iter().filter(|b| **b == b'\n').count() == 1 {
        kept.clear();
    }
    output.splice(start..log, kept);
}

/// The level, logger and message of a log record.
type Record<'a> = (&'a [u8], &'a [u8], &'a [u8]);

/// Splits a section into the lines before its first record, and each record
/// with the lines up to the next one.
fn split_records(
    section: &[u8],
    parse: fn(&[u8]) -> Option<Record<'_>>,
) -> (&[u8], Vec<(Record<'_>, &[u8])>) {
    let mut records = Vec::<(Record<'_>, usize, usize)>::new();
    let mut end = 0;
    let mut first = section.len();
    for raw in section.split_inclusive(is_newline) {
        let start = end;
        end += raw.len();
        if let Some(record) = parse(raw.trim_ascii_end()) {
            match records.last_mut() {
                Some(last) => last.2 = start,
                None => first = start,
            }
            records.push((record, end, section.len()));
        }
    }
    let records = records
        .into_iter()
        .map(|(record, start, end)| (record, &section[start..end]))
        .collect();
    (&section[..first], records)
}

fn is_level(word: &[u8]) -> bool {
    matches!(
        word,
        b"DEBUG" | b"INFO" | b"WARNING" | b"ERROR" | b"CRITICAL"
    )
}

/// Parses `LEVEL:logger:message`, the default format of Python's logging.
fn stderr_record(line: &[u8]) -> Option<Record<'_>> {
    let mut parts = line.splitn(3, |b| *b == b':');
    let record = (parts.next()?, parts.next()?, parts.next()?);
    is_level(record.0).then_some(record)
}

/// Parses `LEVEL  logger:file.py:12 message`, the default format of pytest.
/// A project can add a time before the level and a thread after it.
fn logged_record(line: &[u8]) -> Option<Record<'_>> {
    let mut level = None;
    let mut rest = line;
    while let Some(end) = rest.iter().position(|b| *b == b' ') {
        let (word, after) = (&rest[..end], &rest[end + 1..]);
        rest = after;
        let Some(level) = level else {
            level = is_level(word).then_some(word);
            continue;
        };
        let mut parts = word.rsplitn(3, |b| *b == b':');
        if let (Some(number), Some(_), Some(name)) = (parts.next(), parts.next(), parts.next())
            && !number.is_empty()
            && number.iter().all(u8::is_ascii_digit)
        {
            return Some((level, name, after));
        }
    }
    None
}

/// The title of a frame. Pytest keeps one frame character on each side of a
/// title that fills the line.
fn wide_title<'a>(line: &'a [u8], frame: &[u8]) -> Option<&'a [u8]> {
    let frame = if line.len() < 76 { frame } else { &frame[..1] };
    framed_title(line, frame)
}

/// Splits `FAILED test.py::name - reason` into the test and the reason.
fn summary_entry(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let entry = line
        .strip_prefix(b"FAILED ")
        .or_else(|| line.strip_prefix(b"ERROR "))?;
    let end = find_subslice(entry, b" - ")?;
    Some((&entry[..end], &entry[end + 3..]))
}

fn is_shown(reason: &[u8], reasons: &[&[u8]]) -> bool {
    let start = reason.strip_suffix(b"...").unwrap_or(reason);
    let index = reasons.partition_point(|shown| *shown < start);
    !start.is_empty()
        && reasons
            .get(index)
            .is_some_and(|shown| *shown == reason || start != reason && shown.starts_with(start))
}

/// Progress of passing tests, and of failing tests that the summary lists.
fn is_repeated_progress(line: &[u8], reported: &[&[u8]]) -> bool {
    match test_row(line) {
        Some((b"FAILED" | b"ERROR", test)) => return reported.binary_search(&test).is_ok(),
        Some(_) => return true,
        None => {}
    }
    let body = progress_body(line).unwrap_or(line);
    // With `-s`, what the test printed stands between its name and result.
    if body == b"PASSED" {
        return true;
    }
    let marks = match body.iter().position(|b| b.is_ascii_whitespace()) {
        Some(space) if body[..space].ends_with(b".py") => &body[space + 1..],
        Some(_) => return false,
        None => body,
    };
    marks.iter().all(|b| b".FEsxX".contains(b))
}

/// Whether a `^^^^` line marks all of the code above it, or all of the value
/// it assigns, returns or raises.
fn is_whole_underline(line: &[u8], code: &[u8]) -> bool {
    let marks = line.trim_ascii_start();
    if !marks.iter().all(|b| *b == b'^') || line.len() != code.len() {
        return false;
    }
    let before = code[..line.len() - marks.len()].trim_ascii();
    matches!(before, b"" | b">" | b"E")
        || [b" =".as_slice(), b"return", b"raise", b"assert"]
            .iter()
            .any(|word| before.ends_with(word))
}

pub(super) fn has_failure(input: &[u8]) -> bool {
    has_failure_section(input)
        || find_subslice(input, b"FAILED").is_some()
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
use super::jest::nonzero_count_before;
use super::{append_line, contains_any, find_subslice, strip_ansi};
