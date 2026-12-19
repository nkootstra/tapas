#[derive(Default)]
pub(super) struct JestState {
    frame: Vec<u8>,
    last_emitted: Vec<u8>,
    raw_passthrough: bool,
}

impl JestState {
    pub(super) fn feed_line(&mut self, raw: &[u8], writer: &mut dyn Write) -> io::Result<()> {
        if self.raw_passthrough {
            return append_written_line(writer, raw);
        }
        let line = if let Some(index) = clear_frame_index(raw) {
            // A redraw can follow an unterminated diagnostic in the same read.
            if !strip_ansi(&raw[..index]).trim_ascii().is_empty() {
                return self.pass_through(raw, writer);
            }
            self.flush(writer)?;
            if self.raw_passthrough {
                return append_written_line(writer, raw);
            }
            &raw[index..]
        } else {
            raw
        };
        if self.frame.len().saturating_add(line.len() + 1) > MAX_FRAME_BYTES {
            return self.pass_through(raw, writer);
        }
        self.frame.extend_from_slice(line);
        self.frame.push(b'\n');
        Ok(())
    }

    fn pass_through(&mut self, raw: &[u8], writer: &mut dyn Write) -> io::Result<()> {
        writer.write_all(&self.frame)?;
        append_written_line(writer, raw)?;
        self.frame.clear();
        self.last_emitted.clear();
        self.raw_passthrough = true;
        Ok(())
    }

    pub(super) fn flush(&mut self, writer: &mut dyn Write) -> io::Result<()> {
        if self.frame.is_empty() {
            return Ok(());
        }
        let frame = std::mem::take(&mut self.frame);
        match test_tools::apply_matched(&frame) {
            Ok(output) if !output.bytes.is_empty() && output.bytes != self.last_emitted => {
                writer.write_all(&output.bytes)?;
                self.last_emitted = output.bytes;
            }
            Ok(_) => {}
            Err(_) => {
                writer.write_all(&frame)?;
                self.last_emitted.clear();
                self.raw_passthrough = true;
            }
        }
        self.frame = frame;
        self.frame.clear();
        Ok(())
    }
}
use super::line::{append_written_line, clear_frame_index};
use super::{MAX_FRAME_BYTES, strip_ansi, test_tools};
use std::io::{self, Write};
