use super::{Findings, RecognizedStream, split_location};
use crate::filters::is_newline;
use crate::filters::{find_subslice, strip_ansi_csi};

pub(super) fn classify_rubocop(input: &[u8]) -> Option<RecognizedStream> {
    if input.is_empty() {
        return None;
    }

    let mut findings = Findings::default();
    let mut found_summary = false;
    let mut in_diagnostic = false;
    for raw in input.split(is_newline) {
        let clean = strip_ansi_csi(raw);
        let line = clean.trim_ascii_end();
        if let Some((path, place, body)) = offense(line) {
            findings.add(path, place, body);
            in_diagnostic = true;
        } else if is_summary(line) {
            findings.line(line);
            found_summary = true;
            in_diagnostic = false;
        } else if in_diagnostic && !line.is_empty() {
            findings.source_or_note(line);
        } else if line.is_empty() {
            in_diagnostic = false;
        } else if !is_progress(line) {
            // A warning, or a cop that crashed.
            findings.line(line);
        }
    }

    let found_diagnostic = findings.found;
    let output = findings.finish();
    if found_diagnostic && found_summary {
        Some(RecognizedStream::Diagnostics(output))
    } else if found_summary && is_clean_summary(&output) {
        Some(RecognizedStream::Clean(output))
    } else {
        None
    }
}

/// Replaces the list of cops that are new in this version of RuboCop and have no
/// setting yet with their number. The advice around the list stays.
pub(in crate::filters) fn count_new_cops(input: &[u8]) -> Option<Vec<u8>> {
    let start = find_subslice(input, b"cops were added to RuboCop, but are not configured")?;
    let mut output = input[..start].to_vec();
    let mut lines = input[start..].split_inclusive(is_newline).peekable();
    let mut cops = 0;
    while let Some(line) = lines.next() {
        let is_cop = find_subslice(line, b": # new in ").is_some()
            && lines
                .next_if(|next| next.trim_ascii() == b"Enabled: true")
                .is_some();
        if is_cop {
            cops += 1;
            continue;
        }
        if cops > 0 {
            output.extend(format!("(tapas: omitted the names of {cops} new cops)\n").bytes());
            cops = 0;
        }
        output.extend_from_slice(line);
    }
    // Cut off inside the list.
    (cops == 0 && output.len() < input.len()).then_some(output)
}

fn offense(line: &[u8]) -> Option<(&[u8], &[u8], &[u8])> {
    let (path, place, rest) = split_location(line, true)?;
    let rest = rest.trim_ascii_start();
    let offense = rest.get(1..3) == Some(b": ")
        && rest[0].is_ascii_uppercase()
        && find_subslice(rest, b"/").is_some()
        && find_subslice(rest, b": ").is_some();
    offense.then_some((path, place, rest))
}

/// `Inspecting 3 files`, `.CW` and `Offenses:`.
fn is_progress(line: &[u8]) -> bool {
    line.starts_with(b"Inspecting ")
        || line == b"Offenses:"
        || line.iter().all(|byte| b".RCWEF".contains(byte))
}

fn is_summary(line: &[u8]) -> bool {
    find_subslice(line, b" inspected,").is_some()
        && (find_subslice(line, b" offense detected").is_some()
            || find_subslice(line, b" offenses detected").is_some()
            || find_subslice(line, b"no offenses detected").is_some())
}

fn is_clean_summary(output: &[u8]) -> bool {
    find_subslice(output, b"no offenses detected").is_some()
}
