use crate::filters::{fold_repeated_log_lines, is_newline, test_tools::compact_failed_output};

pub(super) fn compact_gh(argv: &[&[u8]], stdout: &[u8]) -> Option<Vec<u8>> {
    let arg1 = argv.get(1).copied().unwrap_or_default();
    let arg2 = argv.get(2).copied().unwrap_or_default();
    // Machine and caller-shaped output is an exact contract. In particular,
    // parsing and reserializing JSON can change bytes while preserving data.
    if has_json_selection(argv) || arg1 == b"api" {
        return None;
    }
    if arg1 == b"pr" && arg2 == b"view" {
        return compact_gh_detail_view(stdout);
    }
    if arg1 == b"issue" && arg2 == b"view" {
        return compact_gh_detail_view(stdout);
    }
    if arg1 == b"pr" && arg2 == b"checks" {
        return compact_gh_checks(stdout);
    }
    if arg1 == b"run" && arg2 == b"view" {
        let options = crate::invocation_policy::options(argv);
        let failed = options.contains(&&b"--log-failed"[..]);
        return if failed || options.contains(&&b"--log"[..]) {
            compact_gh_log(stdout, failed)
        } else {
            Some(compact_gh_run_view(stdout))
        };
    }
    // `gh` separates columns with tabs when it does not write to a terminal.
    // Those rows have no padding to remove.
    if stdout.contains(&b'\t') {
        return None;
    }
    if arg1 == b"pr" && arg2 == b"list" {
        let mut output = Vec::with_capacity(stdout.len());
        for line in stdout.split(is_newline) {
            if !line.trim_ascii().is_empty() && !line.starts_with(b"ID  ") {
                append_line(&mut output, line.trim_ascii_end());
            }
        }
        return (!output.is_empty()).then_some(output);
    }
    if arg1 == b"run" && arg2 == b"list" {
        return compact_gh_run_list(stdout);
    }
    // Tabular listings keep every row; only alignment padding is collapsed.
    if arg1 == b"search"
        || (arg1 == b"release" && arg2 == b"list")
        || (arg1 == b"issue" && arg2 == b"list")
    {
        return compact_gh_table(stdout);
    }
    None
}

fn has_json_selection(argv: &[&[u8]]) -> bool {
    crate::invocation_policy::options(argv)
        .iter()
        .any(|argument| *argument == b"--json" || argument.starts_with(b"--json="))
}

fn compact_gh_table(input: &[u8]) -> Option<Vec<u8>> {
    let mut lines = input
        .split(is_newline)
        .filter(|line| !line.trim_ascii().is_empty());
    let header = lines.next()?.trim_ascii_end();
    let starts = column_starts(header);
    if starts.len() < 2 {
        return None;
    }

    let mut output = Vec::with_capacity(input.len());
    push_table_row(&mut output, header, &starts);
    let mut fields = Vec::with_capacity(starts.len());
    let mut scratch = RowScratch::default();
    for raw in lines {
        let line = raw.trim_ascii_end();
        if line.starts_with(b"Showing ") || line.starts_with(b"No ") {
            output.extend_from_slice(&collapse_table(line));
            continue;
        }
        row_starts(line, &starts, &mut fields, &mut scratch);
        push_table_row(&mut output, line, &fields);
    }
    Some(output)
}

fn push_table_row(output: &mut Vec<u8>, line: &[u8], row_starts: &[usize]) {
    for (field_index, start) in row_starts.iter().enumerate() {
        if field_index > 0 {
            output.push(b'\t');
        }
        let end = row_starts
            .get(field_index + 1)
            .copied()
            .unwrap_or(line.len())
            .min(line.len());
        if *start < end {
            output.extend_from_slice(line[*start..end].trim_ascii());
        }
    }
    output.push(b'\n');
}

/// Buffers reused across table rows.
#[derive(Default)]
struct RowScratch {
    /// Each run of two or more whitespace bytes that ends before the line
    /// does, as `(start, end)`.
    runs: Vec<(usize, usize)>,
    overflow: Vec<usize>,
}

