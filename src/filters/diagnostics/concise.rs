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

/// ` F401 text` or ` C0114: text`. Log lines can also start with two numbers.
fn starts_with_code(text: &[u8]) -> bool {
    let Some(text) = text.strip_prefix(b" ") else {
        return false;
    };
    let letters = text
        .iter()
        .take_while(|byte| byte.is_ascii_uppercase())
        .count();
    let digits = text[letters..]
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    letters > 0 && digits > 1 && matches!(text.get(letters + digits), Some(b' ' | b':'))
}

/// Groups the findings of linters such as flake8, which print nothing before or
/// after them, by file. Only touches lines that directly follow each other.
pub(in crate::filters) fn compact_runs(input: &[u8]) -> Option<Vec<u8>> {
    let lines: Vec<_> = input.split_inclusive(is_newline).collect();
    let is_finding = |raw: &&[u8]| {
        let line = strip_ansi_csi(raw);
        split_location(line.trim_ascii_end(), true)
            .is_some_and(|(_, _, text)| starts_with_code(text))
    };
    let mut output = Vec::with_capacity(input.len());
    for run in lines.chunk_by(|a, b| is_finding(a) == is_finding(b)) {
        let text = run.concat();
        match (run.len() > 2 && is_finding(&run[0]))
            .then(|| classify_concise(&text))
            .flatten()
        {
            Some(RecognizedStream::Diagnostics(report)) if report.len() < text.len() => {
                output.extend(report);
            }
            _ => output.extend(text),
        }
    }
    (output.len() < input.len()).then_some(output)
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
        } else if !header.is_empty()
            && line
                .trim_ascii_start()
                .strip_prefix(header)
                .is_some_and(|rest| rest.starts_with(b" - "))
        {
            // An error about the whole file has no place.
            findings.line(line.trim_ascii_start());
            in_finding = false;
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

/// Yamllint prints a path and indented rows, or `path:line:column: text`.
pub(super) fn classify_yamllint(input: &[u8]) -> Option<RecognizedStream> {
    let mut findings = Findings::default();
    let mut path = Vec::new();
    let mut has_rows = false;
    for raw in input.split(is_newline) {
        let clean = strip_ansi_csi(raw);
        let line = clean.trim_ascii_end();
        let Some(row) = line.strip_prefix(b"  ") else {
            if split_location(line, true).is_some() && !findings.found {
                return classify_concise(input);
            }
            if !has_rows && !path.is_empty() {
                findings.line(&path);
            }
            path = line.to_vec();
            has_rows = false;
            continue;
        };
        has_rows = true;
        let place = row.iter().position(|byte| *byte == b' ')?;
        let text = row[place..].trim_ascii_start();
        let level = text.iter().position(|byte| *byte == b' ')?;
        let is_place = row[..place]
            .iter()
            .all(|byte| byte.is_ascii_digit() || *byte == b':');
        if path.is_empty() || !is_place {
            return None;
        }
        let message = text[level..].trim_ascii_start();
        findings.add(
            &path,
            &row[..place],
            &[&text[..level], b" ", message].concat(),
        );
    }
    findings
        .found
        .then(|| RecognizedStream::Diagnostics(findings.finish()))
}

/// Markdownlint puts a space after the place, and has a column for some rules:
/// `README.md:3:81 error MD013/line-length Line length`.
pub(super) fn classify_markdownlint(input: &[u8]) -> Option<RecognizedStream> {
    let mut findings = Findings::default();
    for raw in input.split(is_newline) {
        let clean = strip_ansi_csi(raw);
        let line = clean.trim_ascii_end();
        let finding = line.iter().enumerate().find_map(|(index, byte)| {
            if *byte != b':' || index == 0 {
                return None;
            }
            let rest = &line[index + 1..];
            // Two numbers and a colon. The limit keeps odd long lines fast.
            let end = rest
                .iter()
                .take(24)
                .position(|byte| !byte.is_ascii_digit() && *byte != b':')?;
            (rest[0].is_ascii_digit() && rest[end] == b' ')
                .then(|| (&line[..index], &rest[..end], &rest[end + 1..]))
        });
        if let Some((path, place, text)) = finding {
            findings.add(path, place, text);
        } else if !line.is_empty() {
            findings.line(line);
        }
    }
    findings
        .found
        .then(|| RecognizedStream::Diagnostics(findings.finish()))
}

/// Ty prints a header, the place, and the source with labels under it. Keeps
/// the labels, which often hold the types, and drops the source.
pub(super) fn classify_ty(input: &[u8]) -> Option<RecognizedStream> {
    let mut findings = Findings::default();
    let mut header = Vec::new();
    // The line number of the last place, and of the last quoted line.
    let (mut place_row, mut source_row) = (Vec::new(), Vec::new());
    for raw in input.split(is_newline) {
        let clean = strip_ansi_csi(raw);
        let line = clean.trim_ascii_end();
        let text = line.trim_ascii_start();
        if let Some(target) = text.strip_prefix(b"--> ") {
            let place = [target, b":"].concat();
            let located = split_location(&place, true);
            place_row = located.map_or_else(Vec::new, |(_, place, _)| row(place).to_vec());
            if header.is_empty() {
                findings.append_to_note(target);
            } else {
                let (path, place, _) = located?;
                findings.add(path, place, &header);
                header.clear();
            }
            continue;
        }
        let is_header = starts_with_any(line, &[b"error[".as_slice(), b"warning[", b"info["]);
        if !header.is_empty() && !line.is_empty() {
            // This one has no place.
            findings.line(&header);
            header.clear();
        }
        if is_header {
            header = line.to_vec();
        } else if let Some(frame) = Frame::parse(line) {
            if !frame.row.is_empty() {
                source_row = frame.row.to_vec();
            } else if frame.label.is_empty() {
                // Only markers.
            } else if source_row == place_row {
                findings.note(&[b"    ", frame.label].concat());
            } else {
                findings.note(&[b"    line ", &source_row[..], b": ", frame.label].concat());
            }
        } else if let Some(edit) = suggested_edit(line) {
            findings.note(&[b"    ", edit].concat());
        } else if starts_with_any(line, &[b"info: ".as_slice(), b"help: "]) {
            findings.note(&[b"    ", line].concat());
        } else if split_location(line, true).is_some() && !findings.found {
            return classify_concise(input);
        } else if text == b"..." {
            // Source left out between two quoted lines.
        } else if !line.is_empty() {
            findings.line(line);
        }
    }
    if !header.is_empty() {
        findings.line(&header);
    }
    findings
        .found
        .then(|| RecognizedStream::Diagnostics(findings.finish()))
}

/// The line number in `12:7`.
fn row(place: &[u8]) -> &[u8] {
    place.split(|byte| *byte == b':').next().unwrap_or(place)
}

/// `- old` or `+ new` from a line such as `12 + new`.
fn suggested_edit(line: &[u8]) -> Option<&[u8]> {
    let line = line.trim_ascii_start();
    let digits = line.iter().take_while(|byte| byte.is_ascii_digit()).count();
    let edit = line[digits..].trim_ascii_start();
    // The line that is added or removed can be empty.
    (matches!(edit, b"-" | b"+") || starts_with_any(edit, &[b"- ".as_slice(), b"+ "]))
        .then_some(edit)
}

/// Clang and gcc print `path:line:column: error: text` with the source below
/// it. Every other line stays as it is, since `make` prints them too.
pub(super) fn classify_compiler(input: &[u8]) -> Option<RecognizedStream> {
    let mut findings = Findings::default();
    // The file of the error or warning that notes and labels belong to.
    let mut current = None;
    // Where the `|` of the quoted source stands. Test output can look the same.
    let mut gutter = None;
    for raw in input.strip_suffix(b"\n").unwrap_or(input).split(is_newline) {
        let clean = strip_ansi_csi(raw);
        let line = clean.trim_ascii_end();
        if let Some((path, place, text)) = split_location(line, true)
            && starts_with_any(
                text,
                &[
                    b" error: ".as_slice(),
                    b" warning: ",
                    b" note: ",
                    b" fatal error: ",
                ],
            )
        {
            gutter = None;
            match &current {
                Some(current) if text.starts_with(b" note: ") => {
                    let path = if current == path { &b""[..] } else { path };
                    let separator = if path.is_empty() { &b""[..] } else { b":" };
                    findings.note(&[b"    ", path, separator, place, text].concat());
                }
                _ => {
                    findings.add(path, place, &text[1..]);
                    current = Some(path.to_vec());
                }
            }
        } else if current.is_some()
            && let Some(frame) = Frame::parse(line)
            && *gutter.get_or_insert(frame.gutter) == frame.gutter
        {
            if !frame.label.is_empty() {
                findings.note(&[b"    | ", frame.label].concat());
            }
        } else {
            findings.line(&clean);
            current = None;
        }
    }
    findings
        .found
        .then(|| RecognizedStream::Diagnostics(findings.finish()))
}

/// A line of quoted source: `12 | code`, or `   |  ^^^ Expected int` below it.
struct Frame<'a> {
    /// The line number. Lines with markers have none.
    row: &'a [u8],
    /// The column of the `|`.
    gutter: usize,
    /// The words behind the markers.
    label: &'a [u8],
}

impl<'a> Frame<'a> {
    fn parse(line: &'a [u8]) -> Option<Self> {
        let gutter = line
            .iter()
            .position(|byte| !byte.is_ascii_digit() && *byte != b' ')
            .filter(|gutter| line[*gutter] == b'|')?;
        let row = line[..gutter].trim_ascii();
        if !row.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let mut label = &b""[..];
        if row.is_empty() {
            label = line[gutter + 1..].trim_ascii_start();
            // A suggested `->` is no marker.
            while !label.is_empty() {
                let end = label.iter().position(|byte| *byte == b' ');
                let word = &label[..end.unwrap_or(label.len())];
                if !word.iter().all(|byte| b"|/_^~-".contains(byte)) {
                    break;
                }
                label = label[word.len()..].trim_ascii_start();
            }
        }
        Some(Self { row, gutter, label })
    }
}
