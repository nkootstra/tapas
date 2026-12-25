use crate::filters::{is_newline, is_space, starts_with_any};

pub(super) fn matches_log(input: &[u8]) -> bool {
    first_nonempty_line(input).is_some_and(is_commit_line)
}

// Check every record before compacting. A later subject can hide an empty
// commit, and log.showSignature can insert arbitrary verifier diagnostics.
pub(super) fn has_unexpected_header(mut input: &[u8]) -> bool {
    loop {
        let Some(end) = input.iter().position(|byte| *byte == b'\n') else {
            return true;
        };
        let rest = &input[end + 1..];
        if !take_subject(&mut rest.split(is_newline)) {
            return true;
        }
        let Some(next) = find_subslice(rest, b"\ncommit ") else {
            break;
        };
        input = &rest[next + 1..];
    }
    false
}

fn take_subject<'a>(lines: &mut impl Iterator<Item = &'a [u8]>) -> bool {
    let mut lines = lines.by_ref().peekable();
    lines.next_if(|line| line.starts_with(b"Merge:"));
    if lines.next_if(|line| line.starts_with(b"Author:")).is_some() {
        lines.next_if(|line| line.starts_with(b"Date:"));
    }
    lines
        .find(|line| !line.trim_ascii().is_empty())
        .is_some_and(|line| line.starts_with(b"    "))
}

// With no argv, only compact plain records and a single commit with a patch.
// An unindented line can carry notes, stats or another object's contents.
pub(super) fn compact_piped_history(input: &[u8]) -> Option<Vec<u8>> {
    input.strip_suffix(b"\n")?;
    let mut lines = input.split(is_newline);
    let mut commits = 0;
    while let Some(line) = lines.next() {
        if line.is_empty() || line.starts_with(b"    ") {
            continue;
        }
        if line.starts_with(b"diff --git a/") {
            if commits != 1 || lines.any(|line| line.starts_with(b"commit ")) {
                return None;
            }
            return apply_show(input);
        }
        if line.len() != b"commit ".len() + 40 || !is_commit_line(line) || !take_subject(&mut lines)
        {
            return None;
        }
        commits += 1;
    }
    Some(apply_log_compact(input))
}

pub(super) fn apply_show(input: &[u8]) -> Option<Vec<u8>> {
    let Some(diff_start) = find_diff_start(input) else {
        return Some(apply_log_with_body(input));
    };
    let mut header_end = diff_start;
    while header_end > 0 && matches!(input[header_end - 1], b' ' | b'\t' | b'\r' | b'\n') {
        header_end -= 1;
    }
    let mut output = apply_log_with_body(&input[..header_end]);
    output.push(b'\n');
    output.extend_from_slice(&apply_diff(&input[diff_start..])?);
    Some(output)
}

/// The whole commit message with the diffstat below it.
pub(super) fn apply_show_stat(input: &[u8]) -> Option<Vec<u8>> {
    // Git indents the message by four spaces, and the diffstat by one.
    let mut start = 0;
    let stat = input.split_inclusive(is_newline).find_map(|line| {
        let here = start;
        start += line.len();
        (line.starts_with(b" ") && !line.starts_with(b"    ")).then_some(here)
    })?;
    let mut output = apply_log_with_body(&input[..stat]);
    output.pop();
    let rows = input[stat..]
        .split(is_newline)
        .filter(|row| !row.is_empty());
    let rows = rows.map(|row| stat_line(row.strip_prefix(b" ").unwrap_or(row)));
    write_stat_rows(&mut output, &rows.collect::<Vec<_>>(), b"  ");
    output.push(b'\n');
    Some(output)
}

pub(super) fn find_diff_start(input: &[u8]) -> Option<usize> {
    // Find the first patch even when its prefixes are configured. The diff
    // filter decides whether it can safely compact the file headers.
    let marker = b"diff --";
    let mut offset = 0;
    while offset < input.len() {
        let found = find_subslice(&input[offset..], marker)?;
        let absolute = offset + found;
        if (absolute == 0 || input[absolute - 1] == b'\n')
            && super::diff::is_patch_header(&input[absolute..])
        {
            return Some(absolute);
        }
        offset = absolute + marker.len();
    }
    None
}

