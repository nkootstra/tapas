use crate::filters::{append_line, is_newline};

pub(super) fn matches_tree(input: &[u8]) -> bool {
    if input.is_empty() || matches!(input[0], b' ' | b'\t' | 0..=0x1f) {
        return false;
    }
    input
        .split(is_newline)
        .take(6)
        .any(|line| unicode_tree_line(line) || parse_ascii_tree_line(line).is_some())
}

pub(super) fn matches_ls_long(input: &[u8]) -> bool {
    input
        .split(is_newline)
        .find(|line| !line.is_empty())
        .is_some_and(|line| is_ls_total(line) || is_ls_long_line(line))
}

fn is_ls_total(line: &[u8]) -> bool {
    line.strip_prefix(b"total ")
        .is_some_and(|rest| !rest.is_empty() && rest.iter().all(u8::is_ascii_digit))
}

fn is_ls_long_line(line: &[u8]) -> bool {
    line.len() >= 10
        && matches!(line[0], b'd' | b'-' | b'l' | b'c' | b'b' | b'p' | b's')
        && line[1..10]
            .iter()
            .all(|byte| matches!(byte, b'r' | b'w' | b'x' | b'-' | b's' | b'S' | b't' | b'T'))
}

/// Shortens the rows of `ls -l`, or of `find -ls` with two more fields in front.
/// Drops those two, the link count, the alignment and the total. An owner and
/// group like those of the row above become `~`.
pub(super) fn apply_long_rows(input: &[u8], before_mode: usize) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let mut above = (&b""[..], &b""[..]);
    for line in input.split(is_newline) {
        if line.is_empty() || is_ls_total(line) {
            continue;
        }
        let field = |index| nth_field(line, before_mode + index);
        let row = (
            field(0),
            field(2),
            field(3),
            field_remainder(line, before_mode + 8),
        );
        let (Some(mode), Some(owner), Some(group), Some(name)) = row else {
            append_line(&mut output, line);
            continue;
        };
        output.extend_from_slice(mode);
        // `ls -o` has the size where the group should be.
        if above == (owner, group) && !group[0].is_ascii_digit() {
            output.extend_from_slice(b" ~");
        } else {
            for text in [owner, group] {
                output.push(b' ');
                output.extend_from_slice(text);
            }
        }
        above = (owner, group);
        for text in (4..8).filter_map(field) {
            output.push(b' ');
            output.extend_from_slice(text);
        }
        output.push(b' ');
        append_line(&mut output, name);
    }
    output
}

/// Returns what follows the first `fields` space-separated fields of `line`,
/// trimmed, or `None` when nothing does. Walks the line once by index; a line
/// that runs out early leaves an empty remainder.
pub(super) fn field_remainder(line: &[u8], fields: usize) -> Option<&[u8]> {
    let mut index = 0;
    for _ in 0..fields {
        while index < line.len() && matches!(line[index], b' ' | b'\t') {
            index += 1;
        }
        while index < line.len() && !matches!(line[index], b' ' | b'\t') {
            index += 1;
        }
    }
    let line = trim_ascii_end_space(trim_ascii_start_space(&line[index..]));
    (!line.is_empty()).then_some(line)
}

pub(super) fn trim_ascii_start_space(mut input: &[u8]) -> &[u8] {
    while input
        .first()
        .is_some_and(|byte| matches!(byte, b' ' | b'\t'))
    {
        input = &input[1..];
    }
    input
}

pub(super) fn trim_ascii_end_space(mut input: &[u8]) -> &[u8] {
    while input
        .last()
        .is_some_and(|byte| matches!(byte, b' ' | b'\t' | b'\r'))
    {
        input = &input[..input.len() - 1];
    }
    input
}

pub(super) fn matches_find_ls(input: &[u8]) -> bool {
    let mut saw_any = false;
    for line in input.split(is_newline) {
        if line.is_empty() {
            continue;
        }
        if !is_find_ls_line(line) {
            return false;
        }
        saw_any = true;
    }
    saw_any
}

fn is_find_ls_line(line: &[u8]) -> bool {
    let line = trim_ascii_start_space(line);
    let inode_end = line
        .iter()
        .position(|byte| !byte.is_ascii_digit())
        .unwrap_or(line.len());
    inode_end > 0
        && line
            .get(inode_end)
            .is_some_and(|byte| matches!(byte, b' ' | b'\t'))
        && nth_field(line, 2).is_some_and(is_mode)
        && field_remainder(line, 10).is_some()
}

/// Matches a mode such as `drwxr-xr-x`, optionally followed by `@` or `+`.
fn is_mode(field: &[u8]) -> bool {
    matches!(field.len(), 10 | 11)
        && b"-dlbcps".contains(&field[0])
        && field[1..10].iter().all(|byte| b"-rwxsStT".contains(byte))
}

pub(super) fn write_omission(output: &mut Vec<u8>, total: usize, shown: usize) {
    if total <= shown {
        return;
    }
    output.extend_from_slice(b"; ");
    output.extend_from_slice((total - shown).to_string().as_bytes());
    output.extend_from_slice(b" omitted; --raw for all");
}

use super::find::nth_field;
use super::tree_pipe::{parse_ascii_tree_line, unicode_tree_line};

#[cfg(test)]
mod tests {
    use super::{field_remainder, trim_ascii_end_space, trim_ascii_start_space};

    #[test]
    fn field_remainder_matches_field_by_field_scan() {
        fn field_by_field(mut line: &[u8], fields: usize) -> Option<&[u8]> {
            for _ in 0..fields {
                line = trim_ascii_start_space(line);
                let field_end = line.iter().position(|byte| matches!(byte, b' ' | b'\t'))?;
                line = &line[field_end..];
            }
            line = trim_ascii_start_space(line);
            let line = trim_ascii_end_space(line);
            (!line.is_empty()).then_some(line)
        }
        let mut state = 0x51ed_270b_u32;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        for _ in 0..20_000 {
            let line: Vec<u8> = (0..next() % 24)
                .map(|_| b"ab \t\r"[next() as usize % 5])
                .collect();
            let fields = next() as usize % 5;
            assert_eq!(
                field_remainder(&line, fields),
                field_by_field(&line, fields),
                "line {line:?} fields {fields}"
            );
        }
    }
}