/// Fills `starts` with the field offsets of `line`.
fn row_starts(
    line: &[u8],
    header_starts: &[usize],
    starts: &mut Vec<usize>,
    scratch: &mut RowScratch,
) {
    scratch.runs.clear();
    let mut index = 0;
    while index < line.len() {
        if line[index].is_ascii_whitespace() {
            let start = index;
            while index < line.len() && line[index].is_ascii_whitespace() {
                index += 1;
            }
            if index - start >= 2 && index < line.len() {
                scratch.runs.push((start, index));
            }
        } else {
            index += 1;
        }
    }
    starts.clear();
    let mut cursor = header_starts.first().copied().unwrap_or(0);
    starts.push(cursor);
    for field_index in 1..header_starts.len() {
        let nominal = header_starts[field_index];
        let start = nearest_column_boundary(
            cursor,
            nominal,
            header_starts.get(field_index + 1).copied(),
            header_starts.len() - field_index,
            scratch,
        )
        .unwrap_or(nominal);
        starts.push(start);
        cursor = start;
    }
}

/// Scans the whitespace runs at or after `cursor`. A run that `cursor` cuts
/// counts from `cursor`, as if the line started there.
fn nearest_column_boundary(
    cursor: usize,
    nominal: usize,
    next_nominal: Option<usize>,
    boundaries_remaining: usize,
    scratch: &mut RowScratch,
) -> Option<usize> {
    let overflow = &mut scratch.overflow;
    let mut before = None;
    let mut aligned = None;
    let mut within = None;
    let mut within_count = 0;
    let mut crossing = None;
    overflow.clear();
    let mut after = None;
    for &(run_start, index) in &scratch.runs {
        if index <= cursor {
            continue;
        }
        let start = run_start.max(cursor);
        if index - start < 2 {
            continue;
        }
        if next_nominal.is_some_and(|next| start <= nominal && index >= next) {
            return Some(nominal.max(cursor));
        }
        if start < nominal && index >= nominal {
            aligned.get_or_insert(index);
        } else if index <= nominal {
            before = Some(index);
        } else if let Some(next) = next_nominal {
            if index <= next {
                within = Some(index);
                within_count += 1;
            } else if start >= next {
                overflow.push(index);
            } else {
                crossing.get_or_insert(index);
            }
        } else {
            after.get_or_insert(index);
        }
    }
    if aligned.is_some() {
        return aligned;
    }
    if next_nominal.is_some() {
        if crossing.is_some() {
            return before.or(crossing);
        }
        let candidate_count = within_count + overflow.len();
        if candidate_count > boundaries_remaining {
            let skipped = candidate_count - boundaries_remaining;
            if skipped >= within_count {
                return overflow
                    .get(skipped - within_count)
                    .copied()
                    .or_else(|| overflow.last().copied());
            }
        }
        return within.or_else(|| overflow.first().copied()).or(before);
    }
    after.or(before)
}

fn column_starts(header: &[u8]) -> Vec<usize> {
    let first = header
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
        .unwrap_or(header.len());
    if first == header.len() {
        return Vec::new();
    }
    let mut starts = vec![first];
    let mut index = first;
    while index + 1 < header.len() {
        if header[index].is_ascii_whitespace() && header[index + 1].is_ascii_whitespace() {
            let mut next = index + 2;
            while next < header.len() && header[next].is_ascii_whitespace() {
                next += 1;
            }
            if next < header.len() {
                starts.push(next);
                index = next;
                continue;
            }
        }
        index += 1;
    }
    starts
}

