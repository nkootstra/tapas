use super::{Findings, RecognizedStream, split_location};
use crate::filters::{is_newline, starts_with_any, strip_ansi_csi};

/// flake8, pylint, oxlint's agent format and `shellcheck -f gcc`:
/// `path:line:column: text`.
pub(super) fn classify_concise(input: &[u8]) -> Option<RecognizedStream> {
    let mut findings = Findings::default();
    let mut in_finding = false;
    for raw in input.split(is_newline) {
        let clean = strip_ansi_csi(raw);
        let line = clean.trim_ascii_end();
        if let Some((path, place, text)) = split_location(line, true)
            && let Some(text) = text.strip_prefix(b" ")
        {
            findings.add(path, place, text);
            in_finding = true;
        } else if line.is_empty() || line.len() > 40 && line.iter().all(|byte| *byte == b'-') {
            in_finding = false;
        } else if line.starts_with(b"************* Module ") {
            // Pylint names the module of the paths that follow.
        } else if in_finding {
            findings.source_or_note(line);
        } else if findings.found {
            findings.line(line);
        } else {
            return None;
        }
    }
    findings
        .found
        .then(|| RecognizedStream::Diagnostics(findings.finish()))
}

/// Pyright prints each path above its findings and again on every finding:
/// `  /repo/app.py:7:12 - error: text`.
pub(super) fn classify_pyright(input: &[u8]) -> Option<RecognizedStream> {
    let mut findings = Findings::default();
    let mut header = &b""[..];
    let mut in_finding = false;
    let mut lines = input.split(is_newline).peekable();
    while let Some(line) = lines.next() {
        let finding = |line: &[u8], path: &[u8]| {
            let rest = line.strip_prefix(b"  ")?.strip_prefix(path)?;
            let rest = rest.strip_prefix(b":")?;
            let end = rest.windows(3).position(|window| window == b" - ")?;
            Some((rest[..end].to_vec(), rest[end + 3..].to_vec()))
        };
        if let Some((place, text)) = finding(line, header) {
            findings.add(header, &place, &text);
            in_finding = true;
        } else if lines
            .peek()
            .is_some_and(|next| finding(next, line).is_some())
        {
            header = line;
            in_finding = false;
        } else if in_finding && starts_with_any(line, &[b"  ".as_slice(), "\u{a0}".as_bytes()]) {
            findings.note(line);
        } else if !line.trim_ascii().is_empty() {
            findings.line(line);
            in_finding = false;
        }
    }
    findings
        .found
        .then(|| RecognizedStream::Diagnostics(findings.finish()))
}

/// Shellcheck quotes the source, marks each finding under it, suggests a new
/// line and links to its wiki. Keeps the place, code, severity and text.
pub(super) fn classify_shellcheck(input: &[u8]) -> Option<RecognizedStream> {
    let mut findings = Findings::default();
    let mut lines = input.split(is_newline);
    let (mut path, mut row, mut source) = (Vec::new(), Vec::new(), Vec::new());
    while let Some(raw) = lines.next() {
        let clean = strip_ansi_csi(raw);
        let line = clean.trim_ascii_end();
        let indent = line.len() - line.trim_ascii_start().len();
        let marked = &line[indent..];
        if let Some(place) = line
            .strip_prefix(b"In ")
            .and_then(|place| place.strip_suffix(b":"))
        {
            let split = place.windows(6).rposition(|window| window == b" line ")?;
            path = place[..split].to_vec();
            row = place[split + 6..].to_vec();
            source = strip_ansi_csi(lines.next()?).into_owned();
        } else if marked.starts_with(b"^") && !path.is_empty() {
            let text = marked.iter().position(|byte| *byte == b' ')?;
            if !marked[text + 1..].starts_with(b"SC") {
                return None;
            }
            let place = [
                &row[..],
                b":",
                column(&source, indent).to_string().as_bytes(),
            ]
            .concat();
            findings.add(&path, &place, &marked[text + 1..]);
        } else if line == b"Did you mean:" {
            lines.by_ref().find(|line| line.trim_ascii().is_empty());
        } else if line == b"For more information:" {
            lines.by_ref().find(|line| !line.starts_with(b"  https://"));
        } else if !line.is_empty() {
            return None;
        }
    }
    findings
        .found
        .then(|| RecognizedStream::Diagnostics(findings.finish()))
}

/// The column of the character that is printed after `width` cells, with tabs
/// that end at every eighth cell.
fn column(source: &[u8], width: usize) -> usize {
    let (mut cells, mut column) = (0, 1);
    for byte in source {
        if cells >= width {
            break;
        }
        if byte & 0xc0 != 0x80 {
            cells = if *byte == b'\t' {
                cells / 8 * 8 + 8
            } else {
                cells + 1
            };
            column += 1;
        }
    }
    column + width.saturating_sub(cells)
}
