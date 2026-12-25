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
/// below it. Errors stay where they are.
pub(super) fn group_warnings(
    input: &[u8],
    parse: for<'a> fn(&'a [u8]) -> Option<Warning<'a>>,
) -> Vec<u8> {
    // The files of each warning in order, each with its positions.
    let mut groups = HashMap::<&[u8], Vec<(&[u8], Vec<&[u8]>)>>::new();
    for line in input.split(is_newline) {
        if let Some(warning) = parse(line) {
            let files = groups.entry(warning.text).or_default();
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
    for line in input.split_inclusive(is_newline) {
        let Some(Warning {
            mark,
            separator,
            text,
            ..
        }) = parse(line)
        else {
            output.extend_from_slice(line);
            continue;
        };
        let Some(files) = groups.remove(text) else {
            continue;
        };
        output.extend_from_slice(mark);
        if let [(path, positions)] = files.as_slice() {
            output.extend_from_slice(path);
            output.extend_from_slice(&positions.concat());
            output.extend_from_slice(separator);
            append_line(&mut output, text);
            continue;
        }
        let folder = common_folder(&files);
        output.extend_from_slice(text);
        if folder > 0 {
            output.extend_from_slice(b" (in ");
            output.extend_from_slice(&files[0].0[..folder]);
            output.push(b')');
        }
        output.push(b'\n');
        for (path, positions) in &files {
            output.extend_from_slice(b"  ");
            output.extend_from_slice(&path[folder..]);
            append_line(&mut output, positions.concat().trim_ascii_end());
        }
    }
    output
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
        .map_or(0, |at| at + 1)
}
