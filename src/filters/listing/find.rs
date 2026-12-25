use super::pipe::trim_ascii_start_space;
use crate::filters::is_newline;

/// How many names of one directory are listed before the rest is counted.
const SHOWN: usize = 50;

struct FindEntry<'a> {
    path: &'a [u8],
    parent_len: usize,
}

impl<'a> FindEntry<'a> {
    fn new(path: &'a [u8]) -> Self {
        let parent_len = path
            .iter()
            .rposition(|byte| *byte == b'/')
            .map_or(0, |index| index.max(1));
        Self { path, parent_len }
    }

    fn parent(&self) -> &[u8] {
        if self.parent_len == 0 {
            b"."
        } else {
            &self.path[..self.parent_len]
        }
    }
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
        .map(FindEntry::new)
        .collect();
    let noun: &[u8] = if files_noun { b"files" } else { b"entries" };
    render_find(entries, input.len(), noun)
}

fn render_find(mut entries: Vec<FindEntry<'_>>, capacity: usize, noun: &[u8]) -> Vec<u8> {
    entries.sort_unstable_by(|left, right| {
        left.parent()
            .cmp(right.parent())
            .then_with(|| left.path.cmp(right.path))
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
            write_parent_label(&mut output, parent);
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
            }
            let last = group.last().expect("find group is non-empty");
            write_find_boundary(&mut output, group.len(), basename(last.path));
            output.extend_from_slice(b")\n");
        } else {
            for entry in group {
                output.extend_from_slice(entry.path);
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

fn write_find_boundary(output: &mut Vec<u8>, total: usize, last: &[u8]) {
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
    if omitted > 0 {
        output.extend_from_slice(b"; --raw for all");
    }
}
