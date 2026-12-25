use std::collections::HashMap;

use crate::filters::{append_line, is_newline};

/// A warning on one line that starts with its place.
pub(super) struct Warning<'a> {
    /// What comes before the path.
    pub mark: &'a [u8],
    pub path: &'a [u8],
    pub position: &'a [u8],
    /// Between the position and the text.
    pub separator: &'static [u8],
    pub text: &'a [u8],
}

/// Shows a warning that several lines have once, with the files and positions
/// below it. Indented lines after a warning belong to it. Errors stay where
/// they are.
pub(super) fn group_warnings(
    input: &[u8],
    parse: for<'a> fn(&'a [u8]) -> Option<Warning<'a>>,
) -> Vec<u8> {
    // The files of each warning in order, each with its positions.
    let mut groups = HashMap::<&[u8], Vec<(&[u8], Vec<&[u8]>)>>::new();
    for entry in entries(input) {
        if let Some((warning, text)) = parse_entry(entry, parse) {
            let files = groups.entry(text).or_default();
            match files.iter_mut().find(|(file, _)| *file == warning.path) {
                Some((_, positions)) => {
                    if !positions.contains(&warning.position) {
                        positions.push(warning.position);
                    }
                }
                None => files.push((warning.path, vec![warning.position])),
            }
        }
    }
    if groups.values().map(Vec::len).sum::<usize>() == 0 {
        return input.to_vec();
    }
    let mut output = Vec::with_capacity(input.len());
    for entry in entries(input) {
        let Some((warning, text)) = parse_entry(entry, parse) else {
            output.extend_from_slice(entry);
            continue;
        };
        let Some(files) = groups.remove(text) else {
            continue;
        };
        output.extend_from_slice(warning.mark);
        if let [(path, positions)] = files.as_slice() {
            output.extend_from_slice(path);
            output.extend_from_slice(&positions.concat());
            output.extend_from_slice(warning.separator);
            append_line(&mut output, text);
            continue;
        }
        let folder = common_folder(&files);
        output.extend_from_slice(warning.text);
        if folder > 0 {
            output.extend_from_slice(b" (in ");
            output.extend_from_slice(&files[0].0[..folder]);
            output.push(b')');
        }
        append_line(&mut output, &text[warning.text.len()..]);
        for (path, positions) in &files {
            output.extend_from_slice(b"  ");
            output.extend_from_slice(&path[folder..]);
            append_line(&mut output, positions.concat().trim_ascii_end());
        }
    }
    output
}

/// Each line with the indented lines below it.
fn entries(mut input: &[u8]) -> impl Iterator<Item = &[u8]> {
    std::iter::from_fn(move || {
        let mut end = 0;
        while end < input.len() && (end == 0 || input[end..].starts_with(b"  ")) {
            end += input[end..]
                .iter()
                .position(|byte| *byte == b'\n')
                .map_or(input.len() - end, |at| at + 1);
        }
        let (entry, rest) = input.split_at(end);
        input = rest;
        (end > 0).then_some(entry)
    })
}

/// The warning on the first line of an entry, and its text with the lines below.
fn parse_entry<'a>(
    entry: &'a [u8],
    parse: fn(&'a [u8]) -> Option<Warning<'a>>,
) -> Option<(Warning<'a>, &'a [u8])> {
    let line = entry.split(is_newline).next()?;
    let warning = parse(line)?;
    if entry[line.len()..].trim_ascii().is_empty() {
        let text = warning.text;
        return Some((warning, text));
    }
    let start = warning.text.as_ptr() as usize - entry.as_ptr() as usize;
    Some((warning, entry[start..].trim_ascii_end()))
}

/// The length of the folder that all files are in.
fn common_folder(files: &[(&[u8], Vec<&[u8]>)]) -> usize {
    let first = files[0].0;
    let same = files[1..]
        .iter()
        .map(|(path, _)| path.iter().zip(first).take_while(|(a, b)| a == b).count())
        .min()
        .unwrap_or(0);
    first[..same]
        .iter()
        .rposition(|byte| matches!(byte, b'/' | b'\\'))
        .map(|at| at + 1)
        // `./` tells nothing.
        .filter(|folder| *folder > 2)
        .unwrap_or(0)
}