fn compact_gh_detail_view(stdout: &[u8]) -> Option<Vec<u8>> {
    let lines = stdout.split(is_newline).collect::<Vec<_>>();
    if !lines
        .first()
        .is_some_and(|line| metadata_key(line).is_some())
    {
        return None;
    }
    let separator = lines.iter().position(|line| *line == b"--")?;
    if separator == 0
        || lines[..separator]
            .iter()
            .any(|line| metadata_key(line).is_none())
    {
        return None;
    }
    let value = |wanted: &[u8]| {
        let mut matches = lines[..separator].iter().filter_map(|line| {
            let key = metadata_key(line)?;
            (key == wanted).then_some(&line[key.len() + 2..])
        });
        let value = matches.next()?;
        matches.next().is_none().then_some(value)
    };
    let (Some(number), Some(state), Some(title)) =
        (value(b"number"), value(b"state"), value(b"title"))
    else {
        return None;
    };
    if number.is_empty()
        || !number.iter().all(u8::is_ascii_digit)
        || state.is_empty()
        || title.is_empty()
    {
        return None;
    }
    let mut output = Vec::with_capacity(stdout.len());
    output.push(b'#');
    output.extend_from_slice(number);
    output.push(b' ');
    output.extend_from_slice(state);
    output.push(b' ');
    output.extend_from_slice(title);
    output.push(b'\n');
    for line in &lines[..separator] {
        if let Some(key) = metadata_key(line) {
            let value = &line[key.len() + 2..];
            if !matches!(key, b"number" | b"state" | b"title") && !value.trim_ascii().is_empty() {
                append_line(&mut output, line);
            }
        }
    }
    for (index, line) in lines[separator + 1..].iter().enumerate() {
        output.extend_from_slice(line);
        if index + separator + 2 < lines.len() {
            output.push(b'\n');
        }
    }
    Some(output)
}

fn metadata_key(line: &[u8]) -> Option<&[u8]> {
    let colon = line.iter().position(|byte| *byte == b':')?;
    if colon == 0 || line.get(colon + 1) != Some(&b'\t') {
        return None;
    }
    let key = &line[..colon];
    key.iter()
        .all(|byte| byte.is_ascii_lowercase() || *byte == b'-')
        .then_some(key)
}

fn compact_gh_checks(stdout: &[u8]) -> Option<Vec<u8>> {
    let mut states = Vec::<(Vec<u8>, usize)>::new();
    let mut details = Vec::new();
    let mut total = 0usize;
    for line in stdout.split(is_newline).filter(|line| !line.is_empty()) {
        let fields = line.split(|byte| *byte == b'\t').collect::<Vec<_>>();
        if !matches!(fields.as_slice(), [name, state, duration, url] | [name, state, duration, url, b""]
            if !name.is_empty()
                && matches!(*state, b"pass" | b"fail" | b"pending" | b"skipping" | b"cancel")
                && !duration.is_empty()
                && (url.is_empty() || url.starts_with(b"http://") || url.starts_with(b"https://")))
        {
            return None;
        }
        total += 1;
        if let Some((_, count)) = states.iter_mut().find(|(state, _)| state == fields[1]) {
            *count += 1;
        } else {
            states.push((fields[1].to_vec(), 1));
        }
        if fields[1] != b"pass" {
            append_line(&mut details, line);
        }
    }
    if total == 0 {
        return None;
    }
    let mut output = total.to_string().into_bytes();
    output.extend_from_slice(b" checks:");
    for (index, (state, count)) in states.iter().enumerate() {
        output.extend_from_slice(if index == 0 { b" " } else { b", " });
        output.extend_from_slice(count.to_string().as_bytes());
        output.push(b' ');
        output.extend_from_slice(state);
    }
    output.push(b'\n');
    output.extend_from_slice(&details);
    Some(output)
}

fn compact_gh_run_list(stdout: &[u8]) -> Option<Vec<u8>> {
    const HEADER: &[u8] = b"STATUS TITLE WORKFLOW BRANCH EVENT ID ELAPSED AGE";
    let table = compact_gh_table(stdout)?;
    let mut lines = table.split(is_newline).filter(|line| !line.is_empty());
    let header = lines.next()?;
    let header = collapse_table(header);
    if header.strip_suffix(b"\n") != Some(HEADER) {
        return None;
    }
    let mut rows = 0usize;
    for line in lines {
        if !is_run_list_row(line) {
            return None;
        }
        rows += 1;
    }
    (rows > 0).then(|| collapse_table(&table))
}

