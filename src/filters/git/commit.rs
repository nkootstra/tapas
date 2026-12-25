use crate::filters::{is_newline, starts_with_any};

pub(super) fn matches_commit(input: &[u8]) -> bool {
    first_nonempty_line(input).is_some_and(is_commit_summary_header)
}

fn is_commit_summary_header(line: &[u8]) -> bool {
    let Some(line) = line.strip_prefix(b"[") else {
        return false;
    };
    let Some(bracket) = line.iter().position(|byte| *byte == b']') else {
        return false;
    };
    let inner = &line[..bracket];
    let Some(space) = inner.iter().rposition(|byte| *byte == b' ') else {
        return false;
    };
    let sha = &inner[space + 1..];
    sha.len() == 7 && sha.iter().all(u8::is_ascii_hexdigit)
}

pub(super) fn apply_commit(input: &[u8]) -> Vec<u8> {
    let mut lines = input.split(is_newline);
    let Some(header) = lines.find(|line| !line.is_empty()) else {
        return Vec::new();
    };
    let Some(bracket) = header.iter().position(|byte| *byte == b']') else {
        let mut output = header.to_vec();
        output.push(b'\n');
        return output;
    };
    let inner = &header[1..bracket];
    let Some(space) = inner.iter().rposition(|byte| *byte == b' ') else {
        return Vec::new();
    };
    let subject = header[bracket + 1..].trim_ascii_start();
    let mut output = Vec::with_capacity(input.len());
    output.extend_from_slice(b"c ");
    output.extend_from_slice(&inner[space + 1..]);
    output.push(b' ');
    output.extend_from_slice(&inner[..space]);
    output.push(b' ');
    output.extend_from_slice(subject);
    output.push(b'\n');

    for line in lines.filter(|line| !line.is_empty()) {
        write_commit_line(&mut output, line);
    }
    output
}

/// Writes one line of git's report below a commit or merge header. The summary
/// and the ordinary-file create and delete rows are shortened; every other line,
/// including renames and mode changes, stays.
pub(super) fn write_commit_line(output: &mut Vec<u8>, line: &[u8]) {
    let (sigil, path): (&[u8], &[u8]) =
        if let Some(path) = line.strip_prefix(b" create mode 100644 ") {
            (b"+ ", path)
        } else if let Some(path) = line.strip_prefix(b" delete mode 100644 ") {
            (b"- ", path)
        } else if is_summary(line) {
            write_summary(output, line);
            return;
        } else {
            (b"", line)
        };
    output.extend_from_slice(sigil);
    output.extend_from_slice(path);
    output.push(b'\n');
}

fn is_summary(line: &[u8]) -> bool {
    let Some(rest) = line.strip_prefix(b" ") else {
        return false;
    };
    let digits = rest.iter().take_while(|byte| byte.is_ascii_digit()).count();
    digits > 0 && starts_with_any(&rest[digits..], &[b" file changed", b" files changed"])
}

pub(super) fn write_summary(output: &mut Vec<u8>, line: &[u8]) {
    output.push(b'+');
    output.extend_from_slice(number_before_marker(line, b" insertion").unwrap_or(b"0"));
    output.extend_from_slice(b"/-");
    output.extend_from_slice(number_before_marker(line, b" deletion").unwrap_or(b"0"));
    output.extend_from_slice(b" files=");
    output.extend_from_slice(first_number(line).unwrap_or(b"0"));
    output.push(b'\n');
}

pub(super) fn first_number(input: &[u8]) -> Option<&[u8]> {
    let start = input.iter().position(u8::is_ascii_digit)?;
    let end = input[start..]
        .iter()
        .position(|byte| !byte.is_ascii_digit())
        .map_or(input.len(), |end| start + end);
    Some(&input[start..end])
}

fn number_before_marker<'a>(input: &'a [u8], marker: &[u8]) -> Option<&'a [u8]> {
    let mut end = find_subslice(input, marker)?;
    while end > 0 && input[end - 1] == b' ' {
        end -= 1;
    }
    let mut start = end;
    while start > 0 && input[start - 1].is_ascii_digit() {
        start -= 1;
    }
    (start < end).then_some(&input[start..end])
}
use super::diff::first_nonempty_line;
use super::find_subslice;
