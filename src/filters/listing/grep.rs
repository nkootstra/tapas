use std::collections::BTreeMap;

use super::{EvidenceClass, StreamFilterDecision, StreamFilterOutput};

enum Format {
    Plain,
    Numbered,
}

struct Search<'a> {
    format: Format,
    single_target: Option<&'a [u8]>,
    with_filename: bool,
}

fn route<'a>(argv: &[&'a [u8]]) -> Option<Search<'a>> {
    let mut with_filename = false;
    let mut format = Format::Plain;
    let mut target = None;
    let mut positionals = 0usize;
    let mut after_terminator = false;
    for argument in argv.get(1..).unwrap_or_default() {
        if !after_terminator && *argument == b"--" {
            after_terminator = true;
        } else if !after_terminator && argument.starts_with(b"--") {
            if *argument == b"--line-number" {
                format = Format::Numbered;
            } else if *argument == b"--with-filename" {
                with_filename = true;
            } else if !matches!(
                *argument,
                b"--extended-regexp"
                    | b"--fixed-strings"
                    | b"--basic-regexp"
                    | b"--ignore-case"
                    | b"--word-regexp"
                    | b"--line-regexp"
                    | b"--invert-match"
            ) {
                return None;
            }
        } else if !after_terminator && argument.starts_with(b"-") && argument.len() > 1 {
            with_filename |= argument.contains(&b'H');
            if argument.contains(&b'n') {
                format = Format::Numbered;
            }
            if !argument[1..].iter().all(|flag| b"EFGinvwHx".contains(flag)) {
                return None;
            }
        } else {
            // The compact output format also uses ':' between the filename and
            // match. Without escaping, a target containing ':' is ambiguous.
            // Keep such invocations byte-exact instead of guessing the path.
            if positionals > 0 && argument.contains(&b':') {
                return None;
            }
            target = Some(*argument);
            positionals += 1;
        }
    }
    (positionals >= 2).then_some(Search {
        format,
        single_target: target.filter(|_| positionals == 2),
        with_filename,
    })
}

/// Below this many matching lines a search is returned unchanged:
/// it is cheap to read, and agents often want every hit.
const MIN_COMPACT_LINES: usize = 200;
/// Matches kept per file once the search is large enough to compact.
const KEEP_PER_FILE: usize = 10;

fn starts_with_line_number(field: &[u8]) -> bool {
    field
        .iter()
        .position(|byte| *byte == b':')
        .is_some_and(|end| end > 0 && field[..end].iter().all(u8::is_ascii_digit))
}

// Keep every hit when grouping is unavailable. Generic filtering can
// collapse whitespace in both the filename and the matched text.
fn ungrouped(input: &[u8], format: Format) -> Option<StreamFilterDecision> {
    if matches!(format, Format::Plain) {
        return None;
    }
    for line in input
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
    {
        let Some(colon) = line.iter().position(|byte| *byte == b':') else {
            return Some(StreamFilterDecision::Passthrough);
        };
        if colon == 0 || !starts_with_line_number(&line[colon + 1..]) {
            return Some(StreamFilterDecision::Passthrough);
        }
    }
    Some(StreamFilterDecision::Applied(StreamFilterOutput::new(
        super::apply_rg_pattern(input),
        Vec::new(),
        EvidenceClass::FactComplete,
    )))
}

// Keep the first filename and the colon on every subsequent match. Check
// the actual operand so a numeric or colon-rich payload stays opaque.
fn explicit_path(input: &[u8], path: &[u8]) -> Option<StreamFilterDecision> {
    use crate::filters::generic;
    if path.is_empty()
        || !generic::matches(input)
        || input
            .iter()
            .any(|b| b.is_ascii_control() && !matches!(b, b'\n' | b'\t'))
    {
        return None;
    }
    let lines = input.split_inclusive(|b| *b == b'\n');
    let mut size = path.len();
    for line in lines.clone() {
        let hit = line.strip_prefix(path)?;
        if !hit.starts_with(b":") {
            return None;
        }
        size += hit.len();
    }
    // A run count can be much smaller. Reuse it when it wins and free
    // the generic buffer before allocating the exact display otherwise.
    let mut result = generic::apply_matched(input).ok()?;
    if size <= result.bytes.len() {
        drop(result);
        let mut bytes = Vec::with_capacity(size);
        bytes.extend_from_slice(path);
        for line in lines {
            bytes.extend_from_slice(&line[path.len()..]);
        }
        result = crate::filters::FilterOutput::new(bytes, EvidenceClass::FactComplete);
    }
    Some(StreamFilterDecision::Applied(StreamFilterOutput::new(
        result.bytes,
        Vec::new(),
        result.evidence,
    )))
}

pub(super) fn compact(argv: &[&[u8]], input: &[u8]) -> Option<StreamFilterDecision> {
    let Search {
        format,
        single_target,
        with_filename,
    } = route(argv)?;
    if let Some(path) = single_target {
        // Blank hits count too when grep prints no filename prefix.
        if input
            .split_inclusive(|byte| *byte == b'\n')
            .nth(MIN_COMPACT_LINES - 1)
            .is_none()
        {
            return Some(StreamFilterDecision::Passthrough);
        }
        if with_filename && matches!(format, Format::Plain) {
            return explicit_path(input, path);
        }
        // Never infer a filename from the contents of a single file.
        if matches!(format, Format::Numbered) && !with_filename {
            return Some(StreamFilterDecision::Passthrough);
        }
        return ungrouped(input, format);
    }
    let lines = input
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty());
    // Own moderate searches before generic filtering can merge distinct hits.
    if lines.clone().nth(MIN_COMPACT_LINES - 1).is_none() {
        return Some(StreamFilterDecision::Passthrough);
    }
    let mut groups: BTreeMap<&[u8], (usize, Vec<&[u8]>)> = BTreeMap::new();
    for line in lines {
        let Some(colon) = line.iter().position(|byte| *byte == b':') else {
            return ungrouped(input, format);
        };
        let path = &line[..colon];
        if path.is_empty() || path.iter().any(|byte| byte.is_ascii_whitespace()) {
            return ungrouped(input, format);
        }
        let (count, first) = groups.entry(path).or_default();
        *count += 1;
        if first.len() < KEEP_PER_FILE {
            first.push(line);
        }
    }
    if groups.len() < 2 {
        return ungrouped(input, format);
    }
    let mut output = Vec::new();
    let mut elided_bytes = 0;
    for (path, (count, first)) in groups {
        for (index, line) in first.into_iter().enumerate() {
            let hit = if index > 0
                && (matches!(format, Format::Plain)
                    || starts_with_line_number(&line[path.len() + 1..]))
            {
                elided_bytes += path.len();
                &line[path.len()..]
            } else {
                line
            };
            output.extend_from_slice(hit);
            output.push(b'\n');
        }
        if count > KEEP_PER_FILE {
            output.extend_from_slice(path);
            output.extend_from_slice(b": ... ");
            output.extend_from_slice((count - KEEP_PER_FILE).to_string().as_bytes());
            output.extend_from_slice(b" more matches\n");
        }
    }
    // Only omit hits if grouping with full paths already saves bytes.
    if output.len() + elided_bytes >= input.len() {
        return Some(StreamFilterDecision::Passthrough);
    }
    Some(StreamFilterDecision::Applied(StreamFilterOutput::new(
        output,
        Vec::new(),
        EvidenceClass::PotentiallyLossy,
    )))
}