/// A run row has exactly eight non-empty tab-separated fields, a known status
/// first and a numeric run id sixth.
fn is_run_list_row(line: &[u8]) -> bool {
    let mut count = 0;
    for field in line.split(|byte| *byte == b'\t') {
        let valid = !field.is_empty()
            && match count {
                0 => matches!(
                    field,
                    b"completed" | b"in_progress" | b"queued" | b"failure" | b"cancelled"
                ),
                5 => field.iter().all(u8::is_ascii_digit),
                _ => true,
            };
        if !valid {
            return false;
        }
        count += 1;
    }
    count == 8
}

/// Every line of a run's log repeats its job, its step and a long time:
/// `test\tRun tests\t2026-12-24T23:14:15.6829295Z text`. Prints the job, the step
/// and the start time once, above the lines of that step.
fn compact_gh_log(stdout: &[u8], failed_only: bool) -> Option<Vec<u8>> {
    let lines = stdout
        .strip_suffix(b"\n")?
        .split(is_newline)
        .map(LogLine::parse)
        .collect::<Option<Vec<_>>>()?;
    let mut output = Vec::with_capacity(stdout.len() / 2);
    for lines in lines.chunk_by(|a, b| a.job == b.job && a.step == b.step) {
        let LogLine {
            job, step, time, ..
        } = lines[0];
        output.extend_from_slice(b"== ");
        output.extend_from_slice(job);
        output.extend_from_slice(b" / ");
        output.extend_from_slice(step);
        if !time.is_empty() {
            output.push(b' ');
            output.extend_from_slice(time);
            output.push(b'Z');
        }
        output.push(b'\n');
        let shown = if failed_only && step == b"UNKNOWN STEP" {
            failed_steps(lines)
        } else {
            vec![lines]
        };
        let omitted = lines.len() - shown.iter().map(|step| step.len()).sum::<usize>();
        if omitted > 0 {
            output.extend_from_slice(
                format!("(tapas: omitted {omitted} lines of steps without an error)\n").as_bytes(),
            );
        }
        let mut body = Vec::new();
        let mut title = Vec::new();
        for line in shown.into_iter().flatten() {
            let text = strip_visible_codes(&strip_ansi(line.text));
            let text = text.trim_ascii_end();
            // The title of a step repeats the first line of its command.
            let repeated = std::mem::take(&mut title) == text;
            if !text.is_empty() && text != b"##[endgroup]" && !repeated {
                append_line(&mut body, text.strip_prefix(b"##[group]").unwrap_or(text));
            }
            if let Some(command) = text.strip_prefix(b"##[group]Run ") {
                title = command.to_vec();
            }
        }
        if failed_only {
            body = compact_failed_output(&body);
        }
        let body = fold_repeated_log_lines(&body);
        output.extend_from_slice(&relative_to_checkout(&body));
    }
    Some(super::repeats::fold_repeated_runs(&output))
}

/// Writes `/home/runner/work/tapas/tapas/src/main.rs`, a file in the checkout of a
/// GitHub runner, as `./src/main.rs`. A line that already has such a short path
/// can compare the two, so it stays.
fn relative_to_checkout(text: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(text.len());
    for line in text.split_inclusive(is_newline) {
        let compares = [b" ./".as_slice(), b"\"./", b"'./", b"`./"]
            .iter()
            .any(|path| find_subslice(line, path).is_some());
        if compares {
            output.extend_from_slice(line);
        } else {
            append_relative(&mut output, line);
        }
    }
    output
}

