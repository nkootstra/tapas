use crate::filters::is_newline;

pub(super) fn matches_blame(input: &[u8]) -> bool {
    if input.len() < 60 {
        return false;
    }
    let mut checked = 0;
    let mut matched = 0;
    for line in input
        .split(is_newline)
        .filter(|line| !line.is_empty())
        .take(5)
    {
        checked += 1;
        let mut position = usize::from(line.starts_with(b"^"));
        while position < line.len() && line[position].is_ascii_hexdigit() {
            position += 1;
        }
        let sha_start = usize::from(line.starts_with(b"^"));
        if position - sha_start >= 7 && line[position..].trim_ascii_start().starts_with(b"(") {
            matched += 1;
        }
    }
    checked >= 2 && matched * 2 >= checked
}

/// Prints the commit, author and date once for each run of lines that share
/// them, then every line with its number and code. `None` when a line is not in
/// git's default format.
pub(super) fn apply_blame(input: &[u8]) -> Option<Vec<u8>> {
    let mut output = Vec::with_capacity(input.len());
    let mut previous: &[u8] = b"";
    let content = input.strip_suffix(b"\n").unwrap_or(input);
    for line in content.split(is_newline) {
        let number = line_number_start(line)?;
        let header = line[..number].trim_ascii_end();
        if header != previous {
            output.extend_from_slice(header);
            output.extend_from_slice(b")\n");
            previous = header;
        }
        output.extend_from_slice(&line[number..]);
        output.push(b'\n');
    }
    Some(output)
}

/// Where the line number starts in `sha (author date 12) code`: the digits
/// before the first `)` that follow a date. An author such as `Kim (team 2)`
/// does not end its name with one.
fn line_number_start(line: &[u8]) -> Option<usize> {
    let sha = line.strip_prefix(b"^").unwrap_or(line);
    if sha
        .iter()
        .take_while(|byte| byte.is_ascii_hexdigit())
        .count()
        < 7
    {
        return None;
    }
    let open = line.iter().position(|byte| *byte == b'(')?;
    line.iter()
        .enumerate()
        .skip(open)
        .filter(|&(_, &byte)| byte == b')')
        .find_map(|(close, _)| {
            let digits = line[..close]
                .iter()
                .rev()
                .take_while(|byte| byte.is_ascii_digit())
                .count();
            let start = close - digits;
            let before = line[..start].strip_suffix(b" ")?.trim_ascii_end();
            (digits > 0
                && (before.last().is_some_and(u8::is_ascii_digit) || before.ends_with(b" ago")))
            .then_some(start)
        })
}
