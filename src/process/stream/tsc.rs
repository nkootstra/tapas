#[derive(Default)]
pub(super) struct TscState {
    clean_emitted: bool,
    diagnostic_context: bool,
    raw: bool,
}

impl TscState {
    pub(super) fn feed_line(&mut self, line: &[u8], writer: &mut dyn Write) -> io::Result<()> {
        if self.raw {
            return append_written_line(writer, line);
        }
        let clean = strip_ansi(line);
        let trimmed = clean.trim_ascii();
        if trimmed.is_empty() {
            if self.diagnostic_context {
                return append_written_line(writer, line);
            }
            return Ok(());
        }
        let status = watch_status(trimmed);
        if status == b"Found 0 errors. Watching for file changes." {
            if !self.clean_emitted {
                writer.write_all(b"clean (0 errors)\n")?;
                self.clean_emitted = true;
            }
            self.diagnostic_context = false;
            return Ok(());
        }
        if status.starts_with(b"Found ")
            && (status.ends_with(b" error. Watching for file changes.")
                || status.ends_with(b" errors. Watching for file changes."))
        {
            append_written_line(writer, trimmed)?;
            self.clean_emitted = false;
            self.diagnostic_context = false;
            return Ok(());
        }
        if let Some(index) = find_subslice(trimmed, b" - error TS") {
            let rest = &trimmed[index + b" - error ".len()..];
            if rest.contains(&b':') {
                writer.write_all(&trimmed[..index])?;
                writer.write_all(b" ")?;
                append_written_line(writer, rest)?;
                self.clean_emitted = false;
                self.diagnostic_context = true;
                return Ok(());
            }
        }
        if find_subslice(trimmed, b"error TS").is_some() {
            append_written_line(writer, trimmed)?;
            self.clean_emitted = false;
            self.diagnostic_context = true;
            return Ok(());
        }
        if self.diagnostic_context {
            return append_written_line(writer, line);
        }
        if matches!(
            status,
            b"Starting compilation in watch mode..."
                | b"File change detected. Starting incremental compilation..."
        ) {
            return Ok(());
        }
        self.raw = true;
        append_written_line(writer, line)
    }
}
// Pretty output uses "[clock] message", plain output uses "clock - message".
fn watch_status(line: &[u8]) -> &[u8] {
    let (start, separator): (&[u8], &[u8]) = match line.strip_prefix(b"[") {
        Some(rest) => (rest, b"] "),
        None => (line, b" - "),
    };
    let Some(end) = find_subslice(start, separator) else {
        return line;
    };
    let clock = &start[..end];
    let time = clock
        .strip_suffix(b" AM")
        .or_else(|| clock.strip_suffix(b" PM"))
        .unwrap_or(clock);
    let [hours @ .., b':', m, mm, b':', s, ss] = time else {
        return line;
    };
    if matches!(
        hours,
        [b'0'..=b'9'] | [b'0'..=b'1', b'0'..=b'9'] | [b'2', b'0'..=b'3']
    ) && [*m, *s].iter().all(|d| matches!(d, b'0'..=b'5'))
        && mm.is_ascii_digit()
        && ss.is_ascii_digit()
    {
        &start[end + separator.len()..]
    } else {
        line
    }
}

use super::line::append_written_line;
use super::{find_subslice, strip_ansi};
use std::io::{self, Write};