fn append_relative(output: &mut Vec<u8>, mut text: &[u8]) {
    while let Some(start) = find_subslice(text, b"/runner/work/") {
        let path = start + b"/runner/work/".len();
        let root = [b"/home".as_slice(), b"/Users"]
            .iter()
            .find_map(|root| text[..start].strip_suffix(*root))
            .map(|before| before.strip_suffix(b"file://").unwrap_or(before))
            .filter(|before| {
                !before.last().is_some_and(u8::is_ascii_alphanumeric) && !before.ends_with(b"://")
            });
        if let (Some(before), Some(file)) = (root, checkout_file(&text[path..])) {
            output.extend_from_slice(before);
            output.extend_from_slice(b"./");
            text = file;
        } else {
            output.extend_from_slice(&text[..path]);
            text = &text[path..];
        }
    }
    output.extend_from_slice(text);
}

/// The text after `tapas/tapas/`. The runner names both folders after the repository.
fn checkout_file(path: &[u8]) -> Option<&[u8]> {
    let (name, rest) = path.split_at(memchr(b'/', path)?);
    let file = rest[1..].strip_prefix(name)?.strip_prefix(b"/")?;
    file.first()
        .is_some_and(|byte| !byte.is_ascii_whitespace())
        .then_some(file)
}

#[derive(Clone, Copy)]
struct LogLine<'a> {
    job: &'a [u8],
    step: &'a [u8],
    /// `2026-12-24T10:00:01`, empty for a line without a time.
    time: &'a [u8],
    text: &'a [u8],
}

impl<'a> LogLine<'a> {
    fn parse(line: &'a [u8]) -> Option<Self> {
        let (job, line) = line.split_at(memchr(b'\t', line)?);
        let (step, text) = line[1..].split_at(memchr(b'\t', &line[1..])?);
        let text = &text[1..];
        let text = text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(text);
        let (time, text) = match text.iter().position(|byte| *byte == b' ') {
            Some(end) if is_log_time(&text[..end]) => (&text[..19], &text[end + 1..]),
            _ if is_log_time(text) => (&text[..19], &b""[..]),
            _ => (&b""[..], text),
        };
        Some(Self {
            job,
            step,
            time,
            text,
        })
    }
}

/// `gh` cannot always tell the steps of a job apart. It then calls all of them
/// `UNKNOWN STEP` and `--log-failed` prints the whole job. The runner still marks
/// where a step starts, and ends one that failed with an error. Gives all lines
/// when no step has an error.
fn failed_steps<'a, 'b>(lines: &'b [LogLine<'a>]) -> Vec<&'b [LogLine<'a>]> {
    let mut steps = Vec::new();
    let mut start = 0;
    let mut failed = false;
    for (index, line) in lines.iter().enumerate() {
        // Cleanup has no other mark. Before an error, the text can come from a step.
        let cleanup = failed && line.text == b"Post job cleanup.";
        if cleanup || starts_step(&lines[index..]) {
            steps.push((&lines[start..index], failed));
            (start, failed) = (index, false);
        }
        failed |= line.text.starts_with(b"##[error]");
    }
    steps.push((&lines[start..], failed));
    let Some(first) = steps.iter().position(|(_, failed)| *failed) else {
        return vec![lines];
    };
    // `exit 1` after a check that kept its result for later. The reason is in what
    // an earlier command printed.
    let silent = |lines| step_output(lines).all(|text| text.starts_with(b"##[error]Process"));
    if steps.iter().all(|(lines, failed)| !failed || silent(lines))
        && let Some(reason) = steps[..first].iter_mut().rev().find(|(lines, _)| {
            step_header(lines).any(|text| text.starts_with(b"shell: "))
                && step_output(lines).next().is_some()
        })
    {
        reason.1 = true;
    }
    let failed = steps.into_iter().filter(|(_, failed)| *failed);
    failed.map(|(lines, _)| lines).collect()
}

/// Whether the runner starts a step here. A step can print `##[group]Run` too, but
/// the runner's group names an action or has the shell or the inputs.
fn starts_step(lines: &[LogLine]) -> bool {
    let Some(title) = lines[0].text.strip_prefix(b"##[group]Run ") else {
        return false;
    };
    let is_action = title.contains(&b'@') && !title.contains(&b' ');
    is_action
        || step_header(lines)
            .any(|text| text.starts_with(b"shell: ") || text == b"with:" || text == b"env:")
}

