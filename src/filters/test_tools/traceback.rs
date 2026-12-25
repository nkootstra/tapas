use super::{append_line, find_subslice};
use crate::filters::is_newline;
use std::collections::HashSet;

/// Shows the calls of a Python traceback once. An equal one further on keeps
/// only the line that raised, because its exception can differ.
pub(super) fn compact_repeated(input: &[u8]) -> Option<Vec<u8>> {
    find_subslice(input, HEADER)?;
    let lines: Vec<_> = input.split_inclusive(is_newline).collect();
    let mut seen = HashSet::new();
    let mut output = Vec::with_capacity(input.len());
    let mut index = 0;
    while let Some(line) = lines.get(index) {
        output.extend_from_slice(line);
        index += 1;
        // pytest starts the lines of a traceback in a message with `E   `.
        let Some(prefix) = line.trim_ascii_end().strip_suffix(HEADER) else {
            continue;
        };
        let calls = lines[index..]
            .iter()
            .map_while(|line| line.strip_prefix(prefix))
            .take_while(|call| call.starts_with(b"  "))
            .collect::<Vec<_>>();
        let last = calls
            .iter()
            .rposition(|call| call.starts_with(b"  File \""))
            .unwrap_or(0);
        if last > 2 && !seen.insert(calls) {
            output.extend_from_slice(prefix);
            append_line(
                &mut output,
                format!("  [{last} lines as in an earlier traceback]").as_bytes(),
            );
            index += last;
        }
    }
    Some(output)
}

const HEADER: &[u8] = b"Traceback (most recent call last):";
