use super::RecognizedStream;
use crate::filters::{append_line, find_subslice, strip_ansi};

const HEADER_RULE: &str = "━━━";

/// Accepts a stream holding nothing but Biome's report.
pub(super) fn classify_biome(input: &[u8]) -> Option<RecognizedStream> {
    // `biome ci` prints colors and links even when nobody watches.
    let input = strip_ansi(input);
    let mut diagnostics = false;
    let mut summary = false;
    let mut cut = false;
    let output = compact(std::str::from_utf8(&input).ok()?, |line| {
        // `tail` can start in the middle of a diagnostic, never after a summary.
        if line == Line::Indented && !diagnostics && !summary {
            cut = true;
            return true;
        }
        diagnostics |= line == Line::Diagnostic;
        summary |= line == Line::Summary;
        matches!(line, Line::Diagnostic | Line::Summary)
    })?;
    if cut && !diagnostics {
        None
    } else if diagnostics {
        Some(RecognizedStream::Diagnostics(output))
    } else {
        summary.then_some(RecognizedStream::Clean(output))
    }
}

pub(in crate::filters) fn has_biome_report(input: &[u8]) -> bool {
    find_subslice(input, HEADER_RULE.as_bytes()).is_some()
}

/// Shortens the diagnostics in the output of a script that ran Biome, and
/// keeps what the script's other commands printed.
pub(in crate::filters) fn compact_biome_diagnostics(input: &[u8]) -> Option<Vec<u8>> {
    let input = strip_ansi(input);
    compact(std::str::from_utf8(&input).ok()?, |_| true)
}

#[derive(Clone, Copy, PartialEq)]
enum Line {
    Diagnostic,
    Summary,
    Indented,
    Other,
}

/// Biome's default reporter prints each diagnostic as a header ending in a
/// rule of `━`, then an indented message, code frame, diff and hints. Keep the
/// header and its first message line; drop the frames. `accept` sees every
/// other kind of line and may refuse the whole text.
fn compact(text: &str, mut accept: impl FnMut(Line) -> bool) -> Option<Vec<u8>> {
    let mut output = Vec::with_capacity(text.len() / 4);
    let mut pending_header: Option<&str> = None;
    let mut in_diagnostic = false;
    for raw in text.split('\n') {
        // Biome indents the blank lines inside a diagnostic too.
        if raw.is_empty() {
            in_diagnostic &= pending_header.is_some();
            continue;
        }
        let line = raw.trim_end();
        if line.is_empty() {
            continue;
        }
        if let Some(header) = diagnostic_header(line) {
            flush_header(&mut output, pending_header.take(), None);
            pending_header = Some(header);
            in_diagnostic = true;
            if !accept(Line::Diagnostic) {
                return None;
            }
        } else if in_diagnostic && raw.starts_with(char::is_whitespace) {
            if let Some(header) = pending_header.take() {
                flush_header(&mut output, Some(header), Some(line.trim_start()));
            }
        } else {
            let kind = if is_summary(line) {
                Line::Summary
            } else if raw.starts_with(char::is_whitespace) {
                Line::Indented
            } else {
                Line::Other
            };
            if !accept(kind) {
                return None;
            }
            flush_header(&mut output, pending_header.take(), None);
            append_line(&mut output, line.as_bytes());
            in_diagnostic = false;
        }
    }
    flush_header(&mut output, pending_header, None);
    Some(output)
}

fn diagnostic_header(line: &str) -> Option<&str> {
    if line.starts_with(char::is_whitespace) {
        return None;
    }
    let header = line.trim_end_matches('━');
    let rule = &line[header.len()..];
    let header = header.trim_end();
    (rule.starts_with(HEADER_RULE) && !header.is_empty()).then_some(header)
}

fn flush_header(output: &mut Vec<u8>, header: Option<&str>, message: Option<&str>) {
    let Some(header) = header else {
        return;
    };
    output.extend_from_slice(header.as_bytes());
    if let Some(message) = message {
        output.push(b' ');
        output.extend_from_slice(message.as_bytes());
    }
    output.push(b'\n');
}

fn is_summary(line: &str) -> bool {
    [
        "Checked ",
        "Fixed ",
        "Formatted ",
        "Found ",
        "Skipped ",
        "Diagnostics not shown: ",
        "The number of diagnostics exceeds the limit",
    ]
    .iter()
    .any(|prefix| line.starts_with(prefix))
}