/// The command, shell and inputs of a step, which the runner prints in a group.
fn step_header<'a>(lines: &[LogLine<'a>]) -> impl Iterator<Item = &'a [u8]> {
    let texts = lines.iter().skip(1).map(|line| line.text);
    texts.take_while(|text| *text != b"##[endgroup]" && !text.starts_with(b"##[group]"))
}

/// What the step itself printed, without empty lines.
fn step_output<'a>(lines: &[LogLine<'a>]) -> impl Iterator<Item = &'a [u8]> {
    let texts = lines.iter().map(|line| line.text);
    texts
        .skip_while(|text| *text != b"##[endgroup]")
        .skip(1)
        .filter(|text| !text.trim_ascii().is_empty())
}

/// `gh` prints the escape byte as `^[`, so the color `^[[36;1m` and `^[[2K`, which
/// clears a line of progress, show as text.
fn strip_visible_codes(mut text: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(text.len());
    while let Some(start) = find_subslice(text, b"^[[") {
        let code = &text[start + 3..];
        let digits = code
            .iter()
            .take_while(|byte| byte.is_ascii_digit() || **byte == b';')
            .count();
        let known = matches!(code.get(digits), Some(b'm' | b'K'));
        output.extend_from_slice(&text[..if known { start } else { start + 3 }]);
        text = if known { &code[digits + 1..] } else { code };
    }
    output.extend_from_slice(text);
    output
}

fn is_log_time(text: &[u8]) -> bool {
    text.len() > 20 && text.ends_with(b"Z") && text[10] == b'T' && text[19] == b'.'
}

fn compact_gh_run_view(stdout: &[u8]) -> Vec<u8> {
    let lines = stdout.split(is_newline).collect::<Vec<_>>();
    let Some(mut cursor) = lines.iter().position(|line| *line == b"JOBS") else {
        return stdout.to_vec();
    };
    let mut output = Vec::with_capacity(stdout.len());
    for line in &lines[..cursor] {
        if !line.is_empty() {
            append_line(&mut output, line);
        }
    }
    output.extend_from_slice(b"JOBS\n");
    cursor += 1;
    emit_gh_jobs(&lines, &mut cursor, &mut output);

    while cursor < lines.len() {
        if lines[cursor] == b"ANNOTATIONS" {
            output.extend_from_slice(b"ANNOTATIONS\n");
            cursor += 1;
            emit_gh_annotations(&lines, &mut cursor, &mut output);
        } else if lines[cursor] == b"ARTIFACTS" {
            output.extend_from_slice(b"ARTIFACTS\n");
            cursor += 1;
            while cursor < lines.len() && !gh_section(lines[cursor]) && !gh_footer(lines[cursor]) {
                if !lines[cursor].is_empty() {
                    append_line(&mut output, lines[cursor]);
                }
                cursor += 1;
            }
        } else {
            let line = lines[cursor];
            if !line.is_empty() && gh_footer(line) && !line.starts_with(b"For more information") {
                append_line(&mut output, line);
            }
            cursor += 1;
        }
    }
    output
}

/// Cuts `build in 2s (ID 123)` to `build`.
fn gh_job_name(line: &[u8]) -> &[u8] {
    let line = rfind_subslice(line, b" (ID ").map_or(line, |at| &line[..at]);
    rfind_subslice(line, b" in ").map_or(line, |at| &line[..at])
}

