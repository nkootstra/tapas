use super::{append_line, find_subslice, is_newline, strip_ansi};

/// Drops the borders and padding of tables drawn with box characters. Every
/// cell and every line outside a table stays. `None` when there is no table
/// with several columns, or a row does not fit its table.
pub(crate) fn compact_tables(input: &[u8]) -> Option<Vec<u8>> {
    const TOP_LEFT: [char; 3] = ['┌', '╭', '┏'];
    if find_subslice(input, "┬".as_bytes()).is_none()
        && find_subslice(input, "┳".as_bytes()).is_none()
    {
        return None;
    }
    let mut output = Vec::with_capacity(input.len() / 2);
    let mut columns = None;
    let mut after_table = false;
    // The first line of every record, and whether a record has more lines.
    let mut records: Vec<usize> = Vec::new();
    let (mut lines_in_record, mut wrapped) = (0, false);
    let mut found = false;
    for raw in input.strip_suffix(b"\n").unwrap_or(input).split(is_newline) {
        let clean = strip_ansi(raw);
        let line = std::str::from_utf8(&clean).ok()?.trim();
        let Some(count) = columns else {
            let joints = line.matches(['┬', '┳']).count();
            if joints > 0 && line.starts_with(TOP_LEFT) && is_rule(line) {
                if after_table {
                    output.push(b'\n');
                }
                columns = Some(joints + 1);
                records.clear();
                (lines_in_record, wrapped) = (0, false);
                found = true;
            } else {
                output.extend_from_slice(raw);
                output.push(b'\n');
            }
            after_table = false;
            continue;
        };
        if is_rule(line) {
            // The first record is the header.
            wrapped |= lines_in_record > 1 && !records.is_empty();
            let is_end = line.starts_with(['└', '╰', '┗']);
            if !is_end {
                records.push(output.len());
                lines_in_record = 0;
            }
            if is_end {
                // Without the rules, a wrapped cell would read as another record.
                if wrapped && records.len() > 1 {
                    let rows = output.split_off(records[0]);
                    let first = records[0];
                    records.push(first + rows.len());
                    for record in records.windows(2) {
                        output.extend_from_slice(b"---\n");
                        output.extend_from_slice(&rows[record[0] - first..record[1] - first]);
                    }
                }
                columns = None;
                after_table = true;
            }
            continue;
        }
        let row = line.strip_prefix(['│', '┃'])?.strip_suffix(['│', '┃'])?;
        if row.split(['│', '┃']).count() != count {
            return None;
        }
        let mut cells = Vec::with_capacity(row.len());
        for (index, cell) in row.split(['│', '┃']).enumerate() {
            if index > 0 {
                cells.extend_from_slice(b" | ");
            }
            cells.extend_from_slice(cell.trim().as_bytes());
        }
        append_line(&mut output, cells.trim_ascii_end());
        lines_in_record += 1;
    }
    (found && columns.is_none()).then_some(output)
}

/// Whether the line holds only box characters that draw a border.
fn is_rule(line: &str) -> bool {
    line.chars()
        .all(|character| matches!(character, '─'..='╿') && !matches!(character, '│' | '┃'))
}
