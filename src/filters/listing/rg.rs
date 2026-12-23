use crate::filters::{is_newline, memchr, starts_with_any};

fn rg_pattern_separator(line: &[u8]) -> Option<usize> {
    if line.is_empty() || matches!(line[0], b'{' | b' ' | b'\t') {
        return None;
    }
    line_number_after(line, 1)
}

/// The first `:digits:` at or after `index`.
fn line_number_after(line: &[u8], index: usize) -> Option<usize> {
    (index..line.len()).find(|&index| matches!(numbered_at(line, index), Some((b':', _))))
}

/// The mark and number in `:12:` (a match) or `-12-` (context) at `index`.
fn numbered_at(line: &[u8], index: usize) -> Option<(u8, usize)> {
    let (&mark, rest) = line.get(index..)?.split_first()?;
    if !matches!(mark, b':' | b'-') {
        return None;
    }
    let digits = rest.iter().take_while(|byte| byte.is_ascii_digit()).count();
    if digits == 0 || rest.get(digits) != Some(&mark) {
        return None;
    }
    let number = std::str::from_utf8(&rest[..digits]).ok()?.parse().ok()?;
    Some((mark, number))
}

/// Where the path ends when `input` starts with context for a later match.
///
/// `a-1-b-2-c` can be split in two places. Every line up to the match has the
/// same path and the next line number, which only fits one of them.
fn leading_context_path(input: &[u8]) -> Option<usize> {
    let mut lines = input.split(is_newline);
    let first = lines.next()?;
    let second = lines.clone().next()?;
    (1..first.len()).find(|&end| {
        let Some((b'-', mut number)) = numbered_at(first, end) else {
            return false;
        };
        // Rule out all but one candidate before reading whole lines.
        // The number goes first, since comparing long prefixes adds up.
        if numbered_at(second, end).is_none_or(|(_, next)| next != number.wrapping_add(1))
            || !second.starts_with(&first[..end])
        {
            return false;
        }
        for line in lines.clone() {
            number = number.wrapping_add(1);
            let is_match = line_number_after(line, 1).is_some();
            if !line.starts_with(&first[..end])
                || numbered_at(line, end) != Some((if is_match { b':' } else { b'-' }, number))
            {
                return false;
            }
            if is_match {
                return true;
            }
        }
        false
    })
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
            b"--no-line-number" | b"--no-filename" | b"--heading" | b"--no-context-separator" => {
                return false;
            }
            _ if starts_with_any(arg, &[b"--context-sep".as_slice(), b"--field-"]) => return false,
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

pub(super) fn starts_with_context(input: &[u8]) -> bool {
    leading_context_path(input).is_some()
}

pub(super) fn apply_rg_pattern(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let has_blocks = input.split(is_newline).any(|line| line == b"--");
    // The path and number of the line above, and whether it is in this block.
    let mut previous: Option<(&[u8], usize)> = None;
    let mut adjacent = false;
    // Whether to look ahead for the path of context lines. One failed attempt
    // covers the lines up to the next separator or match.
    let mut look_ahead = true;
    let mut rest = input;
    while !rest.is_empty() {
        let end = memchr(b'\n', rest).unwrap_or(rest.len());
        let line = &rest[..end];
        let path_end = if line == b"--" {
            adjacent = false;
            look_ahead = true;
            None
        } else {
            let continued = previous.filter(|(path, number)| {
                adjacent
                    && line.starts_with(path)
                    && numbered_at(line, path.len()) == Some((b'-', number.wrapping_add(1)))
            });
            let path_end = if let Some(separator) = rg_pattern_separator(line) {
                look_ahead = true;
                (!is_ambiguous(line, separator + 1, has_blocks)).then_some(separator)
            } else if let Some((path, _)) = continued {
                Some(path.len())
            } else if look_ahead {
                let path_end = leading_context_path(rest);
                look_ahead = path_end.is_some();
                path_end
            } else {
                None
            };
            let current = path_end
                .and_then(|end| numbered_at(line, end).map(|(_, number)| (&line[..end], number)));
            // Numbers only go up within a file. In `a:30:b.txt-1-x` followed by
            // `a:30:b.txt-2-y`, the 30 is part of the path.
            let repeated = previous
                .zip(current)
                .is_some_and(|(above, current)| above.0 == current.0 && above.1 < current.1);
            previous = current;
            adjacent = true;
            path_end.filter(|_| repeated)
        };
        output.extend_from_slice(&line[path_end.unwrap_or(0)..]);
        if end == rest.len() {
            break;
        }
        output.push(b'\n');
        rest = &rest[end + 1..];
    }
    output
}

/// Whether a path that seems to end before `index` could end later.
///
/// `app-10:30:15.log:2:text` has two line numbers. With context lines, which
/// blocks separated by `--` show, `app-10:30:15.log-2-text` does as well.
fn is_ambiguous(line: &[u8], index: usize, has_blocks: bool) -> bool {
    (index..line.len())
        .any(|index| numbered_at(line, index).is_some_and(|(mark, _)| mark == b':' || has_blocks))
}
