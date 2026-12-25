use crate::filters::is_newline;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum LsLayout {
    Lines,
    Columns,
    Commas,
}

pub(super) fn ls_layout(argv: &[&[u8]]) -> LsLayout {
    let mut layout = LsLayout::Lines;
    for argument in argv {
        if let Some(format) = argument.strip_prefix(b"--format=") {
            layout = match format {
                b"commas" => LsLayout::Commas,
                b"across" | b"horizontal" | b"vertical" => LsLayout::Columns,
                _ => LsLayout::Lines,
            };
        } else if let [b'-', flags @ ..] = argument
            && !flags.starts_with(b"-")
        {
            for flag in flags {
                match flag {
                    b'C' | b'x' => layout = LsLayout::Columns,
                    b'm' => layout = LsLayout::Commas,
                    b'1' => layout = LsLayout::Lines,
                    _ => {}
                }
            }
        }
    }
    layout
}

pub(super) fn apply_ls_plain(input: &[u8], layout: LsLayout) -> Option<Vec<u8>> {
    if input.is_empty() {
        return Some(Vec::new());
    }
    if ls_looks_like_blocks(input) {
        apply_ls_blocks(input, layout)
    } else {
        Some(apply_ls_flat(input, layout))
    }
}

fn ls_looks_like_blocks(input: &[u8]) -> bool {
    let mut previous_blank = true;
    let mut saw_header = false;
    let mut saw_content = false;
    let mut pending_blank = false;
    let mut saw_interior_blank = false;
    for raw in input.split(is_newline) {
        let line = raw.strip_suffix(b"\r").unwrap_or(raw);
        if line.is_empty() {
            previous_blank = true;
            if saw_content {
                pending_blank = true;
            }
            continue;
        }
        if pending_blank {
            saw_interior_blank = true;
        }
        pending_blank = false;
        if previous_blank && line.len() >= 2 && line.ends_with(b":") {
            saw_header = true;
        }
        previous_blank = false;
        saw_content = true;
    }
    saw_header && saw_interior_blank
}

fn apply_ls_flat(input: &[u8], layout: LsLayout) -> Vec<u8> {
    let mut names = Vec::new();
    for raw in input.split(is_newline) {
        let line = raw.strip_suffix(b"\r").unwrap_or(raw);
        if line.is_empty() {
            continue;
        }
        push_ls_line(line, layout, &mut names);
    }
    if layout != LsLayout::Lines {
        names.sort_unstable();
    }
    let mut output = Vec::with_capacity(input.len());
    for name in names {
        if matches!(name, b"." | b"..") {
            continue;
        }
        output.extend_from_slice(name);
        output.push(b'\n');
    }
    output
}

fn push_ls_line<'a>(line: &'a [u8], layout: LsLayout, output: &mut Vec<&'a [u8]>) {
    match layout {
        LsLayout::Lines => output.push(line),
        LsLayout::Columns => tokenize_ls_row(line, output),
        LsLayout::Commas => {
            let mut rest = line.strip_suffix(b",").unwrap_or(line);
            while let Some(comma) = find_subslice(rest, b", ") {
                push_ls_token(&rest[..comma], output);
                rest = &rest[comma + 2..];
            }
            push_ls_token(rest, output);
        }
    }
}

fn tokenize_ls_row<'a>(line: &'a [u8], output: &mut Vec<&'a [u8]>) {
    let mut index = 0;
    let mut start = None;
    while index < line.len() {
        match line[index] {
            b' ' => {
                let mut end = index;
                while line.get(end) == Some(&b' ') {
                    end += 1;
                }
                if end - index >= 2
                    && let Some(token_start) = start.take()
                {
                    push_ls_token(&line[token_start..index], output);
                }
                index = end;
            }
            b'\t' => {
                if let Some(token_start) = start.take() {
                    push_ls_token(&line[token_start..index], output);
                }
                index += 1;
            }
            _ => {
                start.get_or_insert(index);
                index += 1;
            }
        }
    }
    if let Some(token_start) = start {
        push_ls_token(&line[token_start..], output);
    }
}

fn push_ls_token<'a>(token: &'a [u8], output: &mut Vec<&'a [u8]>) {
    let token = token.trim_ascii();
    if !token.is_empty() {
        output.push(token);
    }
}

fn apply_ls_blocks(input: &[u8], layout: LsLayout) -> Option<Vec<u8>> {
    type Segment<'a> = (Option<&'a [u8]>, Vec<&'a [u8]>);

    let mut header = None;
    let mut entries = Vec::new();
    let mut segments: Vec<Segment<'_>> = Vec::new();
    let mut previous_blank = true;
    for raw in input.split(is_newline) {
        let line = raw.strip_suffix(b"\r").unwrap_or(raw);
        if line.is_empty() {
            previous_blank = true;
            continue;
        }
        if previous_blank && line.len() >= 2 && line.ends_with(b":") {
            if layout != LsLayout::Lines {
                entries.sort_unstable();
            }
            segments.push((header, std::mem::take(&mut entries)));
            header = Some(&line[..line.len() - 1]);
            previous_blank = false;
            continue;
        }
        previous_blank = false;
        push_ls_line(line, layout, &mut entries);
    }
    if layout != LsLayout::Lines {
        entries.sort_unstable();
    }
    segments.push((header, entries));

    let mut output = Vec::with_capacity(input.len());
    for (header, entries) in segments {
        flush_ls_segment(&mut output, header, &entries);
    }
    if output.is_empty() {
        None
    } else {
        output.push(b'\n');
        Some(output)
    }
}

/// A directory block with at most this many entries keeps every name; larger
/// blocks keep the first three and report how many were omitted.
const LIST_ALL_MAX_ENTRIES: usize = 50;

fn flush_ls_segment(output: &mut Vec<u8>, header: Option<&[u8]>, entries: &[&[u8]]) {
    let real: Vec<_> = entries
        .iter()
        .copied()
        .filter(|entry| !matches!(*entry, b"." | b".."))
        .collect();
    if real.is_empty() {
        if let Some(header) = header {
            start_output_line(output);
            output.extend_from_slice(header);
            output.extend_from_slice(b"/ (empty)");
        }
        return;
    }
    let Some(header) = header else {
        for entry in real {
            write_output_line(output, entry);
        }
        return;
    };
    if real.len() >= 3 {
        start_output_line(output);
        output.extend_from_slice(header);
        output.extend_from_slice(b"/ (");
        output.extend_from_slice(real.len().to_string().as_bytes());
        output.extend_from_slice(b" entries: ");
        let shown = if real.len() <= LIST_ALL_MAX_ENTRIES {
            real.len()
        } else {
            3
        };
        for (position, entry) in real.iter().take(shown).enumerate() {
            if position > 0 {
                output.extend_from_slice(b", ");
            }
            output.extend_from_slice(entry);
        }
        write_omission(output, real.len(), shown);
        output.push(b')');
    } else {
        for entry in real {
            start_output_line(output);
            output.extend_from_slice(header);
            output.push(b'/');
            output.extend_from_slice(entry);
        }
    }
}
use super::find_subslice;
use super::pipe::write_omission;
use super::tree::{start_output_line, write_output_line};
