use crate::filters::{is_newline, is_pipe};

pub(super) fn aws_requests_table(argv: &[&[u8]]) -> bool {
    let mut table_outputs = 0usize;
    let mut index = 1usize;
    while index < argv.len() {
        let argument = argv[index];
        if argument == b"--" {
            break;
        }
        if argument == b"--output" {
            let Some(value) = argv.get(index + 1) else {
                return false;
            };
            if *value != b"table" {
                return false;
            }
            table_outputs += 1;
            index += 2;
            continue;
        }
        if let Some(value) = argument.strip_prefix(b"--output=") {
            if value != b"table" {
                return false;
            }
            table_outputs += 1;
        } else if matches!(
            argument,
            b"--query" | b"--cli-binary-format" | b"--generate-cli-skeleton"
        ) || argument.starts_with(b"--query=")
            || argument.starts_with(b"--cli-binary-format=")
            || argument.starts_with(b"--generate-cli-skeleton=")
        {
            return false;
        }
        index += 1;
    }
    table_outputs == 1
}

pub(super) fn matches_aws_table(input: &[u8]) -> bool {
    if std::str::from_utf8(input).is_err() {
        return false;
    }
    let mut borders = 0usize;
    let mut rows = 0usize;
    let mut columns = None;
    let mut border_widths = Vec::new();
    for raw in input.split(is_newline) {
        let line = raw.strip_suffix(b"\r").unwrap_or(raw).trim_ascii();
        if line.is_empty() {
            continue;
        }
        if is_aws_border(line) {
            borders += 1;
            border_widths.push(line.len());
        } else if let Some(fields) = aws_fields(line) {
            if !border_widths.contains(&line.len()) {
                return false;
            }
            if fields.len() > 1 {
                if columns.is_some_and(|columns| columns != fields.len()) {
                    return false;
                }
                columns = Some(fields.len());
            }
            rows += 1;
        } else {
            return false;
        }
    }
    borders >= 2 && rows >= 2 && columns.is_some()
}

pub(super) fn compact_aws_table(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    for raw in input.split(is_newline) {
        let line = raw.strip_suffix(b"\r").unwrap_or(raw).trim_ascii();
        if line.is_empty() || is_aws_border(line) {
            continue;
        }
        let Some(fields) = aws_fields(line) else {
            return input.to_vec();
        };
        write_fields(&mut output, fields);
    }
    output
}

fn is_aws_border(line: &[u8]) -> bool {
    line.contains(&b'-')
        && line
            .iter()
            .all(|byte| matches!(byte, b'+' | b'-' | b'=' | b'|'))
}

fn aws_fields(line: &[u8]) -> Option<Vec<&[u8]>> {
    if line.len() < 2 || line.first() != Some(&b'|') || line.last() != Some(&b'|') {
        return None;
    }
    let fields = line[1..line.len() - 1]
        .split(is_pipe)
        .map(|field| field.trim_ascii())
        .collect::<Vec<_>>();
    (!fields.is_empty() && fields.iter().any(|field| !field.is_empty())).then_some(fields)
}

pub(super) fn is_psql_table_route(argv: &[&[u8]]) -> bool {
    match argv {
        [_, option] => {
            matches!(*option, b"-l" | b"--list")
                || option.starts_with(b"-c") && option.len() > 2
                || option.starts_with(b"--command=") && option.len() > b"--command=".len()
        }
        [_, option, command] => matches!(*option, b"-c" | b"--command") && !command.is_empty(),
        _ => false,
    }
}

pub(super) fn matches_psql_table(input: &[u8]) -> bool {
    psql_table_parts(input).is_some()
}

pub(super) fn compact_psql_table(input: &[u8]) -> Vec<u8> {
    let Some((separator, end)) = psql_table_parts(input) else {
        return input.to_vec();
    };
    let lines = input
        .split(is_newline)
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
        .collect::<Vec<_>>();
    let mut output = Vec::with_capacity(input.len());
    for line in lines[..separator]
        .iter()
        .filter(|line| !line.trim_ascii().is_empty())
    {
        let line = line.trim_ascii();
        if line.contains(&b'|') {
            write_fields(&mut output, pipe_fields(line));
        } else {
            output.extend_from_slice(line);
            output.push(b'\n');
        }
    }
    for line in &lines[separator + 1..end] {
        write_fields(&mut output, pipe_fields(line.trim_ascii()));
    }
    for line in &lines[end..] {
        let line = line.trim_ascii();
        if !line.is_empty() {
            output.extend_from_slice(line);
            output.push(b'\n');
        }
    }
    output
}

