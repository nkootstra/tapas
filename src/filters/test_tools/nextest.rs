use super::append_line;
use crate::filters::{find_subslice, is_newline, starts_with_any, strip_ansi_csi};

pub(super) fn route(argv: &[&[u8]]) -> bool {
    matches!(
        argv,
        [b"nextest", b"run", ..] | [b"cargo", b"nextest", b"run", ..]
    )
}

/// Drops passed tests, build progress and rules. Compiler warnings, slow and
/// leaky tests and the output of failed tests stay.
pub(super) fn compact(input: &[u8]) -> Option<Vec<u8>> {
    let mut has_start = false;
    let mut has_summary = false;
    let mut output = Vec::new();
    for raw in input.split(is_newline) {
        let clean = strip_ansi_csi(raw);
        let line = clean.trim_ascii();
        if line.starts_with(b"Starting ")
            && (find_subslice(line, b" tests across ").is_some()
                || find_subslice(line, b" test across ").is_some())
        {
            has_start = true;
            continue;
        }
        has_summary |= line.starts_with(b"Summary [");
        if !is_noise(line) {
            append_line(&mut output, clean.trim_ascii_end());
        }
    }
    (has_start && has_summary).then_some(output)
}

fn is_noise(line: &[u8]) -> bool {
    line.is_empty()
        || starts_with_any(
            line,
            &[
                b"PASS [".as_slice(),
                b"Nextest run ID ",
                b"Compiling ",
                b"Checking ",
                b"Finished ",
            ],
        )
        || line.chunks(3).all(|character| character == "─".as_bytes())
}
