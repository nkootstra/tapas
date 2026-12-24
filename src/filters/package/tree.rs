use crate::filters::is_newline;

/// Replaces the drawn branches of a dependency tree with one space for each
/// level. Every entry stays, because a nested version is often the question.
pub(in crate::filters) fn compact_tree(input: &[u8]) -> Option<Vec<u8>> {
    if !contains_tree_marker(input) && !is_pnpm_list(input) {
        return None;
    }
    let mut output = Vec::with_capacity(input.len());
    // The column of every open level: tools draw levels two to four wide.
    let mut columns: Vec<usize> = Vec::new();
    for raw in input.split(is_newline) {
        let clean = strip_ansi(raw);
        let line = trim_end(&clean);
        let (text, column, drawn, branch) = split_branches(line);
        if text.is_empty() || line.starts_with(b"Legend:") {
            continue;
        }
        if !drawn {
            if column == 0 {
                columns.clear();
            }
            append_line(&mut output, line);
            continue;
        }
        while columns
            .last()
            .is_some_and(|open| *open > column || branch && *open == column)
        {
            columns.pop();
        }
        output.resize(output.len() + columns.len() + 1, b' ');
        append_line(&mut output, text);
        // A line without its own branch describes the entry above it.
        if branch {
            columns.push(column);
        }
    }
    Some(output)
}

/// The text after the drawing, its column, and whether the line has a drawing
/// and a branch of its own.
fn split_branches(line: &[u8]) -> (&[u8], usize, bool, bool) {
    let mut rest = line;
    let mut column = 0;
    let mut drawn = false;
    let mut branch = false;
    loop {
        rest = match rest {
            [b' ', after @ ..] | [0xc2, 0xa0, after @ ..] => after,
            [0xe2, 0x94, stroke, after @ ..] => {
                drawn = true;
                branch |= *stroke == 0x80;
                after
            }
            _ => return (rest, column, drawn, branch),
        };
        column += 1;
    }
}

fn contains_tree_marker(input: &[u8]) -> bool {
    TREE_PREFIXES
        .iter()
        .any(|prefix| find_subslice(input, prefix).is_some())
}

fn is_pnpm_list(input: &[u8]) -> bool {
    input.starts_with(b"Legend:")
        || find_subslice(input, b"\ndependencies:").is_some()
        || find_subslice(input, b"\ndevDependencies:").is_some()
        || find_subslice(input, b"\noptionalDependencies:").is_some()
}

const TREE_PREFIXES: &[&[u8]] = &[
    "── ".as_bytes(),
    "─┬ ".as_bytes(),
    "├─ ".as_bytes(),
    "└─ ".as_bytes(),
];
use super::{append_line, find_subslice, strip_ansi, trim_end};