fn psql_table_parts(input: &[u8]) -> Option<(usize, usize)> {
    if std::str::from_utf8(input).is_err() {
        return None;
    }
    let lines = input
        .split(is_newline)
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
        .collect::<Vec<_>>();
    let separator = lines
        .iter()
        .position(|line| is_psql_separator(line.trim_ascii()))?;
    let header = lines[..separator]
        .iter()
        .rfind(|line| !line.trim_ascii().is_empty())?
        .trim_ascii();
    let columns = pipe_fields(header).len();
    if columns < 2 {
        return None;
    }
    let mut end = separator + 1;
    while end < lines.len() {
        let line = lines[end].trim_ascii();
        if line.is_empty() || is_psql_footer(line) {
            break;
        }
        if pipe_fields(line).len() != columns {
            return None;
        }
        end += 1;
    }
    if end == separator + 1
        || lines[end..]
            .iter()
            .map(|line| line.trim_ascii())
            .any(|line| !line.is_empty() && !is_psql_footer(line))
    {
        return None;
    }
    Some((separator, end))
}

fn is_psql_separator(line: &[u8]) -> bool {
    line.contains(&b'+')
        && line.contains(&b'-')
        && line.iter().all(|byte| matches!(byte, b'+' | b'-'))
}

fn is_psql_footer(line: &[u8]) -> bool {
    let Some(inner) = line
        .strip_prefix(b"(")
        .and_then(|line| line.strip_suffix(b")"))
    else {
        return false;
    };
    let Some(space) = inner.iter().position(|byte| *byte == b' ') else {
        return false;
    };
    let count = &inner[..space];
    let noun = &inner[space + 1..];
    !count.is_empty() && count.iter().all(u8::is_ascii_digit) && matches!(noun, b"row" | b"rows")
}

fn pipe_fields(line: &[u8]) -> Vec<&[u8]> {
    line.split(is_pipe)
        .map(|field| field.trim_ascii())
        .collect()
}

fn write_fields(output: &mut Vec<u8>, fields: Vec<&[u8]>) {
    for (index, field) in fields.iter().enumerate() {
        if index > 0 {
            output.push(b'\t');
        }
        output.extend_from_slice(field);
    }
    output.push(b'\n');
}

pub(super) fn matches_pup_table(input: &[u8]) -> bool {
    let mut saw_border = false;
    let mut saw_row = false;
    for raw in input.split(is_newline) {
        let line = raw.strip_suffix(b"\r").unwrap_or(raw);
        if is_pup_border(line) {
            saw_border = true;
        } else if is_pup_pipe_row(line) {
            saw_row = true;
        }
    }
    saw_border && saw_row
}

pub(super) fn compact_pup_table(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    for raw in input.split(is_newline) {
        let clean = strip_ansi(raw);
        let line = clean.strip_suffix(b"\r").unwrap_or(&clean);
        if line.is_empty() || is_pup_border(line) || is_pup_separator(line) {
            continue;
        }
        if !is_pup_pipe_row(line) {
            output.extend_from_slice(line);
            output.push(b'\n');
            continue;
        }

        let start = usize::from(line.first() == Some(&b'|'));
        let end = if line.len() > start && line.last() == Some(&b'|') {
            line.len() - 1
        } else {
            line.len()
        };
        let mut fields = line[start..end]
            .split(is_pipe)
            .map(|field| field.trim_ascii())
            .collect::<Vec<_>>();
        while fields.last().is_some_and(|field| field.is_empty()) {
            fields.pop();
        }
        for (index, field) in fields.iter().enumerate() {
            if index > 0 {
                output.push(b'\t');
            }
            output.extend_from_slice(field);
        }
        if !fields.is_empty() {
            output.push(b'\n');
        }
    }
    output
}

fn is_pup_pipe_row(line: &[u8]) -> bool {
    line.len() >= 2 && line[0] == b'|' && line[1..].contains(&b'|')
}

fn is_pup_border(line: &[u8]) -> bool {
    !line.is_empty()
        && line[0] == b'+'
        && line.iter().all(|byte| matches!(byte, b'+' | b'-' | b'='))
}

fn is_pup_separator(line: &[u8]) -> bool {
    is_pup_pipe_row(line) && line.iter().all(|byte| matches!(byte, b'|' | b'-'))
}

/// A table starts with its column names: all capitals (`PID TTY`), or one of
/// the few mixed-case headers these commands print.
fn is_table_header(line: &[u8]) -> bool {
    let line = line.trim_ascii();
    let mixed_case = [&b"Filesystem "[..], b"Package ", b"Name "];
    line.contains(&b' ')
        && (mixed_case.iter().any(|name| line.starts_with(name))
            || (line.iter().any(u8::is_ascii_uppercase)
                && !line.iter().any(u8::is_ascii_lowercase)
                && line.is_ascii()))
}

