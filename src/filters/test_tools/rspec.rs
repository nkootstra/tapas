use super::{find_subslice, strip_ansi};
use crate::filters::{append_line, is_newline};

pub(super) fn human_route(argv: &[&[u8]]) -> bool {
    let mut format = None;
    let mut index = 1;
    while index < argv.len() {
        let argument = argv[index];
        if argument == b"--" {
            break;
        }
        if matches!(argument, b"--format" | b"-f") {
            let Some(value) = argv.get(index + 1).copied() else {
                return false;
            };
            if format.replace(value).is_some() {
                return false;
            }
            index += 2;
            continue;
        }
        if matches!(argument, b"--out" | b"-o")
            || argument.starts_with(b"--out=")
            || argument.starts_with(b"-o") && argument.len() > 2
        {
            return false;
        }
        if let Some(value) = argument.strip_prefix(b"--format=") {
            if format.replace(value).is_some() {
                return false;
            }
        } else if argument.starts_with(b"-f")
            && argument.len() > 2
            && format.replace(&argument[2..]).is_some()
        {
            return false;
        }
        index += 1;
    }
    format.is_none_or(crate::invocation_policy::is_rspec_text)
}

/// Drops progress dots, passing examples and what the report says twice. Errors
/// outside examples, pending examples and failures stay.
pub(super) fn compact(input: &[u8]) -> Option<Vec<u8>> {
    let mut output = drop_passed(&strip_ansi(input))?;
    if let Some(start) = report_start(&output) {
        let report = shorten_report(&output[start..]);
        output.truncate(start);
        output.extend_from_slice(&report);
    }
    Some(output)
}

fn report_start(input: &[u8]) -> Option<usize> {
    [&b"An error occurred "[..], b"Pending:", b"Failures:"]
        .iter()
        .filter_map(|heading| line_start(input, heading))
        .min()
}

/// Drops the fixed text of a report and joins the commands that rerun failed
/// examples of one file: `rspec ./spec/a_spec.rb:6:11`. Blank lines inside a
/// message are part of a value and stay.
fn shorten_report(report: &[u8]) -> Vec<u8> {
    let text = report.strip_suffix(b"\n").unwrap_or(report);
    let lines: Vec<&[u8]> = text.split(is_newline).collect();
    let mut output = Vec::with_capacity(report.len());
    let mut rerun: &[u8] = b"";
    let mut above: &[u8] = b"";
    for (index, line) in lines.iter().copied().enumerate() {
        let text = line.trim_ascii();
        let next = lines.get(index + 1).map_or(&b""[..], |next| *next);
        if text.is_empty() && (is_heading(above) || is_heading(next) || is_result(next))
            || text == EQUALITY
            || FIXED_TEXT.contains(&text)
        {
            continue;
        }
        above = line;
        if let Some((file, number)) = repeated_rerun(line, &lines) {
            if file == rerun {
                output.pop();
                output.extend_from_slice(number);
                output.push(b'\n');
            } else {
                append_line(&mut output, &[file, number].concat());
            }
            rerun = file;
            continue;
        }
        rerun = b"";
        if line.starts_with(b"Pending: (Failures listed here are expected") {
            append_line(&mut output, b"Pending: (expected)");
        } else {
            append_line(&mut output, without_block(line));
        }
    }
    output
}

/// How `eq` compares. Other matchers name another operator.
const EQUALITY: &[u8] = b"(compared using ==)";

const FIXED_TEXT: [&[u8]; 7] = [
    b"If you need more of the backtrace for any of these deprecations to",
    b"identify where to make the necessary changes, you can configure",
    b"`config.raise_errors_for_deprecations!`, and it will turn the",
    b"deprecation warnings into errors, giving you the full backtrace.",
    b"# Showing full backtrace because every line was filtered out.",
    b"# See docs for RSpec::Configuration#backtrace_exclusion_patterns and",
    b"# RSpec::Configuration#backtrace_inclusion_patterns for more information.",
];

/// `Failures:`, `  2) Cart totals` and the other lines that start a part.
fn is_heading(line: &[u8]) -> bool {
    line == b"Failures:"
        || line == b"Failed examples:"
        || line == b"Deprecation Warnings:"
        || line.starts_with(b"Pending:")
        || line.starts_with(b"Finished in ")
        || line.starts_with(b"  ") && numbered(line).is_some()
}

