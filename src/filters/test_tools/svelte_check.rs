//! The two ways `svelte-check` prints a finding.

use super::find_subslice;
use super::tsc::Diagnostic;
use crate::filters::is_newline;

/// Ends the report that `svelte-check` writes for coding agents.
const TOTALS: &[u8] = b" FILES_WITH_PROBLEMS";
const WORKSPACE: &[u8] = b"Loading svelte-check in workspace: ";
const LINK: &[u8] = b"https://svelte.dev/e/";

pub(super) fn has_report(input: &[u8]) -> bool {
    find_subslice(input, TOTALS).is_some() || find_subslice(input, WORKSPACE).is_some()
}

/// Reads `1798205089051 ERROR "src/A.svelte" 3:7 "text"`.
pub(super) fn parse_row(line: &[u8]) -> Option<Diagnostic> {
    let row = without_time(line)?;
    let (kind, row) = [
        (&b"error "[..], &b"ERROR \""[..]),
        (b"warning ", b"WARNING \""),
    ]
    .iter()
    .find_map(|(kind, start)| Some((*kind, row.strip_prefix(*start)?)))?;
    let file_end = find_subslice(row, b"\" ")?;
    let place = &row[file_end + 2..];
    let place_end = find_subslice(place, b" \"")?;
    let text = place[place_end + 2..].strip_suffix(b"\"")?;
    let mut message = Vec::with_capacity(text.len());
    let mut escaped = false;
    for &byte in text {
        match byte {
            b'\\' if !escaped => {
                escaped = true;
                continue;
            }
            b'n' if escaped => message.push(b'\n'),
            b't' if escaped => message.push(b'\t'),
            b'"' | b'\\' => message.push(byte),
            // `\u001b` and the like stay as they were.
            _ if escaped => message.extend_from_slice(&[b'\\', byte]),
            _ => message.push(byte),
        }
        escaped = false;
    }
    Some(diagnostic(
        kind,
        &row[..file_end],
        &place[..place_end],
        &message,
    ))
}

/// The start time and folder say nothing, and the totals need no time.
pub(super) fn totals(line: &[u8]) -> Option<&[u8]> {
    let row = without_time(line)?;
    if row.starts_with(b"START \"") {
        return Some(b"");
    }
    (row.starts_with(b"COMPLETED ") && row.ends_with(TOTALS)).then_some(row)
}

fn without_time(line: &[u8]) -> Option<&[u8]> {
    let (time, row) = line.split_at_checked(13)?;
    time.iter()
        .all(u8::is_ascii_digit)
        .then(|| row.strip_prefix(b" "))?
}

/// Reads the lines of a finding as people see it, and tells how many there are:
/// `/repo/src/A.svelte:3:7`, `Error: text (ts)` and up to three source lines.
pub(super) fn parse_block<L: AsRef<[u8]>>(lines: &[L]) -> Option<(Diagnostic, usize)> {
    /// More lines than a message has.
    const LONGEST: usize = 40;
    let line = |index: usize| lines.get(index).map(|line| line.as_ref().trim_ascii_end());
    let (kind, first) = [(&b"error "[..], &b"Error: "[..]), (b"warning ", b"Warn: ")]
        .iter()
        .find_map(|(kind, start)| Some((*kind, line(1)?.strip_prefix(*start)?)))?;
    let (file, position) = place(line(0)?)?;
    let mut message = first.to_vec();
    let mut end = 2;
    let source = loop {
        if let Some(source) = [&b" (ts)"[..], b" (js)", b" (svelte)", b" (css)"]
            .iter()
            .find(|source| message.ends_with(source))
            .map(|source| source.len())
        {
            break source;
        }
        if end > LONGEST {
            return None;
        }
        message.push(b'\n');
        message.extend_from_slice(line(end)?);
        end += 1;
    };
    message.truncate(message.len() - source);
    // The source around the place, with an empty line below it. One of its
    // lines can itself be empty. A crash can also follow the finding.
    let excerpt = (1..=3)
        .take_while(|count| {
            line(end + count - 1).is_some_and(|line| {
                place(line).is_none()
                    && !line.starts_with(b"=====")
                    && find_subslice(line, b"rror").is_none()
                    && find_subslice(line, b"ERROR").is_none()
            })
        })
        .filter(|count| line(end + count).is_none_or(<[u8]>::is_empty))
        .last()
        .unwrap_or(0);
    Some((diagnostic(kind, file, position, &message), end + excerpt))
}

/// Splits `/repo/src/A.svelte:3:7`.
fn place(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let column = line.iter().rposition(|byte| *byte == b':')?;
    let row = line[..column].iter().rposition(|byte| *byte == b':')?;
    let is_number = |part: &[u8]| !part.is_empty() && part.iter().all(u8::is_ascii_digit);
    (row > 0 && is_number(&line[row + 1..column]) && is_number(&line[column + 1..]))
        .then(|| (&line[..row], &line[row + 1..]))
}

/// Svelte puts a link below its message. Its last part names the rule.
fn diagnostic(kind: &[u8], file: &[u8], position: &[u8], message: &[u8]) -> Diagnostic {
    let mut text = kind.to_vec();
    let mut lines: Vec<_> = message.split(is_newline).collect();
    if let Some(rule) = lines.last().and_then(|line| line.strip_prefix(LINK)) {
        text.extend_from_slice(rule);
        text.extend_from_slice(b": ");
        lines.pop();
    }
    text.extend_from_slice(&lines.join(&b"\n"[..]));
    Diagnostic {
        file: file.to_vec(),
        position: position.to_vec(),
        message: text,
    }
}

/// The folder in front of every path of a report for people.
pub(super) fn workspace(line: &[u8]) -> Option<&[u8]> {
    line.strip_prefix(WORKSPACE)
}