fn emit_gh_jobs(lines: &[&[u8]], cursor: &mut usize, output: &mut Vec<u8>) {
    let mut passed = Vec::new();
    let mut details = Vec::new();
    while *cursor < lines.len() && !gh_section(lines[*cursor]) && !gh_footer(lines[*cursor]) {
        let line = lines[*cursor];
        if line.is_empty() {
            *cursor += 1;
            continue;
        }
        if line.starts_with(b"  ") {
            append_line(&mut details, line);
            *cursor += 1;
            continue;
        }
        // With `--verbose`, the steps of a job that passed follow it.
        let has_steps = lines
            .get(*cursor + 1)
            .is_some_and(|next| next.starts_with(b"  "));
        if line.starts_with("✓ ".as_bytes()) && !has_steps {
            passed.push(gh_job_name(&line["✓ ".len()..]));
            *cursor += 1;
            continue;
        }
        append_line(&mut details, line);
        *cursor += 1;
        let mut passed_steps = 0usize;
        let mut kept_steps = Vec::new();
        while *cursor < lines.len() && lines[*cursor].starts_with(b"  ") {
            let step = lines[*cursor].trim_ascii_start();
            if step.starts_with("✓ ".as_bytes()) {
                passed_steps += 1;
            } else {
                kept_steps.push(lines[*cursor]);
            }
            *cursor += 1;
        }
        if passed_steps > 0 {
            details.extend_from_slice("  ✓ ".as_bytes());
            details.extend_from_slice(passed_steps.to_string().as_bytes());
            details.extend_from_slice(b" steps passed\n");
        }
        for step in kept_steps {
            append_line(&mut details, step);
        }
    }
    if !passed.is_empty() {
        output.extend_from_slice(format!("✓ {} passed: ", passed.len()).as_bytes());
        output.extend_from_slice(&passed.join(b", ".as_slice()));
        output.push(b'\n');
    }
    output.extend_from_slice(&details);
}

#[derive(Debug)]
struct GhAnnotation {
    message: Vec<u8>,
    locations: Vec<Vec<u8>>,
}

fn emit_gh_annotations(lines: &[&[u8]], cursor: &mut usize, output: &mut Vec<u8>) {
    let mut groups = Vec::<GhAnnotation>::new();
    while *cursor < lines.len() && !gh_section(lines[*cursor]) && !gh_footer(lines[*cursor]) {
        let line = lines[*cursor];
        if line.is_empty() {
            *cursor += 1;
            continue;
        }
        if !is_annotation(line) {
            append_line(output, line);
            *cursor += 1;
            continue;
        }
        *cursor += 1;
        // A message can have several lines. The place comes last.
        let rest = &lines[*cursor..];
        let end = rest
            .iter()
            .position(|line| gh_section(line) || gh_footer(line))
            .unwrap_or(rest.len());
        let place = rest[..end].iter().position(|line| is_annotated_place(line));
        let mut message = line.to_vec();
        let mut location = None;
        if let Some(place) = place {
            for line in rest[..place].iter().filter(|line| !line.is_empty()) {
                message.push(b'\n');
                message.extend_from_slice(line);
            }
            location = Some(rest[place].to_vec());
            *cursor += place + 1;
        }
        if let Some(group) = groups.iter_mut().find(|group| group.message == message) {
            if let Some(location) = location {
                group.locations.push(location);
            }
        } else {
            groups.push(GhAnnotation {
                message,
                locations: location.into_iter().collect(),
            });
        }
    }
    for group in groups {
        output.extend_from_slice(&group.message);
        match group.locations.as_slice() {
            [] => {}
            [location] => {
                output.extend_from_slice(b"  [");
                output.extend_from_slice(location);
                output.push(b']');
            }
            locations => {
                output.extend_from_slice("  [×".as_bytes());
                output.extend_from_slice(locations.len().to_string().as_bytes());
                output.extend_from_slice(b": ");
                for (index, location) in locations.iter().enumerate() {
                    if index > 0 {
                        output.extend_from_slice(b", ");
                    }
                    output.extend_from_slice(location);
                }
                output.push(b']');
            }
        }
        output.push(b'\n');
    }
}

/// `build (macos-latest): src/main.c#14`
fn is_annotated_place(line: &[u8]) -> bool {
    let digits = line.iter().rev().take_while(|byte| byte.is_ascii_digit());
    let digits = digits.count();
    digits > 0
        && line[..line.len() - digits].ends_with(b"#")
        && find_subslice(line, b": ").is_some()
}

