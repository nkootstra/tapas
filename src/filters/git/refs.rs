use crate::filters::is_newline;

/// Returns the input unchanged, claiming only that it is unchanged.
///
/// The fallback every gate in this module aims at: a command tapas does not understand
/// costs its compaction, not its output.
pub(super) fn passthrough(input: &[u8]) -> FilterOutput {
    FilterOutput::new(input.to_vec(), EvidenceClass::ByteExact)
}

/// Whether `expected` appears in `argv` exactly.
///
/// Exact membership is the right test only for flags git spells one way. For options it
/// also accepts as `--opt=value` this silently misses the valued forms, which is how
/// `--porcelain=v2` and `--stat=80` reached filters that could not read them. Those want
/// `has_arg_or_valued` or `has_stat_arg`.
pub(super) fn has_arg(argv: &[&[u8]], expected: &[u8]) -> bool {
    argv.contains(&expected)
}

/// Whether `expected` appears bare or carrying a value, as in `--porcelain=v2`.
///
/// Exact membership is not enough for options git also accepts in `--opt=value` form: the
/// valued spellings slip past the bypass gate and reach a filter that cannot read them.
pub(super) fn has_arg_or_valued(argv: &[&[u8]], expected: &[u8]) -> bool {
    argv.iter().any(|argument| {
        *argument == expected
            || (argument.starts_with(expected) && argument.get(expected.len()) == Some(&b'='))
    })
}

/// Whether any spelling of git's diffstat request is present.
///
/// `--stat` carries an optional value, and `--stat-width`, `--stat-name-width` and
/// `--stat-count` are separate options that each produce a diffstat on their own --
/// verified against git 2.54. Matching only the bare flag sent every other spelling to
/// the plain-log compactor, which drops the diffstat outright. No other git option
/// begins with `--stat`, so the prefix is the whole family and nothing else.
pub(super) fn has_stat_arg(argv: &[&[u8]]) -> bool {
    argv.iter().any(|argument| argument.starts_with(b"--stat"))
}

pub(super) fn has_format_or_pretty_arg(argv: &[&[u8]]) -> bool {
    argv.iter().any(|argument| {
        matches!(*argument, b"--format" | b"--pretty")
            || argument.starts_with(b"--format=")
            || argument.starts_with(b"--pretty=")
    })
}

pub(super) fn compact_trimmed_lines(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    for line in input.split(is_newline) {
        let line = line.trim_ascii();
        if !line.is_empty() {
            output.extend_from_slice(line);
            output.push(b'\n');
        }
    }
    output
}

pub(super) fn compact_remote(argv: &[&[u8]], input: &[u8]) -> Option<Vec<u8>> {
    let args = argv;
    if args.len() > 1 && !has_arg(args, b"-v") && !has_arg(args, b"--verbose") {
        return None;
    }
    if args.len() <= 1 {
        return Some(compact_trimmed_lines(input));
    }

    let mut output = Vec::with_capacity(input.len());
    for line in input.split(is_newline) {
        if line.trim_ascii().is_empty() {
            continue;
        }
        let fields = line
            .split(u8::is_ascii_whitespace)
            .filter(|field| !field.is_empty())
            .collect::<Vec<_>>();
        if fields.len() < 3 {
            return None;
        }
        for (index, field) in fields.iter().enumerate() {
            if index > 0 {
                output.push(b' ');
            }
            output.extend_from_slice(field);
        }
        output.push(b'\n');
    }
    Some(output)
}

pub(super) fn compact_shortlog(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    for line in input.split(is_newline) {
        let line = line.trim_ascii();
        if line.is_empty() {
            continue;
        }
        let Some(count_end) = line.iter().position(|byte| !byte.is_ascii_digit()) else {
            output.extend_from_slice(line);
            output.push(b'\n');
            continue;
        };
        let count = &line[..count_end];
        let rest = line[count_end..].trim_ascii_start();
        if !count.is_empty() && !rest.is_empty() {
            output.extend_from_slice(count);
            output.push(b' ');
            output.extend_from_slice(rest);
        } else {
            output.extend_from_slice(line);
        }
        output.push(b'\n');
    }
    output
}

pub(super) fn compact_worktree(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    for line in input.split(is_newline) {
        let line = line.trim_ascii();
        if line.is_empty() {
            continue;
        }
        let mut sha = None;
        let mut cursor = 0;
        for token in line.split(u8::is_ascii_whitespace) {
            let start = line[cursor..]
                .iter()
                .position(|byte| !byte.is_ascii_whitespace())
                .map_or(line.len(), |offset| cursor + offset);
            let end = start.saturating_add(token.len());
            if token.len() >= 7 && token.iter().all(u8::is_ascii_hexdigit) {
                let rest = line[end..].trim_ascii_start();
                if rest.is_empty() || rest.starts_with(b"[") {
                    sha = Some((start, end));
                    break;
                }
            }
            cursor = end;
        }
        if let Some((start, end)) = sha {
            output.extend_from_slice(line[..start].trim_ascii_end());
            output.push(b' ');
            output.extend_from_slice(&line[start..end]);
            let rest = line[end..].trim_ascii_start();
            if !rest.is_empty() {
                output.push(b' ');
                output.extend_from_slice(rest);
            }
        } else {
            output.extend_from_slice(line);
        }
        output.push(b'\n');
    }
    output
}

