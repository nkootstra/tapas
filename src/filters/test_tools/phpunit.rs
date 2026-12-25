use super::strip_ansi;
use crate::filters::is_newline;

/// Drops the progress rows, header and blank lines of each PHPUnit or ParaTest
/// report. A run that stopped before its totals stays whole: its last progress
/// row shows where.
pub(super) fn compact(input: &[u8]) -> Option<Vec<u8>> {
    let input = strip_ansi(input);
    let lines: Vec<&[u8]> = input.split_inclusive(is_newline).collect();
    let mut output = Vec::with_capacity(input.len() / 2);
    let mut index = 0;
    let mut found = false;
    while index < lines.len() {
        let totals = is_banner(lines[index])
            .then(|| {
                lines[index + 1..]
                    .iter()
                    .take_while(|line| !is_banner(line))
                    .position(|line| is_totals(line))
            })
            .flatten();
        let Some(totals) = totals else {
            output.extend_from_slice(lines[index]);
            index += 1;
            continue;
        };
        found = true;
        let end = index + 2 + totals;
        for line in &lines[index + 1..end] {
            let text = line.trim_ascii_end();
            if !text.is_empty() && !is_header(text) && !is_progress(text) {
                output.extend_from_slice(line);
            }
        }
        index = end;
    }
    found.then_some(output)
}

fn is_banner(line: &[u8]) -> bool {
    line.trim_ascii_end()
        .ends_with(b" by Sebastian Bergmann and contributors.")
}

fn is_totals(line: &[u8]) -> bool {
    let line = line.trim_ascii_end();
    line.starts_with(b"OK (") && line.ends_with(b")")
        || line.starts_with(b"Tests: ") && super::find_subslice(line, b", Assertions: ").is_some()
        || line == b"No tests executed!"
}

fn is_header(line: &[u8]) -> bool {
    line.starts_with(b"Runtime:  ")
        || line.starts_with(b"Configuration: ")
        || line.starts_with(b"Time: ") && super::find_subslice(line, b", Memory: ").is_some()
}

/// `..S..  65 / 836 (  7%)`
fn is_progress(line: &[u8]) -> bool {
    let marks = line
        .iter()
        .take_while(|byte| b".FEWRSIDN".contains(byte))
        .count();
    let counts = &line[marks..];
    marks > 0
        && counts.starts_with(b" ")
        && counts.ends_with(b"%)")
        && counts.contains(&b'/')
        && counts
            .iter()
            .all(|byte| byte.is_ascii_digit() || b" /(%)".contains(byte))
}
