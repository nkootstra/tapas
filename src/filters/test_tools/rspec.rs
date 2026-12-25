use super::{find_subslice, strip_ansi};
use crate::filters::is_newline;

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

/// Drops progress dots and passing examples. Errors outside examples, pending
/// examples and failures come before the totals and stay.
pub(super) fn compact(input: &[u8]) -> Option<Vec<u8>> {
    let input = &*strip_ansi(input);
    let finished = line_start(input, b"Finished in ")?;
    let summary = input[finished..]
        .split(is_newline)
        .find(|line| rspec_summary(line))?;
    let report = [&b"An error occurred "[..], b"Pending:", b"Failures:"]
        .iter()
        .filter_map(|heading| line_start(&input[..finished], heading))
        .min();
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