fn is_annotation(line: &[u8]) -> bool {
    [&b"! "[..], b"X ", b"- "]
        .iter()
        .any(|mark| line.starts_with(mark))
}

fn gh_section(line: &[u8]) -> bool {
    matches!(line, b"JOBS" | b"ANNOTATIONS" | b"ARTIFACTS")
}

fn gh_footer(line: &[u8]) -> bool {
    line.starts_with(b"For more information")
        || line.starts_with(b"To see what failed")
        || line.starts_with(b"View this run on GitHub")
}
use super::table::collapse_table;
use super::{append_line, strip_ansi};
use crate::filters::{find_subslice, memchr, rfind_subslice};

#[cfg(test)]
mod tests {
    use super::*;

    /// The per-field rescan that the precomputed whitespace runs replace.
    fn nearest_column_boundary_per_byte(
        line: &[u8],
        cursor: usize,
        nominal: usize,
        next_nominal: Option<usize>,
        boundaries_remaining: usize,
    ) -> Option<usize> {
        let mut index = cursor.min(line.len());
        let mut before = None;
        let mut aligned = None;
        let mut within = None;
        let mut within_count = 0;
        let mut crossing = None;
        let mut overflow = Vec::new();
        let mut after = None;
        while index < line.len() {
            if line[index].is_ascii_whitespace() {
                let start = index;
                while index < line.len() && line[index].is_ascii_whitespace() {
                    index += 1;
                }
                if index - start >= 2 && index < line.len() {
                    if next_nominal.is_some_and(|next| start <= nominal && index >= next) {
                        return Some(nominal.max(cursor));
                    }
                    if start < nominal && index >= nominal {
                        aligned.get_or_insert(index);
                    } else if index <= nominal {
                        before = Some(index);
                    } else if let Some(next) = next_nominal {
                        if index <= next {
                            within = Some(index);
                            within_count += 1;
                        } else if start >= next {
                            overflow.push(index);
                        } else {
                            crossing.get_or_insert(index);
                        }
                    } else {
                        after.get_or_insert(index);
                    }
                }
            } else {
                index += 1;
            }
        }
        if aligned.is_some() {
            return aligned;
        }
        if next_nominal.is_some() {
            if crossing.is_some() {
                return before.or(crossing);
            }
            let candidate_count = within_count + overflow.len();
            if candidate_count > boundaries_remaining {
                let skipped = candidate_count - boundaries_remaining;
                if skipped >= within_count {
                    return overflow
                        .get(skipped - within_count)
                        .copied()
                        .or_else(|| overflow.last().copied());
                }
            }
            return within.or_else(|| overflow.first().copied()).or(before);
        }
        after.or(before)
    }

    #[test]
    fn row_starts_match_per_field_rescan() {
        let mut state = 0x853c_49e6_748f_ea9b_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let mut starts = Vec::new();
        let mut scratch = RowScratch::default();
        for _ in 0..20_000 {
            let header: Vec<u8> = (0..2 + next() % 6)
                .flat_map(|_| {
                    let mut field = vec![b'H'; 1 + (next() % 6) as usize];
                    field.resize(field.len() + 2 + (next() % 4) as usize, b' ');
                    field
                })
                .collect();
            let header_starts = column_starts(header.trim_ascii_end());
            let line: Vec<u8> = (0..next() % 48)
                .map(|_| b"  	ab"[(next() % 5) as usize])
                .collect();
            row_starts(&line, &header_starts, &mut starts, &mut scratch);
            let mut expected = vec![header_starts[0]];
            for field_index in 1..header_starts.len() {
                let cursor = *expected.last().unwrap();
                let nominal = header_starts[field_index];
                expected.push(
                    nearest_column_boundary_per_byte(
                        &line,
                        cursor,
                        nominal,
                        header_starts.get(field_index + 1).copied(),
                        header_starts.len() - field_index,
                    )
                    .unwrap_or(nominal),
                );
            }
            assert_eq!(starts, expected, "{header:?} {line:?}");
        }
    }
}
