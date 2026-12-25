use crate::filters::is_newline;

pub(super) fn compact_acli(
    arg1: &[u8],
    arg2: &[u8],
    arg3: &[u8],
    stdout: &[u8],
) -> Option<Vec<u8>> {
    let table = arg1 == b"jira" && arg2 == b"workitem" && arg3 == b"search"
        || arg1 == b"confluence" && arg2 == b"space" && arg3 == b"list";
    if table {
        return Some(collapse_table(stdout));
    }
    let view = arg1 == b"jira" && arg2 == b"workitem" && arg3 == b"view"
        || arg1 == b"confluence" && arg2 == b"page" && arg3 == b"view";
    view.then(|| compact_acli_view(stdout))
}

/// Drops blank lines. Descriptions and comments are free text, so every other line stays.
fn compact_acli_view(stdout: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(stdout.len());
    for raw in stdout.split(is_newline) {
        let clean = strip_ansi(raw);
        let line = clean.trim_ascii_end();
        if !line.is_empty() {
            append_line(&mut output, line);
        }
    }
    output
}

use super::table::collapse_table;
use super::{append_line, strip_ansi};