pub(super) fn matches_columnar(input: &[u8]) -> bool {
    input
        .split(is_newline)
        .find(|line| !line.trim_ascii().is_empty())
        .is_some_and(is_table_header)
}

pub(super) fn matches_sqlite_table(input: &[u8]) -> bool {
    // Columns are found by byte, and sqlite aligns them by character.
    input.is_ascii()
        && sqlite_columns(input).is_some_and(|(separator, header, rows)| {
            header.len() > 1
                && rows.len() > 1
                && input
                    .split(is_newline)
                    .enumerate()
                    .skip(separator + 1)
                    .any(|(_, line)| !line.trim_ascii().is_empty())
        })
}

pub(super) fn compact_sqlite_table(input: &[u8]) -> Vec<u8> {
    let Some((separator, header_starts, row_starts)) = sqlite_columns(input) else {
        return input.to_vec();
    };
    let mut output = Vec::with_capacity(input.len());
    for (line_index, raw) in input.split(is_newline).enumerate() {
        if raw.trim_ascii().is_empty() || line_index == separator {
            continue;
        }
        let starts = if line_index < separator {
            &header_starts
        } else {
            &row_starts
        };
        for (index, start) in starts.iter().enumerate() {
            if index > 0 {
                output.push(b'\t');
            }
            let start = (*start).min(raw.len());
            let end = starts
                .get(index + 1)
                .copied()
                .unwrap_or(raw.len())
                .min(raw.len())
                .max(start);
            output.extend_from_slice(raw[start..end].trim_ascii());
        }
        output.push(b'\n');
    }
    output
}

fn sqlite_columns(input: &[u8]) -> Option<(usize, Vec<usize>, Vec<usize>)> {
    let mut nonempty_lines = 0;
    let mut header = None;
    for (index, raw) in input.split(is_newline).enumerate() {
        let line = raw.trim_ascii();
        if line.is_empty() {
            continue;
        }
        if nonempty_lines == 0 {
            header = Some(raw);
        } else if nonempty_lines == 1 && is_sqlite_separator(line) {
            return Some((
                index,
                sqlite_header_starts(header?),
                sqlite_column_starts(raw),
            ));
        }
        nonempty_lines += 1;
    }
    None
}

fn sqlite_header_starts(line: &[u8]) -> Vec<usize> {
    let first = line
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
        .unwrap_or(line.len());
    if first == line.len() {
        return Vec::new();
    }
    let mut starts = vec![first];
    let mut index = first;
    while index + 1 < line.len() {
        if line[index].is_ascii_whitespace() && line[index + 1].is_ascii_whitespace() {
            let mut next = index + 2;
            while next < line.len() && line[next].is_ascii_whitespace() {
                next += 1;
            }
            if next < line.len() {
                starts.push(next);
                index = next;
                continue;
            }
        }
        index += 1;
    }
    starts
}

fn sqlite_column_starts(line: &[u8]) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut start = None;
    for (index, byte) in line.iter().enumerate() {
        if *byte == b'-' {
            start.get_or_insert(index);
        } else if let Some(begin) = start.take() {
            starts.push(begin);
        }
    }
    if let Some(begin) = start {
        starts.push(begin);
    }
    starts
}

fn is_sqlite_separator(line: &[u8]) -> bool {
    line.contains(&b'-') && line.iter().all(|byte| matches!(byte, b'-' | b' ' | b'\t'))
}

/// Drops alignment and shows a cell that repeats the row above as `~`. Cells
/// themselves are never shortened: paths and arguments are often the answer.
pub(super) fn compact_columnar(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let mut header: Vec<Cell<'_>> = Vec::new();
    let mut last_column = usize::MAX;
    let mut previous: Vec<&[u8]> = Vec::new();
    let mut repeated_rows = 0usize;
    let mut after_blank = true;

    for raw in input.split_inclusive(is_newline) {
        let line = raw.strip_suffix(b"\n").unwrap_or(raw);
        let newline = &raw[line.len()..];
        let is_header = after_blank && is_table_header(line);
        after_blank = line.trim_ascii().is_empty();
        if is_header {
            header = split_cells(line, usize::MAX);
            last_column = last_word_start(line);
        }
        if !line.windows(2).any(|window| window == b"  ") {
            flush_repeated_rows(&mut output, &mut repeated_rows);
            output.extend_from_slice(raw);
            previous.clear();
            continue;
        }
        let cells = split_cells(line, last_column);
        let cells = fill_empty_cells(&header, &cells)
            .unwrap_or_else(|| cells.iter().map(|cell| cell.text).collect());
        if cells == previous {
            repeated_rows += 1;
            continue;
        }
        flush_repeated_rows(&mut output, &mut repeated_rows);
        // With another number of cells, `~` would point at the wrong column.
        let comparable = cells.len() == previous.len();
        for (index, cell) in cells.iter().enumerate() {
            if index > 0 {
                output.push(b' ');
            }
            if comparable && previous[index] == *cell {
                output.push(b'~');
            } else {
                output.extend_from_slice(cell);
            }
        }
        output.extend_from_slice(newline);
        previous = cells;
    }
    flush_repeated_rows(&mut output, &mut repeated_rows);
    output
}