pub(super) fn matches_diff(input: &[u8]) -> bool {
    find_diff_start(input).is_some()
}

pub(super) fn matches_branch(input: &[u8]) -> bool {
    first_nonempty_line(input).is_some_and(|line| {
        line.len() >= 3
            && line[2] != b' '
            && ((line[0] == b'*' && line[1] == b' ') || (line[0] == b' ' && line[1] == b' '))
    })
}

pub(super) fn matches_reflog(input: &[u8]) -> bool {
    first_nonempty_line(input)
        .and_then(parse_reflog_line)
        .is_some()
}

struct ReflogLine<'a> {
    sha: [u8; 7],
    reference: &'a [u8],
    index: &'a [u8],
    rest: &'a [u8],
}

fn parse_reflog_line(line: &[u8]) -> Option<ReflogLine<'_>> {
    if line.len() < 16 || !line[..7].iter().all(u8::is_ascii_hexdigit) || line[7] != b' ' {
        return None;
    }
    let after_sha = &line[8..];
    let at_brace = find_subslice(after_sha, b"@{")?;
    if at_brace == 0 || after_sha[..at_brace].contains(&b' ') {
        return None;
    }
    let after_brace = &after_sha[at_brace + 2..];
    let close = after_brace.iter().position(|byte| *byte == b'}')?;
    let index = &after_brace[..close];
    if index.is_empty() || !index.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let rest = after_brace[close + 1..].strip_prefix(b": ")?;
    Some(ReflogLine {
        sha: line[..7].try_into().ok()?,
        reference: &after_sha[..at_brace],
        index,
        rest,
    })
}

pub(super) fn apply_reflog(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let mut previous = None;
    for line in input.split(is_newline) {
        if line.is_empty() {
            continue;
        }
        let Some(parsed) = parse_reflog_line(line) else {
            output.extend_from_slice(line);
            output.push(b'\n');
            previous = None;
            continue;
        };
        if previous == Some(parsed.sha) {
            output.push(b'~');
        } else {
            output.extend_from_slice(&parsed.sha);
        }
        output.push(b' ');
        if parsed.reference != b"HEAD" {
            output.extend_from_slice(parsed.reference);
        }
        output.push(b'@');
        output.extend_from_slice(parsed.index);
        output.push(b' ');
        output.extend_from_slice(parsed.rest);
        output.push(b'\n');
        previous = Some(parsed.sha);
    }
    output
}

/// Removes the column padding. Local and remote branches all stay: a shared
/// name does not say that they point at the same commit.
pub(super) fn apply_branch(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    for raw in input.split(is_newline) {
        let line = raw.strip_suffix(b"\r").unwrap_or(raw);
        if line.is_empty() || write_verbose_branch_line(&mut output, line) {
            continue;
        }
        if line.starts_with(b"  ") {
            output.push(b' ');
            output.extend_from_slice(line.trim_ascii_start());
        } else {
            output.extend_from_slice(line);
        }
        output.push(b'\n');
    }
    output
}

fn write_verbose_branch_line(output: &mut Vec<u8>, line: &[u8]) -> bool {
    let current = line.starts_with(b"* ");
    if !current && !line.starts_with(b"  ") {
        return false;
    }
    let rest = line[2..].trim_ascii_start();
    let Some(sha_start) = find_sha7_token(rest) else {
        return false;
    };
    if sha_start == 0 {
        return false;
    }
    let after_branch = &rest[sha_start..];
    let tail = after_branch[7..].trim_ascii_start();
    if current {
        output.extend_from_slice(b"* ");
    }
    output.extend_from_slice(rest[..sha_start].trim_ascii_end());
    output.push(b' ');
    output.extend_from_slice(&after_branch[..7]);
    if !tail.is_empty() {
        output.push(b' ');
        output.extend_from_slice(tail);
    }
    output.push(b'\n');
    true
}

fn find_sha7_token(line: &[u8]) -> Option<usize> {
    if line.len() < 7 {
        return None;
    }
    (0..=line.len().saturating_sub(7)).find(|&index| {
        (index == 0 || line[index - 1] == b' ')
            && (index + 7 == line.len() || line[index + 7] == b' ')
            && line[index..index + 7].iter().all(u8::is_ascii_hexdigit)
    })
}

use super::diff::first_nonempty_line;
use super::log::find_diff_start;
use super::{EvidenceClass, FilterOutput, find_subslice};
