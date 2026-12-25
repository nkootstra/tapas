use crate::filters::{is_newline, starts_with_any};
use std::borrow::Cow;

pub(super) fn is_patch_header(line: &[u8]) -> bool {
    line.starts_with(b"diff --git ")
        || line.starts_with(b"diff --cc ")
        || line.starts_with(b"diff --combined ")
}

pub(super) fn apply_diff(input: &[u8]) -> Option<Vec<u8>> {
    let had_trailing_newline = input.ends_with(b"\n");
    let content = input.strip_suffix(b"\n").unwrap_or(input);
    let mut output = Vec::with_capacity(input.len());
    let mut first = true;
    let mut file_header;
    let mut paths = None;
    let mut remaining: Option<(usize, usize)> = None;

    // Git colors its headers too. In a patch without color, an escape code is
    // part of the file.
    let colored = content
        .split(is_newline)
        .find(|line| !line.is_empty())
        .is_some_and(|line| line.starts_with(b"\x1b"));

    for raw in content.split(is_newline) {
        let stripped = if colored {
            strip_ansi(raw)
        } else {
            Cow::Borrowed(raw)
        };
        let line = stripped.as_ref();
        if let Some((old, new)) = &mut remaining {
            match line.first() {
                Some(b' ') => {
                    *old = old.checked_sub(1)?;
                    *new = new.checked_sub(1)?;
                }
                Some(b'-') => *old = old.checked_sub(1)?,
                Some(b'+') => *new = new.checked_sub(1)?,
                // Git's localized missing-newline marker consumes neither side.
                Some(b'\\') if line.starts_with(b"\\ ") => {}
                _ if (*old, *new) != (0, 0) => return None,
                _ => remaining = None,
            }
        }
        let transformed = if line.starts_with(b"diff --git a/") {
            file_header = stripped;
            let rest = &file_header[b"diff --git a/".len()..];
            let split = rfind_subslice(rest, b" b/")?;
            let old = &rest[..split];
            // Unquoted paths can themselves contain the apparent separator.
            if find_subslice(old, b" b/").is_some() {
                return None;
            }
            let new = &rest[split + 3..];
            paths = Some((old, new));
            let mut value = b"d ".to_vec();
            value.extend_from_slice(old);
            if old != new {
                value.extend_from_slice(b" -> ");
                value.extend_from_slice(new);
            }
            Some(value)
        } else if is_patch_header(line) {
            // Neither custom prefixes nor multi-parent patches fit a two-file header.
            return None;
        } else if line.starts_with(b"@@ ") {
            let (header, counts) = compact_hunk_header(line)?;
            remaining = Some(counts);
            Some(header)
        } else if let Some(change) = line
            .strip_prefix(b"rename ")
            .or_else(|| line.strip_prefix(b"copy "))
        {
            // With --no-prefix, a/f and b/f can be the actual paths.
            let (old, new) = paths?;
            if change.strip_prefix(b"from ") != Some(old)
                && change.strip_prefix(b"to ") != Some(new)
            {
                return None;
            }
            // `old -> new` alone reads as a rename.
            line.starts_with(b"copy from ").then(|| b"copy".to_vec())
        } else if remaining.is_none() && is_diff_metadata(line) {
            None
        } else if line.starts_with(b"Binary files ") && line.ends_with(b" differ") {
            Some(b"B".to_vec())
        } else {
            Some(line.to_vec())
        };

        if let Some(line) = transformed {
            if !first {
                output.push(b'\n');
            }
            output.extend_from_slice(&line);
            first = false;
        }
    }

    if remaining.is_some_and(|counts| counts != (0, 0) || !had_trailing_newline) {
        return None;
    }
    if had_trailing_newline && !first {
        output.push(b'\n');
    }
    Some(output)
}

fn range_count(range: &[u8]) -> Option<usize> {
    let mut fields = range.split(|b| *b == b',');
    let start = fields.next()?;
    if start.is_empty() || !start.iter().all(u8::is_ascii_digit) {
        return None;
    }
    match fields.next() {
        None => Some(1),
        Some(count) if fields.next().is_none() && count.iter().all(u8::is_ascii_digit) => {
            std::str::from_utf8(count).ok()?.parse().ok()
        }
        _ => None,
    }
}

fn compact_hunk_header(line: &[u8]) -> Option<(Vec<u8>, (usize, usize))> {
    let after_open = line.strip_prefix(b"@@ -")?;
    let close = find_subslice(after_open, b" @@")?;
    let coords = &after_open[..close];
    let split = find_subslice(coords, b" +")?;
    let old = &coords[..split];
    let new = &coords[split + 2..];
    let counts = (range_count(old)?, range_count(new)?);
    let mut output = b"@".to_vec();
    output.extend_from_slice(old);
    output.push(b'|');
    output.extend_from_slice(new);
    output.extend_from_slice(&after_open[close + 3..]);
    Some((output, counts))
}

fn is_diff_metadata(line: &[u8]) -> bool {
    starts_with_any(
        line,
        &[
            b"index ".as_slice(),
            b"similarity index ",
            b"dissimilarity index ",
            b"--- a/",
            b"--- /dev/null",
            b"+++ b/",
            b"+++ /dev/null",
        ],
    )
}

pub(super) fn first_nonempty_line(input: &[u8]) -> Option<&[u8]> {
    input.split(is_newline).find(|line| !line.is_empty())
}
use super::{find_subslice, rfind_subslice, strip_ansi};