struct Cell<'a> {
    /// First and last column on screen, in characters.
    left: usize,
    right: usize,
    text: &'a [u8],
}

/// Splits on runs of two or more spaces. From `last_column` on the line is one
/// cell, so spaces inside a command line survive.
fn split_cells(line: &[u8], last_column: usize) -> Vec<Cell<'_>> {
    let line = line.trim_ascii_end();
    // Docker's `…` takes three bytes in one column.
    let last_column = if line.is_ascii() {
        last_column
    } else {
        byte_at_column(line, last_column)
    };
    // A wide value moves the rest of its row to the right, past the header.
    let last_column = match line.get(last_column.wrapping_sub(1)..) {
        Some(rest) if !rest.starts_with(b" ") => rest
            .iter()
            .position(|byte| *byte == b' ')
            .map_or(last_column, |end| last_column + end),
        _ => last_column,
    };
    let mut cells = Vec::new();
    let mut start = 0;
    while start < line.len() {
        if line[start] == b' ' {
            start += 1;
            continue;
        }
        let starts_last_column =
            start == last_column || (start > last_column && line[last_column - 1] == b' ');
        let end = if starts_last_column {
            line.len()
        } else {
            let end = line[start..]
                .windows(2)
                .position(|window| window == b"  ")
                .map_or(line.len(), |length| start + length);
            // One space can separate the last two columns: `2:01.01 python3 -c …`.
            if end > last_column && line[last_column - 1] == b' ' {
                line.len()
            } else {
                end
            }
        };
        let left = characters(&line[..start]);
        let text = &line[start..end];
        cells.push(Cell {
            left,
            right: left + characters(text),
            text,
        });
        start = end;
    }
    cells
}

fn starts_character(byte: u8) -> bool {
    byte & 0b1100_0000 != 0b1000_0000
}

fn characters(text: &[u8]) -> usize {
    text.iter().filter(|byte| starts_character(**byte)).count()
}

fn byte_at_column(line: &[u8], column: usize) -> usize {
    line.iter()
        .enumerate()
        .filter(|(_, byte)| starts_character(**byte))
        .nth(column)
        .map_or(usize::MAX, |(index, _)| index)
}

fn last_word_start(line: &[u8]) -> usize {
    let line = line.trim_ascii_end();
    // The last column of `df` has two words.
    let line = line.strip_suffix(b" on").unwrap_or(line);
    line.iter()
        .rposition(|byte| *byte == b' ')
        .map_or(usize::MAX, |space| space + 1)
}

/// Puts `-` in the empty cells of a row whose other cells all line up with the
/// left or right edge of a column name.
fn fill_empty_cells<'a>(header: &[Cell<'_>], cells: &[Cell<'a>]) -> Option<Vec<&'a [u8]>> {
    if cells.len() >= header.len() {
        return None;
    }
    let mut remaining = cells.iter().peekable();
    let filled = header
        .iter()
        .map(|name| {
            remaining
                .next_if(|cell| cell.left == name.left || cell.right == name.right)
                .map_or(&b"-"[..], |cell| cell.text)
        })
        .collect();
    remaining.peek().is_none().then_some(filled)
}

fn flush_repeated_rows(output: &mut Vec<u8>, repeated_rows: &mut usize) {
    if *repeated_rows > 0 {
        output.extend_from_slice(b"~ x");
        output.extend_from_slice(repeated_rows.to_string().as_bytes());
        output.push(b'\n');
        *repeated_rows = 0;
    }
}

/// Commands that print tables themselves. Subcommands that relay the output of
/// another program or a log are left alone.
pub(super) fn is_columnar_command(argv: &[&[u8]]) -> bool {
    let Some((command, arguments)) = argv.split_first() else {
        return false;
    };
    match super::command_basename(command) {
        b"docker" | b"docker-compose" | b"kubectl" => !arguments
            .iter()
            .any(|argument| matches!(*argument, b"logs" | b"exec" | b"run" | b"attach" | b"debug")),
        b"npm" | b"pnpm" | b"yarn" | b"bun" => arguments.contains(&&b"outdated"[..]),
        command => crate::catalog::is_word(b"ps df systemctl lsof brew", command),
    }
}
use super::strip_ansi;
