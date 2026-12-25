//! One shape for tools that print `path:line:column: text` for every finding.

use crate::filters::append_line;

/// Collects findings and prints each path once. Findings of one file with the
/// same text share a row, as in `6:1, 9:1 E302 expected 2 blank lines`.
#[derive(Default)]
pub(super) struct Findings {
    output: Vec<u8>,
    path: Vec<u8>,
    rows: Vec<Row>,
    pub(super) found: bool,
}

struct Row {
    places: Vec<u8>,
    text: Vec<u8>,
    /// The lines below the finding.
    notes: Vec<u8>,
}

/// How many earlier rows a finding is compared with, so that a very long report
/// for one file stays fast.
const COMPARED_ROWS: usize = 64;

impl Findings {
    pub(super) fn add(&mut self, path: &[u8], place: &[u8], text: &[u8]) {
        if self.path == path {
            self.join_last_row();
        } else {
            self.end_file();
            self.path.extend_from_slice(path);
        }
        self.found = true;
        self.rows.push(Row {
            places: place.to_vec(),
            text: text.to_vec(),
            notes: Vec::new(),
        });
    }

    /// Adds a line below the last finding.
    pub(super) fn note(&mut self, line: &[u8]) {
        match self.rows.last_mut() {
            Some(row) => append_line(&mut row.notes, line),
            None => append_line(&mut self.output, line),
        }
    }

    /// Puts `text` behind the last line below a finding.
    pub(super) fn append_to_note(&mut self, text: &[u8]) {
        if let Some(row) = self.rows.last_mut()
            && row.notes.pop().is_some()
        {
            row.notes.push(b' ');
            append_line(&mut row.notes, text);
        } else {
            self.note(text);
        }
    }

    /// Takes a line under a finding with a known column. The source line and its
    /// `^^^` marker repeat what is in the file at that place, so both are dropped.
    pub(super) fn source_or_note(&mut self, line: &[u8]) {
        let marker = line.trim_ascii();
        let is_marker =
            marker.starts_with(b"^") && marker.iter().all(|byte| matches!(byte, b'^' | b'~'));
        match self.rows.last_mut() {
            Some(row) if is_marker && !row.notes.is_empty() => {
                let end = row.notes.len() - 1;
                let start = row.notes[..end].iter().rposition(|byte| *byte == b'\n');
                row.notes.truncate(start.map_or(0, |newline| newline + 1));
            }
            _ => self.note(line),
        }
    }

    /// Adds a line that belongs to no finding, such as a total.
    pub(super) fn line(&mut self, line: &[u8]) {
        self.end_file();
        append_line(&mut self.output, line);
    }

    pub(super) fn last(&mut self) -> Option<(&mut Vec<u8>, &mut Vec<u8>)> {
        self.rows
            .last_mut()
            .map(|row| (&mut row.places, &mut row.text))
    }

    pub(super) fn finish(mut self) -> Vec<u8> {
        self.end_file();
        self.output
    }

    fn join_last_row(&mut self) {
        let Some((last, earlier)) = self.rows.split_last_mut() else {
            return;
        };
        if let Some(same) = earlier
            .iter_mut()
            .rev()
            .take(COMPARED_ROWS)
            .find(|row| row.text == last.text && row.notes == last.notes)
        {
            same.places.extend_from_slice(b", ");
            same.places.extend_from_slice(&last.places);
            self.rows.pop();
        }
    }

    fn end_file(&mut self) {
        self.join_last_row();
        let grouped = self.rows.len() > 1 || self.rows.iter().any(|row| row.places.contains(&b','));
        if grouped {
            append_line(&mut self.output, &self.path);
        }
        for row in self.rows.drain(..) {
            if grouped {
                self.output.extend_from_slice(b"  ");
            } else {
                self.output.extend_from_slice(&self.path);
                self.output.push(b':');
            }
            self.output.extend_from_slice(&row.places);
            self.output
                .extend_from_slice(if grouped { b" " } else { b": " });
            append_line(&mut self.output, &row.text);
            self.output.extend_from_slice(&row.notes);
        }
        self.path.clear();
    }
}
