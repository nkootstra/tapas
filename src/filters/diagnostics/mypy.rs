use super::{Findings, RecognizedStream, split_location};
use crate::filters::{find_subslice, is_newline, starts_with_any, strip_ansi_csi};

pub(super) fn classify_mypy(input: &[u8]) -> Option<RecognizedStream> {
    if input.is_empty() {
        return None;
    }

    let mut findings = Findings::default();
    let mut found_clean_summary = false;
    let mut in_diagnostic = false;
    let mut last_place = Vec::new();
    // The indented source line that `--pretty` prints under a finding.
    let mut source: Option<Vec<u8>> = None;
    for raw in input.split(is_newline) {
        let clean = strip_ansi_csi(raw);
        let line = clean.trim_ascii_end();
        if line.is_empty() {
            continue;
        }
        if let Some(code) = source.take() {
            if let Some(column) = marked_column(&code, line) {
                let Some((place, _)) = findings.last() else {
                    continue;
                };
                if place.contains(&b':') {
                    continue;
                }
                // Mypy prints a tab as eight spaces, so the column is not
                // certain behind eight of them. Shows the marked text instead.
                if code.starts_with(&[b' '; 12]) {
                    findings.note(&[b"    at ", &marked_text(&code, line)[..]].concat());
                } else {
                    place.push(b':');
                    place.extend_from_slice(column.to_string().as_bytes());
                }
                continue;
            }
            findings.note(&code);
        }
        if let Some((path, place, body)) = diagnostic(line) {
            // Notes explain the error above them.
            if in_diagnostic && body.starts_with(b"note:") && last_place == [path, place].concat() {
                findings.note(&[b"    ", body].concat());
            } else {
                findings.add(path, place, body);
            }
            last_place = [path, place].concat();
            in_diagnostic = true;
        } else if line.starts_with(b"mypy: error:") {
            findings.line(line);
            findings.found = true;
            in_diagnostic = false;
        } else if is_summary(line) {
            findings.line(line);
            found_clean_summary |= line.starts_with(b"Success: ");
            in_diagnostic = false;
        } else if !in_diagnostic {
            return None;
        } else if line.starts_with(b"    ") {
            source = Some(line.to_vec());
        } else {
            // `--pretty` wraps long messages.
            findings.note(line);
        }
    }
    if let Some(code) = source {
        findings.note(&code);
    }

    if findings.found {
        Some(RecognizedStream::Diagnostics(findings.finish()))
    } else if found_clean_summary {
        Some(RecognizedStream::Clean(findings.finish()))
    } else {
        None
    }
}

/// The column that a `^~~~` line marks. Mypy indents both lines by four spaces,
/// and starts a source line that it had to cut with `...`.
fn marked_column(source: &[u8], line: &[u8]) -> Option<usize> {
    let indent = line.iter().position(|byte| *byte != b' ')?;
    let marked = line[indent] == b'^' && line[indent + 1..].iter().all(|byte| *byte == b'~');
    (marked && indent >= 4 && !source.trim_ascii_start().starts_with(b"...")).then(|| indent - 3)
}

/// The part of the source line above `^~~~`, or everything from there on when
/// the line holds that text more than once.
fn marked_text(source: &[u8], line: &[u8]) -> Vec<u8> {
    let length = line.trim_ascii().len();
    let source = String::from_utf8_lossy(source);
    let rest: String = source.chars().skip(line.len() - length).collect();
    let marked: String = rest.chars().take(length).collect();
    let text = if source.matches(&marked).count() == 1 {
        marked
    } else {
        rest
    };
    text.into_bytes()
}

pub(super) fn diagnostic(line: &[u8]) -> Option<(&[u8], &[u8], &[u8])> {
    let (path, place, body) = split_location(line, false)?;
    let body = body.trim_ascii_start();
    starts_with_any(body, &[b"error:".as_slice(), b"note:", b"warning:"])
        .then_some((path, place, body))
}

fn is_summary(line: &[u8]) -> bool {
    line.starts_with(b"Found ")
        && (find_subslice(line, b" error").is_some() || find_subslice(line, b" errors").is_some())
        || line.starts_with(b"Success: ")
}