fn apply_log_with_body(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let mut sha7 = None;
    let mut subject_emitted = false;
    let mut in_body = false;
    let mut merge_parents = None;
    let mut details: Vec<&[u8]> = Vec::new();

    for line in input.split(is_newline) {
        if is_commit_line(line) {
            sha7 = line
                .get(b"commit ".len()..b"commit ".len() + 7)
                .and_then(|sha| <[u8; 7]>::try_from(sha).ok());
            subject_emitted = false;
            in_body = false;
            merge_parents = None;
            details.clear();
            continue;
        }
        let Some(commit_sha) = sha7 else {
            continue;
        };
        if !subject_emitted {
            if let Some(parents) = line.strip_prefix(b"Merge: ") {
                merge_parents = Some(parents);
                continue;
            }
            let Some(body) = line.strip_prefix(b"    ") else {
                if let Some(author) = line.strip_prefix(b"Author: ") {
                    details.push(author);
                } else if let Some(date) = line.strip_prefix(b"Date: ") {
                    details.push(date);
                }
                continue;
            };
            let subject = body.trim_ascii();
            if subject.is_empty() {
                continue;
            }
            if !output.is_empty() {
                output.push(b'\n');
            }
            output.extend_from_slice(&commit_sha);
            output.push(b' ');
            output.extend_from_slice(subject);
            if let Some(parents) = merge_parents {
                output.extend_from_slice(b"\np ");
                output.extend_from_slice(parents);
            }
            if !details.is_empty() {
                output.extend_from_slice(b"\nby");
            }
            for detail in &details {
                output.push(b' ');
                output.extend_from_slice(detail.trim_ascii());
            }
            subject_emitted = true;
            in_body = true;
            continue;
        }
        if in_body {
            if let Some(body) = line.strip_prefix(b"    ") {
                let body = body.trim_ascii();
                if !body.is_empty() {
                    output.extend_from_slice(b"\n  ");
                    output.extend_from_slice(body);
                }
            } else if !line.is_empty() {
                in_body = false;
            }
        }
    }
    if !output.is_empty() {
        output.push(b'\n');
    }
    output
}

fn is_commit_line(line: &[u8]) -> bool {
    let Some(rest) = line.strip_prefix(b"commit ") else {
        return false;
    };
    rest.len() >= 40
        && rest[..40].iter().all(u8::is_ascii_hexdigit)
        && rest.get(40).is_none_or(|byte| matches!(byte, b' ' | b'\t'))
}

/// A log of so few commits is read for the reasons in their messages. A longer
/// one is an overview, so it only counts the lines of each message.
const FULL_MESSAGES: usize = 5;

fn is_short_log(input: &[u8]) -> bool {
    let commits = input.split(is_newline).filter(|line| is_commit_line(line));
    commits.take(FULL_MESSAGES + 1).count() <= FULL_MESSAGES
}

#[derive(Default)]
struct CompactCommit {
    sha7: Option<[u8; 7]>,
    /// `by AUTHOR, DAY`.
    author: Vec<u8>,
    subject: Vec<u8>,
    important: Vec<u8>,
    omitted: usize,
    /// The message below the subject, for a short log.
    message: Option<Vec<u8>>,
}

impl CompactCommit {
    fn new(line: &[u8], full_message: bool) -> Self {
        Self {
            sha7: line
                .get(b"commit ".len()..b"commit ".len() + 7)
                .and_then(|sha| sha.try_into().ok()),
            message: full_message.then(Vec::new),
            ..Self::default()
        }
    }

    fn read_header(&mut self, line: &[u8]) {
        if let Some(author) = line.strip_prefix(b"Author: ") {
            let name = author.iter().position(|byte| *byte == b'<');
            let name = author[..name.unwrap_or(author.len())].trim_ascii();
            // A commit without a name still has an address.
            let name = if name.is_empty() { author } else { name };
            self.author = [b"by ", name].concat();
        } else if let Some(date) = line.strip_prefix(b"Date: ")
            && !self.author.is_empty()
        {
            self.author.extend_from_slice(b", ");
            self.author.extend_from_slice(&day(date.trim_ascii()));
        }
    }

    fn push(&mut self, line: &[u8]) {
        let body = line.trim_ascii();
        if body.is_empty() {
            return;
        }
        if self.subject.is_empty() {
            self.subject.extend_from_slice(body);
        } else if let Some(message) = &mut self.message {
            message.extend_from_slice(b"\n  ");
            message.extend_from_slice(line.trim_ascii_end());
        } else if is_important_log_body_line(body) {
            if !self.important.is_empty() {
                self.important.extend_from_slice(b"; ");
            }
            self.important.extend_from_slice(body);
        } else {
            self.omitted += 1;
        }
    }
}

