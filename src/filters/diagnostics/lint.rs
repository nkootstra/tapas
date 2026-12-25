use super::super::{
    append_line, contains_any, find_subslice, rfind_subslice, strip_ansi_csi as strip_ansi,
};
use crate::filters::is_newline;

pub(super) fn matches_lint(input: &[u8]) -> bool {
    contains_any(input, &[b" problem".as_slice(), b"lint/"])
        || find_subslice(input, b"error").is_some() && find_subslice(input, b"warning").is_some()
}

pub(super) fn compact_lint(stdout: &[u8], stderr: &[u8]) -> Vec<u8> {
    let mut output = compact_lint_rows(stdout);
    output.extend(compact_lint_rows(stderr));
    output
}

pub(super) fn lint_reports_findings(stdout: &[u8], stderr: &[u8]) -> bool {
    [stdout, stderr].iter().any(|stream| {
        stream.split(is_newline).any(|line| {
            let line = strip_ansi(line);
            is_lint_row(line.trim_ascii()) || find_subslice(&line, b" problem").is_some()
        })
    })
}

/// Whether a line is eslint's closing count, `✖ 2 problems (1 error, 1 warning)`.
pub(in crate::filters) fn has_lint_totals(input: &[u8]) -> bool {
    find_subslice(input, "\u{2716} ".as_bytes()).is_some()
        && input.split(is_newline).any(|line| {
            strip_ansi(line)
                .strip_prefix("\u{2716} ".as_bytes())
                .is_some_and(|count| find_subslice(count, b" problem").is_some())
        })
}

/// Eslint pads its rows into columns. Drops that padding and blank lines, and
/// keeps every other line: a message can run over several.
pub(in crate::filters) fn compact_lint_rows(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    for raw in input.split(is_newline) {
        let clean = strip_ansi(raw);
        let line = clean.trim_ascii_end();
        if line.is_empty() {
            continue;
        }
        let row = line.trim_ascii_start();
        if is_lint_row(row) {
            append_row(&mut output, row);
        } else {
            append_line(&mut output, line);
        }
    }
    output
}

/// `3:14  error  message  rule`, or stylelint's `3:14  ✖  message  rule`
fn is_lint_row(line: &[u8]) -> bool {
    let digits = |text: &[u8]| text.iter().take_while(|b| b.is_ascii_digit()).count();
    let row = digits(line);
    let Some(rest) = line[row..].strip_prefix(b":") else {
        return false;
    };
    let column = digits(rest);
    let severity = rest[column..].trim_ascii_start();
    row > 0
        && column > 0
        && severity.len() < rest.len() - column
        && [
            b"error ".as_slice(),
            b"warning ",
            "✖ ".as_bytes(),
            "⚠ ".as_bytes(),
        ]
        .iter()
        .any(|name| severity.starts_with(name))
}

/// Drops the padding after the place and the severity, and before the rule. The
/// message keeps its spaces.
fn append_row(output: &mut Vec<u8>, mut row: &[u8]) {
    for _ in 0..2 {
        let end = row.iter().position(|byte| *byte == b' ');
        let (field, rest) = row.split_at(end.unwrap_or(row.len()));
        output.extend_from_slice(field);
        output.push(b' ');
        row = rest.trim_ascii_start();
    }
    if let Some(padding) = rfind_subslice(row, b"  ") {
        output.extend_from_slice(row[..padding].trim_ascii_end());
        output.push(b' ');
        row = &row[padding + 2..];
    }
    append_line(output, row);
}
