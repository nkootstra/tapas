use crate::filters::is_newline;

pub(super) fn matches_merge(input: &[u8]) -> bool {
    first_nonempty_line(input).is_some_and(|line| {
        line.starts_with(b"Merge made by")
            || (line.starts_with(b"Updating ") && find_subslice(line, b"..").is_some())
            || line.starts_with(b"Already up to date")
    })
}

/// Shortens the header and diffstat lines; every other line stays.
pub(super) fn apply_merge(stdout: &[u8], stderr: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(stdout.len() + stderr.len());
    for stream in [stdout, stderr] {
        let mut lines = stream.split(is_newline).peekable();
        while let Some(line) = lines.next() {
            if line.is_empty() {
                continue;
            }
            // Only the following line says that the update is a fast-forward.
            if let Some(range) = line.strip_prefix(b"Updating ")
                && lines.next_if(|next| *next == b"Fast-forward").is_some()
            {
                output.extend_from_slice(b"@ ff ");
                output.extend_from_slice(range);
                output.push(b'\n');
            } else if let Some(strategy) = line
                .strip_prefix(b"Merge made by the '")
                .and_then(|rest| rest.strip_suffix(b"' strategy."))
            {
                output.extend_from_slice(b"@ merge ");
                output.extend_from_slice(strategy);
                output.push(b'\n');
            } else if line == b"Already up to date." {
                output.extend_from_slice(b"up to date\n");
            } else if !write_stat_line(&mut output, line) {
                write_commit_line(&mut output, line);
            }
        }
    }
    output
}

/// Writes ` path | 3 ++-` as `path |3`. A binary file's sizes are not a graph,
/// so such a row is left to the caller.
fn write_stat_line(output: &mut Vec<u8>, line: &[u8]) -> bool {
    let Some(row) = line.strip_prefix(b" ") else {
        return false;
    };
    let Some(pipe) = rfind_subslice(row, b" | ") else {
        return false;
    };
    let counts = row[pipe + 3..].trim_ascii_start();
    let digits = counts
        .iter()
        .position(|byte| !byte.is_ascii_digit())
        .unwrap_or(counts.len());
    if digits == 0 || !counts[digits..].iter().all(|byte| b" +-".contains(byte)) {
        return false;
    }
    output.extend_from_slice(row[..pipe].trim_ascii_end());
    output.extend_from_slice(b" |");
    output.extend_from_slice(&counts[..digits]);
    output.push(b'\n');
    true
}

use super::commit::write_commit_line;
use super::diff::first_nonempty_line;
use super::{find_subslice, rfind_subslice};