/// The day of a date in Git's default format. Other formats stay as they are.
fn day(date: &[u8]) -> Vec<u8> {
    match date.split(is_space).collect::<Vec<_>>()[..] {
        [_, month, day, time, year, ..] if time.contains(&b':') => [month, day, year].join(&b' '),
        _ => date.to_vec(),
    }
}

pub(super) fn apply_log_compact(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let mut current = CompactCommit::default();
    let mut author = Vec::new();
    let full_messages = is_short_log(input);

    for line in input.split(is_newline) {
        if is_commit_line(line) {
            flush_compact_commit(&mut output, &current, &mut author);
            current = CompactCommit::new(line, full_messages);
            continue;
        }
        if current.sha7.is_none() {
            continue;
        }
        let Some(body) = line.strip_prefix(b"    ") else {
            current.read_header(line);
            continue;
        };
        current.push(body);
    }
    flush_compact_commit(&mut output, &current, &mut author);
    if !output.is_empty() {
        output.push(b'\n');
    }
    output
}

/// Writes a commit, below its author and day when these differ from those of the
/// commit before it.
fn flush_compact_commit(output: &mut Vec<u8>, commit: &CompactCommit, author: &mut Vec<u8>) {
    let (Some(sha7), false) = (commit.sha7, commit.subject.is_empty()) else {
        return;
    };
    if !output.is_empty() {
        output.push(b'\n');
    }
    if commit.author != *author {
        author.clone_from(&commit.author);
        output.extend_from_slice(author);
        output.push(b'\n');
    }
    output.extend_from_slice(&sha7);
    output.push(b' ');
    output.extend_from_slice(&commit.subject);
    if !commit.important.is_empty() {
        output.extend_from_slice(b" [");
        output.extend_from_slice(&commit.important);
        output.push(b']');
    }
    if commit.omitted > 0 {
        output.extend_from_slice(b" (+");
        output.extend_from_slice(commit.omitted.to_string().as_bytes());
        output.extend_from_slice(b" lines)");
    }
    output.extend_from_slice(commit.message.as_deref().unwrap_or_default());
}

fn is_important_log_body_line(line: &[u8]) -> bool {
    starts_with_any(
        line,
        &[
            b"Refs:".as_slice(),
            b"Ref:",
            b"Fixes:",
            b"Closes:",
            b"Resolves:",
            b"Related:",
            b"Issue:",
            b"BREAKING CHANGE",
            b"Co-authored-by:",
            b"Signed-off-by:",
        ],
    )
}

struct StatLine<'a> {
    raw: &'a [u8],
    parent: &'a [u8],
}

struct StatCommit<'a> {
    header: CompactCommit,
    lines: Vec<StatLine<'a>>,
}

pub(super) fn apply_log_stat_compact(mut input: &[u8]) -> Option<Vec<u8>> {
    let mut output = Vec::with_capacity(input.len());
    let mut compacted = false;
    let mut author = Vec::new();
    let full_messages = is_short_log(input);
    loop {
        // Leave the separating newline to flush_compact_commit or the raw
        // branch below. Preserve any other whitespace in ambiguous records.
        let end = find_subslice(input, b"\ncommit ").unwrap_or(input.len());
        let record = &input[..end];
        if let Some(commit) = parse_stat_commit(record, full_messages) {
            flush_compact_commit(&mut output, &commit.header, &mut author);
            write_stat_rows(&mut output, &commit.lines, b"  ");
            compacted = true;
            if end == input.len() {
                output.push(b'\n');
            }
        } else {
            if !output.is_empty() {
                output.push(b'\n');
            }
            output.extend_from_slice(record);
            author.clear();
        }
        if end == input.len() {
            return compacted.then_some(output);
        }
        input = &input[end + 1..];
    }
}

fn parse_stat_commit(record: &[u8], full_message: bool) -> Option<StatCommit<'_>> {
    let mut lines = record.split(is_newline);
    let header = lines.next()?;
    if !is_commit_line(header) {
        return None;
    }
    let mut current = StatCommit {
        header: CompactCommit::new(header, full_message),
        lines: Vec::new(),
    };
    for line in lines {
        if line.trim_ascii().is_empty() {
            continue;
        }
        if let Some(body) = line.strip_prefix(b"    ") {
            // A filename beginning with spaces can look like commit prose.
            if body.contains(&b'|') {
                return None;
            }
            current.header.push(body);
            continue;
        }
        if !current.header.subject.is_empty() {
            current
                .lines
                .push(stat_line(line.strip_prefix(b" ").unwrap_or(line)));
        } else {
            current.header.read_header(line);
        }
    }
    (!current.header.subject.is_empty()).then_some(current)
}

