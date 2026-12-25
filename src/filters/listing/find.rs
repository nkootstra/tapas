use super::pipe::{field_remainder, trim_ascii_start_space};
use crate::filters::is_newline;

/// How many names of one directory are listed before the rest is counted.
const SHOWN: usize = 50;

struct FindEntry<'a> {
    path: &'a [u8],
    parent_len: usize,
    is_dir: bool,
}

impl<'a> FindEntry<'a> {
    fn new(path: &'a [u8], is_dir: bool) -> Self {
        let parent_len = path
            .iter()
            .rposition(|byte| *byte == b'/')
            .map_or(0, |index| index.max(1));
        Self {
            path,
            parent_len,
            is_dir,
        }
    }

    fn parent(&self) -> &[u8] {
        if self.parent_len == 0 {
            b"."
        } else {
            &self.path[..self.parent_len]
        }
    }
}

/// Expects input that `matches_find_ls` accepted, so every non-empty line is
/// already known to be a `find -ls` line and is not validated again.
pub(super) fn apply_find_ls(input: &[u8]) -> Vec<u8> {
    let mut entries = Vec::new();
    for line in input.split(is_newline) {
        let Some(path) = field_remainder(line, 10) else {
            continue;
        };
        let is_dir = nth_field(line, 2).is_some_and(|mode| mode.starts_with(b"d"));
        entries.push(FindEntry::new(path, is_dir));
    }
    render_find(entries, input.len(), b"entries", true)
}

pub(super) fn find_has_type_file(argv: &[&[u8]]) -> bool {
    argv.windows(2)
        .any(|pair| pair[0] == b"-type" && pair[1] == b"f")
}

pub(super) fn matches_find_plain(input: &[u8]) -> bool {
    if input.is_empty() {
        return false;
    }
    let mut saw_any = false;
    for raw in input.split(is_newline) {
        let line = raw.strip_suffix(b"\r").unwrap_or(raw);
        if line.is_empty() {
            continue;
        }
        if line.contains(&0) || matches!(line[0], b' ' | b'\t') {
            return false;
        }
        saw_any = true;
    }
    saw_any
}

pub(super) fn apply_find_plain(input: &[u8], files_noun: bool) -> Vec<u8> {
    let entries = input
        .split(is_newline)
        .map(|raw| raw.strip_suffix(b"\r").unwrap_or(raw))
        .filter(|path| !path.is_empty() && !path.contains(&0))
        .map(|path| FindEntry::new(path, false))
        .collect();
    let noun: &[u8] = if files_noun { b"files" } else { b"entries" };
    render_find(entries, input.len(), noun, false)
}

fn render_find(
    mut entries: Vec<FindEntry<'_>>,
    capacity: usize,
    noun: &[u8],
    long_listing: bool,
) -> Vec<u8> {
    entries.sort_unstable_by(|left, right| {
        left.parent()
            .cmp(right.parent())
            .then_with(|| left.path.cmp(right.path))
            .then_with(|| {
                // In long listings, equal paths can have different directory
                // markers. Both slices borrow the same input, in source order.
                if long_listing {
                    left.path.as_ptr().cmp(&right.path.as_ptr())
                } else {
                    std::cmp::Ordering::Equal
                }
            })
    });

    let mut output = Vec::with_capacity(capacity);
    let mut index = 0;
    while index < entries.len() {
        let parent = entries[index].parent();
        let mut end = index + 1;
        while end < entries.len() && entries[end].parent() == parent {
            end += 1;
        }
        let group = &entries[index..end];
        if group.len() >= 3 {
            if long_listing {
                output.extend_from_slice(parent);
                output.push(b'/');
            } else {
                write_parent_label(&mut output, parent);
            }
            output.extend_from_slice(b" (");
            output.extend_from_slice(group.len().to_string().as_bytes());
            output.push(b' ');
            output.extend_from_slice(noun);
            output.extend_from_slice(b": ");
            for (position, entry) in group.iter().take(SHOWN).enumerate() {
                if position > 0 {
                    output.extend_from_slice(b", ");
                }
                output.extend_from_slice(basename(entry.path));
                if entry.is_dir {
                    output.push(b'/');
                }
            }
            let last = group.last().expect("find group is non-empty");
            write_find_boundary(&mut output, group.len(), basename(last.path), last.is_dir);
            output.extend_from_slice(b")\n");
        } else {
            for entry in group {
                output.extend_from_slice(entry.path);
                if entry.is_dir {
                    output.push(b'/');
                }
                output.push(b'\n');
            }
        }
        index = end;
    }
    output
}

fn write_parent_label(output: &mut Vec<u8>, parent: &[u8]) {
    if parent == b"." {
        output.extend_from_slice(b"./");
        return;
    }
    output.extend_from_slice(parent);
    if !parent.ends_with(b"/") {
        output.push(b'/');
    }
}

pub(super) fn nth_field(mut input: &[u8], wanted: usize) -> Option<&[u8]> {
    for index in 0..=wanted {
        input = trim_ascii_start_space(input);
        if input.is_empty() {
            return None;
        }
        let end = input
            .iter()
            .position(|byte| matches!(byte, b' ' | b'\t'))
            .unwrap_or(input.len());
        if index == wanted {
            return Some(&input[..end]);
        }
        input = &input[end..];
    }
    None
}

fn basename(path: &[u8]) -> &[u8] {
    path.iter()
        .rposition(|byte| *byte == b'/')
        .map_or(path, |index| {
            let tail = &path[index + 1..];
            if tail.is_empty() { path } else { tail }
        })
}

fn write_find_boundary(output: &mut Vec<u8>, total: usize, last: &[u8], last_is_dir: bool) {
    if total <= SHOWN {
        return;
    }
    let omitted = total - SHOWN - 1;
    if omitted > 0 {
        output.extend_from_slice(b"; ");
        output.extend_from_slice(omitted.to_string().as_bytes());
        output.extend_from_slice(b" omitted");
    }
    output.extend_from_slice(b"; last: ");
    output.extend_from_slice(last);
    if last_is_dir {
        output.push(b'/');
    }
    if omitted > 0 {
        output.extend_from_slice(b"; --raw for all");
    }
}
