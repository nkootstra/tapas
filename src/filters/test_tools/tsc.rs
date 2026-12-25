use super::{append_line, find_subslice, strip_ansi, svelte_check};
use crate::filters::is_newline;

pub(super) struct Diagnostic {
    pub(super) file: Vec<u8>,
    /// `line:column`
    pub(super) position: Vec<u8>,
    /// From the error code on, with the indented lines that explain it.
    pub(super) message: Vec<u8>,
}

pub(super) fn has_errors(input: &[u8]) -> bool {
    // `--pretty` colours the word and the code apart.
    [
        b"error TS".as_slice(),
        b"\x1b[90m TS",
        // `astro check`
        b" - error ts(",
        b" - warning ts(",
        b"\x1b[90m ts(",
    ]
    .iter()
    .any(|start| find_subslice(input, start).is_some())
        || svelte_check::has_report(input)
}

pub(super) fn matches_tsc(input: &[u8]) -> bool {
    has_errors(input)
        || find_subslice(input, b"Found 0 errors").is_some()
        || (find_subslice(input, b"Found ").is_some()
            && find_subslice(input, b" errors in ").is_some())
}

pub(super) fn apply_tsc(stdout: &[u8], stderr: &[u8]) -> Option<Vec<u8>> {
    let mut output = compact(stdout);
    output.extend_from_slice(&compact(stderr));
    if output.is_empty() {
        output.extend_from_slice(b"no type errors\n");
    }
    Some(output)
}

/// Names each file and each repeated message once. Only source excerpts and the
/// closing table of files are dropped; other lines stay where they were.
pub(super) fn compact(input: &[u8]) -> Vec<u8> {
    let lines: Vec<_> = input.split(is_newline).map(strip_ansi).collect();
    let mut output = Vec::with_capacity(input.len());
    let mut diagnostics: Vec<Diagnostic> = Vec::new();
    let mut in_table = false;
    let mut next = 0;
    let mut workspace = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if index < next {
            continue;
        }
        let line = line.trim_ascii_end();
        if let Some(folder) = svelte_check::workspace(line) {
            workspace = [folder, b"/"].concat();
            continue;
        }
        if !workspace.is_empty()
            && let Some((mut diagnostic, length)) = svelte_check::parse_block(&lines[index..])
        {
            if diagnostic.file.starts_with(&workspace) {
                diagnostic.file.drain(..workspace.len());
            }
            diagnostics.push(diagnostic);
            next = index + length;
            continue;
        }
        let line = svelte_check::totals(line).unwrap_or(line);
        if line.is_empty() || is_excerpt(line, lines.get(index + 1).map(AsRef::as_ref)) {
            continue;
        }
        if let Some(diagnostic) = parse(line).or_else(|| svelte_check::parse_row(line)) {
            diagnostics.push(diagnostic);
            continue;
        }
        if let Some(last) = diagnostics.last_mut()
            && line.starts_with(b"  ")
        {
            last.message.push(b'\n');
            last.message.extend_from_slice(line);
            continue;
        }
        emit(&diagnostics, &mut output);
        diagnostics.clear();
        in_table = line == b"Errors  Files" || in_table && line.starts_with(b" ");
        if !in_table {
            append_line(&mut output, line);
        }
    }
    emit(&diagnostics, &mut output);
    output
}

/// `12 const x = 1` above a line of `~`, and that line itself.
fn is_excerpt(line: &[u8], next: Option<&[u8]>) -> bool {
    let is_underline = |line: &[u8]| {
        let line = line.trim_ascii();
        !line.is_empty() && line.iter().all(|byte| *byte == b'~')
    };
    is_underline(line)
        || line.trim_ascii_start()[0].is_ascii_digit() && next.is_some_and(is_underline)
}