/// The lines that RSpec puts below an empty one in the message of a matcher.
fn is_result(line: &[u8]) -> bool {
    let line = line.trim_ascii();
    line.starts_with(b"expected: ") || line == EQUALITY
}

/// The description in `  2) Cart totals`.
fn numbered(line: &[u8]) -> Option<&[u8]> {
    let line = line.trim_ascii_start();
    let digits = line.iter().take_while(|byte| byte.is_ascii_digit()).count();
    (digits > 0).then(|| line[digits..].strip_prefix(b") "))?
}

/// Splits `rspec ./spec/a_spec.rb:6 # Cart totals` before `:6` when a failure
/// above has that description.
fn repeated_rerun<'a>(line: &'a [u8], lines: &[&[u8]]) -> Option<(&'a [u8], &'a [u8])> {
    let end = find_subslice(line, b" # ").filter(|_| line.starts_with(b"rspec "))?;
    let (command, description) = (&line[..end], &line[end + 3..]);
    let colon = command.iter().rposition(|byte| *byte == b':')?;
    let (file, number) = command.split_at(colon);
    let is_line = number.len() > 1 && number[1..].iter().all(u8::is_ascii_digit);
    let is_named = |line: &&[u8]| {
        numbered(line)
            .is_some_and(|name| name.strip_suffix(b" FIXED").unwrap_or(name) == description)
    };
    (is_line && lines.iter().any(is_named)).then_some((file, number))
}

/// Every location inside an example ends with this.
fn without_block(line: &[u8]) -> &[u8] {
    let is_block =
        line.trim_ascii_start().starts_with(b"# ") && line.ends_with(b" in <top (required)>'");
    [&b":in `block "[..], b":in 'block "]
        .iter()
        .filter(|_| is_block)
        .find_map(|block| find_subslice(line, block))
        .map_or(line, |end| &line[..end])
}

fn drop_passed(input: &[u8]) -> Option<Vec<u8>> {
    let finished = line_start(input, b"Finished in ")?;
    let summary = input[finished..]
        .split(is_newline)
        .find(|line| rspec_summary(line))?;
    let report = report_start(&input[..finished]);
    if report.is_none() && !summary_reports_success(summary) {
        return None;
    }
    let mut output = Vec::new();
    // The documentation format has no line of only dots, F and stars.
    let preamble = &input[..report.unwrap_or(finished)];
    let progress = |byte: &u8| matches!(byte, b'.' | b'F' | b'*');
    let is_progress = |line: &[u8]| !line.is_empty() && line.iter().all(progress);
    if preamble.first().is_some_and(progress) || preamble.split(is_newline).any(is_progress) {
        for line in preamble.split_inclusive(is_newline) {
            let text = line.trim_ascii();
            // The seed is printed again at the end.
            if !text.iter().all(progress) && !text.starts_with(b"Randomized with seed ") {
                output.extend_from_slice(line);
            }
        }
    } else if !preamble.trim_ascii().is_empty() {
        let output = super::ruby::compact_in_script(input).unwrap_or_else(|| input.to_vec());
        // Without its outline the report starts with the blank line below it.
        return Some(output.strip_prefix(b"\n").unwrap_or(&output).to_vec());
    }
    output.extend_from_slice(&input[report.unwrap_or(finished)..]);
    Some(output)
}

fn summary_reports_success(line: &[u8]) -> bool {
    find_subslice(line, b" 0 failures").is_some()
        && find_subslice(line, b"error").is_none()
        && find_subslice(line, b"Failure").is_none()
}

fn line_start(input: &[u8], prefix: &[u8]) -> Option<usize> {
    if input.starts_with(prefix) {
        return Some(0);
    }
    find_subslice(input, &[b"\n".as_slice(), prefix].concat()).map(|index| index + 1)
}

fn rspec_summary(line: &[u8]) -> bool {
    line.first().is_some_and(u8::is_ascii_digit)
        && (line
            .windows(b" example,".len())
            .any(|part| part == b" example,")
            || line
                .windows(b" examples,".len())
                .any(|part| part == b" examples,"))
        && (line
            .windows(b" failure".len())
            .any(|part| part == b" failure")
            || line
                .windows(b" failures".len())
                .any(|part| part == b" failures"))
}
