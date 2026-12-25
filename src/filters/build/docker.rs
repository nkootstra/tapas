use crate::filters::is_newline;
use std::collections::HashSet;

use super::{append_line, contains_ignore_ascii_case};

pub(super) fn route(command: &[u8], argv: &[&[u8]]) -> bool {
    command == b"docker"
        && (argv.get(1) == Some(&b"build".as_slice())
            || argv.get(1) == Some(&b"buildx".as_slice())
                && argv.get(2) == Some(&b"build".as_slice())
            || argv.get(1) == Some(&b"compose".as_slice())
                && argv.get(2) == Some(&b"build".as_slice()))
        || command == b"docker-compose" && argv.get(1) == Some(&b"build".as_slice())
}

pub(super) fn pull_route(command: &[u8], argv: &[&[u8]]) -> bool {
    command == b"docker"
        && (argv.get(1) == Some(&b"pull".as_slice())
            || argv.get(1) == Some(&b"image".as_slice())
                && argv.get(2) == Some(&b"pull".as_slice()))
}

/// Drops the progress of each layer: `4bcff63911fc: Pull complete`.
pub(super) fn compact_pull(input: &[u8]) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    for line in input.split(is_newline) {
        let layer = line.len() > 14
            && line[..12].iter().all(u8::is_ascii_hexdigit)
            && line[12..].starts_with(b": ");
        if !layer && !line.is_empty() {
            append_line(&mut output, line);
        }
    }
    (!output.is_empty()).then_some(output)
}

/// Counts the finished steps and keeps the images, warnings and audit results.
pub(super) fn compact(input: &[u8]) -> Option<Vec<u8>> {
    let mut completed = HashSet::new();
    let mut kept = Vec::new();
    for line in input.split(is_newline) {
        if !line.starts_with(b"#") {
            if !line.is_empty() {
                return None;
            }
            continue;
        }
        let id_end = line.iter().position(|byte| byte.is_ascii_whitespace())?;
        let id = &line[..id_end];
        let text = line[id_end..].trim_ascii();
        if text == b"DONE" || text.starts_with(b"DONE ") {
            completed.insert(id);
        } else if let Some(name) = text.strip_prefix(b"naming to ") {
            kept.extend_from_slice(b"image: ");
            append_line(&mut kept, name.strip_suffix(b" done").unwrap_or(name));
        } else if text.starts_with(b"writing image ")
            || [&b"warn"[..], b"error", b"deprecated", b"vulnerab", b"fail"]
                .iter()
                .any(|word| contains_ignore_ascii_case(text, word))
        {
            // `4.211 npm warn deprecated ...`: the seconds since the step started.
            let output = text.splitn(2, |byte| *byte == b' ').collect::<Vec<_>>();
            append_line(
                &mut kept,
                match output[..] {
                    [seconds, rest] if is_seconds(seconds) => rest,
                    _ => text,
                },
            );
        }
    }
    if completed.is_empty() {
        return None;
    }
    let mut output = format!("BuildKit: {} steps completed\n", completed.len()).into_bytes();
    output.extend_from_slice(&kept);
    Some(output)
}

fn is_seconds(text: &[u8]) -> bool {
    text.contains(&b'.')
        && text
            .iter()
            .all(|byte| byte.is_ascii_digit() || *byte == b'.')
}