/// Reads `file(line,column): error TS1: text`, or `file:line:column - error
/// TS1: text` as `--pretty` prints it. `astro check` writes `ts(1)` for the code
/// and also has warnings.
fn parse(line: &[u8]) -> Option<Diagnostic> {
    let marker = [b"error TS".as_slice(), b"error ts(", b"warning ts("]
        .iter()
        .find_map(|start| find_subslice(line, start))?;
    let message = &line[marker..];
    let message = message.strip_prefix(b"error ").unwrap_or(message);
    let place = &line[..marker];
    let (file, position) = if let Some(place) = place.strip_suffix(b"): ") {
        let open = place.iter().rposition(|byte| *byte == b'(')?;
        (&place[..open], &place[open + 1..])
    } else {
        let place = place.strip_suffix(b" - ")?;
        let column = place.iter().rposition(|byte| *byte == b':')?;
        let row = place[..column].iter().rposition(|byte| *byte == b':')?;
        (&place[..row], &place[row + 1..])
    };
    let is_position = position
        .iter()
        .all(|byte| byte.is_ascii_digit() || matches!(byte, b',' | b':'));
    (is_position && !file.is_empty() && !file[0].is_ascii_whitespace()).then(|| Diagnostic {
        file: file.to_vec(),
        position: position
            .iter()
            .map(|byte| if *byte == b',' { b':' } else { *byte })
            .collect(),
        message: message.to_vec(),
    })
}

/// Repeated messages come first, each after all its places. The rest follow by
/// file.
pub(super) fn emit(diagnostics: &[Diagnostic], output: &mut Vec<u8>) {
    let mut by_message: Vec<_> = diagnostics.iter().enumerate().collect();
    by_message.sort_by_key(|(_, diagnostic)| &diagnostic.message);
    let (mut repeated, mut single): (Vec<_>, Vec<_>) = by_message
        .chunk_by(|(_, a), (_, b)| a.message == b.message)
        .partition(|same| same.len() > 1);
    repeated.sort_by_key(|same| same[0].0);
    single.sort_by_key(|same| same[0].0);

    for same in repeated {
        for (index, of_file) in same.chunk_by(|(_, a), (_, b)| a.file == b.file).enumerate() {
            if index > 0 {
                output.push(b'\n');
            }
            output.extend_from_slice(&of_file[0].1.file);
            for (index, (_, place)) in of_file.iter().enumerate() {
                output.extend_from_slice(if index == 0 { b":" } else { b", " });
                output.extend_from_slice(&place.position);
            }
        }
        output.push(b' ');
        append_line(output, &shorten_types(&same[0].1.message));
    }
    for of_file in single.chunk_by(|a, b| a[0].1.file == b[0].1.file) {
        output.extend_from_slice(&of_file[0][0].1.file);
        output.push(if of_file.len() > 1 { b'\n' } else { b':' });
        for same in of_file {
            output.extend_from_slice(&same[0].1.position);
            output.push(b' ');
            append_line(output, &shorten_types(&same[0].1.message));
        }
    }
}

/// Each line that explains an error repeats the types of the line above. Gives a
/// long type in full once, and only its start after that.
fn shorten_types(message: &[u8]) -> Vec<u8> {
    const START: usize = 30;
    let mut seen: Vec<&[u8]> = Vec::new();
    let mut output = Vec::with_capacity(message.len());
    for line in message.split_inclusive(is_newline) {
        for (index, part) in line.split(|byte| *byte == b'\'').enumerate() {
            if index > 0 {
                output.push(b'\'');
            }
            let is_long_type = index % 2 == 1 && part.len() > 2 * START;
            let start = &part[..part.len().min(START)];
            let mut same_start = seen.iter().filter(|seen| seen.starts_with(start));
            if is_long_type
                && start.is_ascii()
                && same_start.next() == Some(&part)
                && same_start.next().is_none()
            {
                output.extend_from_slice(start);
                output.extend_from_slice("…".as_bytes());
                continue;
            }
            if is_long_type && !seen.contains(&part) {
                seen.push(part);
            }
            output.extend_from_slice(part);
        }
    }
    output
}
