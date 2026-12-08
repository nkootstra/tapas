use super::RecognizedStream;
use crate::filters::append_line;

const HEADER_RULE: &str = "━━━";

/// Biome's default reporter prints each diagnostic as a header ending in a
/// rule of `━`, then an indented message, code frame, diff and hints. Keep the
/// header and its first message line; drop the frames. Any unindented line
/// that is neither a header nor a summary makes the stream unrecognized.
pub(super) fn classify_biome(input: &[u8]) -> Option<RecognizedStream> {
    let text = std::str::from_utf8(input).ok()?;
    if text.is_empty() {
        return None;
    }

    let mut output = Vec::with_capacity(input.len() / 4);
    let mut pending_header: Option<&str> = None;
    let mut in_diagnostic = false;
    let mut found_diagnostic = false;
    let mut found_summary = false;
    for raw in text.split('\n') {
        let line = raw.trim_end();
        if line.is_empty() {
            continue;
        }
        if let Some(header) = diagnostic_header(line) {
            flush_header(&mut output, pending_header.take(), None);
            pending_header = Some(header);
            in_diagnostic = true;
            found_diagnostic = true;
        } else if raw.starts_with(char::is_whitespace) {
            if !in_diagnostic {
                return None;
            }
            if let Some(header) = pending_header.take() {
                flush_header(&mut output, Some(header), Some(line.trim_start()));
            }
        } else if is_summary(line) {
            flush_header(&mut output, pending_header.take(), None);
            append_line(&mut output, line.as_bytes());
            in_diagnostic = false;
            found_summary = true;
        } else {
            return None;
        }
    }
    flush_header(&mut output, pending_header, None);

    if found_diagnostic {
        Some(RecognizedStream::Diagnostics(output))
    } else if found_summary {
        Some(RecognizedStream::Clean(output))
    } else {
        None
    }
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