fn is_stat_change(changes: &[u8]) -> bool {
    if let Some(sizes) = changes.strip_prefix(b"Bin ") {
        let mut fields = sizes.split(is_space);
        let decimal = |n: &[u8]| !n.is_empty() && n.iter().all(u8::is_ascii_digit);
        return fields.next().is_some_and(decimal)
            && fields.next() == Some(b"->")
            && fields.next().is_some_and(decimal)
            && fields.next() == Some(b"bytes")
            && fields.next().is_none();
    }
    changes.first().is_some_and(u8::is_ascii_digit)
        && changes
            .iter()
            .all(|b| matches!(b, b'0'..=b'9' | b' ' | b'+' | b'-'))
}

// Only group complete standalone reports with a matching row count.
pub(super) fn compact_diff_stat(input: &[u8]) -> Option<Vec<u8>> {
    let mut rows = input.strip_suffix(b"\n")?.split(is_newline);
    let summary = rows.next_back()?.strip_prefix(b" ")?;
    let (count, rest) = summary.split_at(summary.iter().position(|b| *b == b' ')?);
    if !rest.starts_with(b" files changed") {
        return None;
    }
    let count = str::from_utf8(count).ok()?.parse::<usize>().ok()?;
    if count < 3 {
        return None;
    }
    let mut lines = Vec::new();
    for row in rows {
        let raw = row.strip_prefix(b" ")?;
        let changes = &raw[raw.iter().rposition(|b| *b == b'|')? + 1..];
        if raw.starts_with(b" ") || !is_stat_change(changes.trim_ascii_start()) {
            return None;
        }
        let mut line = stat_line(raw);
        // Shallow prefixes can save bytes while adding tokens.
        if line.parent.iter().filter(|&&b| b == b'/').count() < 3 {
            line.parent = b"";
        }
        lines.push(line);
    }
    if lines.len() != count {
        return None;
    }
    let mut output = Vec::with_capacity(input.len());
    write_stat_rows(&mut output, &lines, b" ");
    output.extend_from_slice(b"\n ");
    output.extend_from_slice(summary);
    output.push(b'\n');
    (output.len() < input.len()).then_some(output)
}

fn write_stat_rows(output: &mut Vec<u8>, lines: &[StatLine<'_>], prefix: &[u8]) {
    let mut write_line = |indent: &[u8], row: &[u8]| {
        if !output.is_empty() {
            output.push(b'\n');
        }
        output.extend_from_slice(prefix);
        output.extend_from_slice(indent);
        // Only grouped children have a known numeric field. Spaces before
        // the last pipe may belong to the filename, including literal pipes.
        if !indent.is_empty()
            && let Some(pipe) = row.iter().rposition(|b| *b == b'|')
            && let Some(count) = row[pipe + 1..].strip_prefix(b"  ")
        {
            output.extend_from_slice(&row[..=pipe]);
            output.push(b' ');
            output.extend_from_slice(count.trim_ascii_start());
        } else {
            output.extend_from_slice(row);
        }
    };
    for group in lines.chunk_by(|a, b| a.parent == b.parent) {
        let parent = group[0].parent;
        // Each child replaces the prefix with two extra spaces. Pay for the
        // directory heading only when the group gets shorter.
        if group.len() < 3 || parent.len().saturating_sub(2) * group.len() <= parent.len() + 3 {
            for line in group {
                write_line(b"", line.raw);
            }
            continue;
        }
        write_line(b"", parent);
        for line in group {
            write_line(b"  ", &line.raw[parent.len()..]);
        }
    }
}

// Keep summary, omission, binary and rename rows in their original order.
// A filename can contain a literal pipe, so split at the last one.
fn stat_line(raw: &[u8]) -> StatLine<'_> {
    let mut line = StatLine { raw, parent: b"" };
    if let Some(pipe) = raw.iter().rposition(|b| *b == b'|') {
        let path = &raw[..pipe];
        let changes = raw[pipe + 1..].trim_ascii_start();
        if changes.first().is_some_and(u8::is_ascii_digit)
            && !path.starts_with(b"\"")
            && find_subslice(path, b"=>").is_none()
            && let Some(slash) = path.iter().rposition(|b| *b == b'/')
        {
            line.parent = &path[..=slash];
        }
    }
    line
}

use super::diff::first_nonempty_line;
use super::{apply_diff, find_subslice};
