use crate::filters::is_newline;

fn rg_pattern_separator(line: &[u8]) -> Option<usize> {
    if line.is_empty() || matches!(line[0], b'{' | b' ' | b'\t') {
        return None;
    }
    line_number_after(line, 1)
}

/// The first `:digits:` at or after `index`.
fn line_number_after(line: &[u8], mut index: usize) -> Option<usize> {
    while index < line.len() {
        if line[index] != b':' {
            index += 1;
            continue;
        }
        let mut digit = index + 1;
        if !line.get(digit).is_some_and(u8::is_ascii_digit) {
            index += 1;
            continue;
        }
        while line.get(digit).is_some_and(u8::is_ascii_digit) {
            digit += 1;
        }
        if line.get(digit) == Some(&b':') {
            return Some(index);
        }
        index += 1;
    }
    None
}

pub(super) fn rg_is_file_mode(argv: &[&[u8]]) -> bool {
    argv.iter()
        .any(|argument| matches!(*argument, b"--files" | b"-l" | b"--files-with-matches"))
}

pub(super) fn matches_rg_files(input: &[u8]) -> bool {
    if input.is_empty() {
        return false;
    }
    let first = input.split(is_newline).next().unwrap_or_default();
    if first.is_empty() || matches!(first[0], b' ' | b'\t' | 0..=0x1f) {
        return false;
    }
    !first.iter().enumerate().any(|(index, byte)| {
        *byte == b':' && index > 0 && first.get(index + 1).is_some_and(u8::is_ascii_digit)
    })
}

pub(super) fn apply_rg_files(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let mut previous_line: &[u8] = b"";
    let mut previous_dir_len = 0;
    let mut index = 0;
    while index < input.len() {
        let end = input[index..]
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(input.len(), |relative| index + relative);
        let line = &input[index..end];
        if line.starts_with(b":") {
            output.push(b':');
            output.extend_from_slice(line);
        } else if previous_dir_len > 0
            && line.len() > previous_dir_len
            && line.starts_with(&previous_line[..previous_dir_len])
            && line[previous_dir_len] != b':'
        {
            output.push(b':');
            output.extend_from_slice(&line[previous_dir_len..]);
        } else {
            output.extend_from_slice(line);
        }
        previous_line = line;
        previous_dir_len = line
            .iter()
            .rposition(|byte| *byte == b'/')
            .map_or(0, |separator| separator + 1);
        if end < input.len() {
            output.push(b'\n');
            index = end + 1;
        } else {
            break;
        }
    }
    output
}

// A single file needs an explicit filename flag. Otherwise a matching
// prefix could be part of the text, even when it names the file.
pub(super) fn plain_files(argv: &[&[u8]], input: &[u8]) -> Option<super::StreamFilterDecision> {
    if input.len() <= crate::filters::generic::THRESHOLD_BYTES
        || std::env::var_os("RIPGREP_CONFIG_PATH").is_some_and(|p| !p.is_empty())
    {
        return None;
    }
    let mut with_filename = false;
    let mut args = &argv[1..];
    while let Some((&arg, rest)) = args.split_first() {
        match arg {
            b"--" => {
                args = rest;
                break;
            }
            b"-H" | b"--with-filename" => with_filename = true,
            b"-F" | b"-i" => {}
            [b'-', b'j', n @ ..] if !n.is_empty() && n.iter().all(u8::is_ascii_digit) => {}
            _ if arg.starts_with(b"-") => return None,
            _ => break,
        }
        args = rest;
    }
    let files = args.get(1..)?;
    if files.is_empty()
        || (files.len() == 1 && !with_filename)
        || files
            .iter()
            .any(|file| file.starts_with(b"-") || file.contains(&b':'))
        || input
            .split_inclusive(|b| *b == b'\n')
            .nth(super::MIN_SEARCH_LINES - 1)
            .is_none()
        || std::str::from_utf8(input).is_err()
    {
        return None;
    }
    let mut paths = files.to_vec();
    paths.sort_unstable();
    super::explicit_paths(input, &paths)
}

// A match like ERROR:2:event is indistinguishable from path:line:text
// without an explicit request for line numbers.
pub(super) fn numbered_matches(argv: &[&[u8]]) -> bool {
    let mut numbered = false;
    for &arg in &argv[1..] {
        match arg {
            b"--line-number" => numbered = true,
            b"--no-line-number" | b"--no-filename" | b"--heading" => return false,
            _ if !arg.starts_with(b"-") => continue,
            _ if !arg.starts_with(b"--") && arg[1..].iter().all(|c| b"niHFsSwxv".contains(c)) => {
                numbered |= arg.contains(&b'n');
            }
            [b'-', b'j' | b'A' | b'B' | b'C' | b'm', n @ ..]
                if !n.is_empty() && n.iter().all(u8::is_ascii_digit) => {}
            // An unknown option may consume the next argument (e.g. -e -n).
            _ if !numbered => return false,
            // Even -- can be a pattern operand, so keep checking for overrides.
            _ if !arg.starts_with(b"--") && (arg.contains(&b'N') || arg.contains(&b'I')) => {
                return false;
            }
            _ => {}
        }
    }
    numbered
}

pub(super) fn matches_rg_pattern(input: &[u8]) -> bool {
    input
        .split(is_newline)
        .find(|line| !line.is_empty())
        .and_then(rg_pattern_separator)
        .is_some()
}

pub(super) fn apply_rg_pattern(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let mut previous_path: Option<&[u8]> = None;
    let mut index = 0;
    while index < input.len() {
        let end = input[index..]
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(input.len(), |relative| index + relative);
        let line = &input[index..end];
        // A second `:digits:` leaves two places where the path could end, as in
        // `app-10:30:15.log:2:text`, so keep that line whole.
        if let Some(separator) = rg_pattern_separator(line)
            .filter(|separator| line_number_after(line, separator + 1).is_none())
        {
            let path = &line[..separator];
            if previous_path == Some(path) {
                output.extend_from_slice(&line[separator..]);
            } else {
                output.extend_from_slice(line);
                previous_path = Some(path);
            }
        } else {
            output.extend_from_slice(line);
            previous_path = None;
        }
        if end < input.len() {
            output.push(b'\n');
            index = end + 1;
        } else {
            break;
        }
    }
    output
}
