use std::ffi::OsString;
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::process::Stdio;
use std::time::{Duration, Instant};

use super::capture::{self, DRAIN_GRACE, READ_BUFFER_BYTES};
use super::unix;
use crate::filters::{
    LogRun, find_subslice, rfind_subslice, strip_ansi_csi as strip_ansi, test_tools,
};

const MAX_LINE_BYTES: usize = 64 * 1024;
const MAX_FRAME_BYTES: usize = 512 * 1024;
const STARTUP_FLUSH: Duration = Duration::from_millis(250);
const IDLE_FLUSH: Duration = Duration::from_secs(2);

pub(super) struct StreamedOutput {
    pub exit_code: i32,
    pub input_bytes: usize,
    pub displayed_bytes: usize,
    pub incomplete: bool,
    pub filter_name: &'static str,
    /// Whether any line was rewritten or dropped on the way out. Set when the
    /// stream ever left raw passthrough, so a byte-count delta is not the only
    /// evidence of compaction.
    pub changed: bool,
    /// Raw newlines read minus newlines written, floored at zero.
    pub lines_dropped: usize,
}

pub(super) fn run(
    argv: &[OsString],
    logical_argv: &[OsString],
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> io::Result<StreamedOutput> {
    let kind = StreamKind::classify(logical_argv);
    let mut command = capture::command(argv)?;
    command
        .stdin(Stdio::inherit())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let (mut child, forwarder) = unix::spawn_process_group(&mut command)?;
    let result = (|| {
        let mut child_stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("child stdout pipe was not created"))?;
        let mut child_stderr = child
            .stderr
            .take()
            .ok_or_else(|| io::Error::other("child stderr pipe was not created"))?;
        unix::set_nonblocking(child_stdout.as_raw_fd())?;
        unix::set_nonblocking(child_stderr.as_raw_fd())?;

        let mut stdout_count = CountingWriter::new(stdout);
        let mut stderr_count = CountingWriter::new(stderr);
        let mut stdout_side = StreamSide::new(kind);
        let mut stderr_side = StreamSide::new(kind);
        let mut stdout_open = true;
        let mut stderr_open = true;
        let mut stdout_buffer = [0_u8; READ_BUFFER_BYTES];
        let mut stderr_buffer = [0_u8; READ_BUFFER_BYTES];
        let mut exit_observed_at: Option<Instant> = None;
        let mut stdout_idle = Instant::now();
        let mut stderr_idle = Instant::now();
        let mut input_bytes = 0usize;
        let mut input_lines = 0usize;
        let mut incomplete = false;

        while stdout_open || stderr_open {
            forwarder.forward_pending()?;
            unix::poll_readable(
                stdout_open.then(|| child_stdout.as_raw_fd()),
                stderr_open.then(|| child_stderr.as_raw_fd()),
            )?;
            forwarder.forward_pending()?;
            let now = Instant::now();
            stdout_side.tick(&mut stdout_count, now)?;
            stderr_side.tick(&mut stderr_count, now)?;
            let mut stdout_received = false;
            let mut stderr_received = false;
            if stdout_open {
                stdout_open =
                    capture::read_available(&mut child_stdout, &mut stdout_buffer, |chunk| {
                        stdout_received = true;
                        input_bytes += chunk.len();
                        input_lines += newlines(chunk);
                        stdout_side.feed(chunk, &mut stdout_count)
                    })?;
            }
            if stdout_received {
                stdout_count.flush()?;
                stdout_idle = Instant::now();
            } else if !stdout_open || stdout_idle.elapsed() >= IDLE_FLUSH {
                stdout_side.idle_flush(&mut stdout_count)?;
                stdout_count.flush()?;
                stdout_idle = Instant::now();
            }
            if stderr_open {
                stderr_open =
                    capture::read_available(&mut child_stderr, &mut stderr_buffer, |chunk| {
                        stderr_received = true;
                        input_bytes += chunk.len();
                        input_lines += newlines(chunk);
                        stderr_side.feed(chunk, &mut stderr_count)
                    })?;
            }
            if stderr_received {
                stderr_count.flush()?;
                stderr_idle = Instant::now();
            } else if !stderr_open || stderr_idle.elapsed() >= IDLE_FLUSH {
                stderr_side.idle_flush(&mut stderr_count)?;
                stderr_count.flush()?;
                stderr_idle = Instant::now();
            }

            if exit_observed_at.is_none() && unix::exit_observed(&child)? {
                exit_observed_at = Some(Instant::now());
            }
            if exit_observed_at.is_some_and(|observed| observed.elapsed() >= DRAIN_GRACE) {
                incomplete = stdout_open || stderr_open;
                break;
            }
        }

        drop(child_stdout);
        drop(child_stderr);
        stdout_side.finish(&mut stdout_count)?;
        stderr_side.finish(&mut stderr_count)?;
        stdout_count.flush()?;
        stderr_count.flush()?;
        let displayed_bytes = stdout_count.count + stderr_count.count;
        let displayed_lines = stdout_count.lines + stderr_count.lines;
        let status = unix::wait_for_child(&mut child, &forwarder)?;
        Ok(StreamedOutput {
            exit_code: unix::exit_code(status),
            input_bytes,
            displayed_bytes,
            incomplete,
            filter_name: kind.filter_name(),
            changed: stdout_side.compacted || stderr_side.compacted,
            lines_dropped: input_lines.saturating_sub(displayed_lines),
        })
    })();
    if result.is_err() {
        unix::kill_process_group_and_reap(&mut child);
    }
    result
}

#[derive(Clone, Copy)]
enum StreamKind {
    Logs {
        compose: bool,
        docker: bool,
        preserve_metadata: bool,
    },
    Tsc,
    Jest,
    Gh,
}

impl StreamKind {
    fn classify(argv: &[OsString]) -> Self {
        let command = argv
            .first()
            .and_then(|value| crate::catalog::command_basename(value.as_os_str()))
            .map_or(b"".as_slice(), |value| value.as_encoded_bytes());
        if matches!(command, b"tsc" | b"vue-tsc") {
            return Self::Tsc;
        }
        if matches!(command, b"jest" | b"vitest") {
            return Self::Jest;
        }
        if command == b"gh" {
            return Self::Gh;
        }
        let compose = command == b"docker-compose"
            || command == b"docker" && argv.get(1).is_some_and(|value| value == "compose");
        let preserve_metadata = argv
            .iter()
            .skip(1)
            .take_while(|arg| *arg != "--")
            .any(|arg| crate::invocation_policy::log_metadata_option(arg.as_encoded_bytes()));
        Self::Logs {
            compose,
            docker: matches!(command, b"docker" | b"docker-compose"),
            preserve_metadata,
        }
    }

    fn filter_name(self) -> &'static str {
        match self {
            Self::Logs { docker: true, .. } => "stream:docker_logs",
            Self::Logs { .. } => "stream:logs",
            Self::Tsc => "stream:tsc_watch",
            Self::Jest => "stream:js_test_watch",
            Self::Gh => "stream:gh_run_watch",
        }
    }
}

/// Counts what is shown and collects small writes, because the filters write a
/// line or less at a time and each write to the terminal is a system call.
/// `flush` must run before waiting for more input.
struct CountingWriter<'a> {
    inner: &'a mut dyn Write,
    pending: Vec<u8>,
    count: usize,
    lines: usize,
}

impl<'a> CountingWriter<'a> {
    fn new(inner: &'a mut dyn Write) -> Self {
        Self {
            inner,
            pending: Vec::new(),
            count: 0,
            lines: 0,
        }
    }
}

fn newlines(bytes: &[u8]) -> usize {
    bytes.iter().filter(|byte| **byte == b'\n').count()
}

impl Write for CountingWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.count += bytes.len();
        self.lines += newlines(bytes);
        self.pending.extend_from_slice(bytes);
        if self.pending.len() >= READ_BUFFER_BYTES {
            self.flush()?;
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if !self.pending.is_empty() {
            self.inner.write_all(&self.pending)?;
            self.pending.clear();
        }
        self.inner.flush()
    }
}

struct StreamSide {
    line: Vec<u8>,
    processor: Processor,
    raw_passthrough: bool,
    // An idle flush already showed the start of the current line, so its
    // remaining bytes pass through untouched up to the next newline.
    continuing_raw_line: bool,
    compacted: bool,
}

impl StreamSide {
    fn new(kind: StreamKind) -> Self {
        let raw_passthrough = matches!(
            kind,
            StreamKind::Logs {
                preserve_metadata: true,
                ..
            }
        );
        let processor = match kind {
            StreamKind::Logs {
                compose,
                preserve_metadata,
                ..
            } => Processor::Logs(LogState::new(compose, preserve_metadata)),
            StreamKind::Tsc => Processor::Tsc(TscState::default()),
            StreamKind::Jest => Processor::Jest(JestState::default()),
            StreamKind::Gh => Processor::Gh(GhState::default()),
        };
        Self {
            line: Vec::new(),
            processor,
            raw_passthrough,
            continuing_raw_line: false,
            compacted: false,
        }
    }

    fn feed(&mut self, bytes: &[u8], writer: &mut dyn Write) -> io::Result<()> {
        if self.raw_passthrough {
            return writer.write_all(bytes);
        }

        let mut cursor = 0usize;
        if self.continuing_raw_line {
            let Some(newline) = bytes.iter().position(|byte| *byte == b'\n') else {
                return writer.write_all(bytes);
            };
            writer.write_all(&bytes[..=newline])?;
            self.continuing_raw_line = false;
            cursor = newline + 1;
        }
        while cursor < bytes.len() {
            let newline = bytes[cursor..]
                .iter()
                .position(|byte| *byte == b'\n')
                .map(|relative| cursor + relative);
            let end = newline.unwrap_or(bytes.len());
            let segment = &bytes[cursor..end];
            let remaining = MAX_LINE_BYTES - self.line.len();
            if segment.len() >= remaining {
                self.line.extend_from_slice(&segment[..remaining]);
                self.processor.finish(writer)?;
                writer.write_all(&self.line)?;
                self.line.clear();
                self.raw_passthrough = true;
                writer.write_all(&bytes[cursor + remaining..])?;
                return Ok(());
            }
            self.line.extend_from_slice(segment);
            if newline.is_some() {
                self.emit_line(writer)?;
                cursor = end + 1;
            } else {
                break;
            }
        }
        Ok(())
    }

    fn emit_line(&mut self, writer: &mut dyn Write) -> io::Result<()> {
        // Every processed line funnels through here, so any emitted line counts
        // as compaction evidence even when the rewritten bytes happen to match
        // the raw line length.
        self.compacted = true;
        let line = std::mem::take(&mut self.line);
        let result = self.processor.feed_line(&line, writer);
        self.line = line;
        self.line.clear();
        result
    }

    fn idle_flush(&mut self, writer: &mut dyn Write) -> io::Result<()> {
        if self.line.is_empty() {
            return self.processor.idle_flush(writer);
        }
        self.flush_buffered(writer)?;
        self.continuing_raw_line = true;
        Ok(())
    }

    fn tick(&mut self, writer: &mut dyn Write, now: Instant) -> io::Result<()> {
        self.processor.tick(writer, now)
    }

    fn finish(&mut self, writer: &mut dyn Write) -> io::Result<()> {
        if self.raw_passthrough {
            return Ok(());
        }
        self.flush_buffered(writer)
    }

    // Only newline-terminated records belong in the line processor. Drain
    // earlier records first, then preserve the fragment exactly as received.
    fn flush_buffered(&mut self, writer: &mut dyn Write) -> io::Result<()> {
        self.processor.finish(writer)?;
        writer.write_all(&self.line)?;
        self.line.clear();
        Ok(())
    }
}

enum Processor {
    Logs(LogState),
    Tsc(TscState),
    Jest(JestState),
    Gh(GhState),
}

impl Processor {
    fn feed_line(&mut self, line: &[u8], writer: &mut dyn Write) -> io::Result<()> {
        match self {
            Self::Logs(state) => state.feed_line(line, writer),
            Self::Tsc(state) => state.feed_line(line, writer),
            Self::Jest(state) => state.feed_line(line, writer),
            Self::Gh(state) => state.feed_line(line, writer),
        }
    }

    fn idle_flush(&mut self, writer: &mut dyn Write) -> io::Result<()> {
        match self {
            Self::Logs(state) => state.flush(writer),
            Self::Jest(state) => state.flush(writer),
            Self::Gh(state) => state.flush_pending(writer),
            Self::Tsc(_) => Ok(()),
        }
    }

    fn tick(&mut self, writer: &mut dyn Write, now: Instant) -> io::Result<()> {
        match self {
            Self::Logs(state) => state.flush_if_due(writer, now),
            _ => Ok(()),
        }
    }

    fn finish(&mut self, writer: &mut dyn Write) -> io::Result<()> {
        match self {
            Self::Logs(state) => state.flush(writer),
            Self::Jest(state) => state.flush(writer),
            Self::Gh(state) => state.finish(writer),
            Self::Tsc(_) => Ok(()),
        }
    }
}

mod github;
mod jest;
mod line;
mod logs;
mod tsc;

use github::GhState;
use jest::JestState;
use logs::LogState;
use tsc::TscState;

#[cfg(test)]
mod tests {
    use super::{MAX_FRAME_BYTES, MAX_LINE_BYTES, StreamKind, StreamSide};

    #[test]
    fn first_quiet_log_line_is_visible_while_later_repeats_can_still_coalesce() {
        use std::time::{Duration, Instant};

        let mut side = StreamSide::new(StreamKind::Logs {
            compose: false,
            docker: true,
            preserve_metadata: false,
        });
        let mut output = Vec::new();
        side.feed(b"starting\nworker ready\n", &mut output).unwrap();
        side.tick(&mut output, Instant::now() + Duration::from_millis(500))
            .unwrap();
        assert_eq!(output, b"starting\nworker ready\n");

        let later = Instant::now() + Duration::from_millis(500);
        side.feed(b"WARN retry\n", &mut output).unwrap();
        side.tick(&mut output, later).unwrap();
        side.feed(b"WARN retry\n", &mut output).unwrap();
        side.finish(&mut output).unwrap();
        assert_eq!(output, "starting\nworker ready\nWARN retry ×2\n".as_bytes());
    }

    #[test]
    fn compose_exit_keeps_other_services_compacting_in_order() {
        let mut side = StreamSide::new(StreamKind::Logs {
            compose: true,
            docker: true,
            preserve_metadata: false,
        });
        let mut output = Vec::new();
        side.feed(
            b"api-1 | ready\nworker-1 | ready\n\r\x1b[Kapi-1 exited with code 17\n",
            &mut output,
        )
        .unwrap();
        side.feed(
            b"worker-1 | ready\nworker-1 | ready\nworker-1 exited with code 0\n",
            &mut output,
        )
        .unwrap();
        side.finish(&mut output).unwrap();
        assert_eq!(output, "api-1| ready\nworker-1| ready\n\r\x1b[Kapi-1 exited with code 17\nworker-1| ready ×2\nworker-1 exited with code 0\n".as_bytes());
    }

    #[test]
    fn compose_redraws_are_not_collapsed_as_repeated_log_messages() {
        let mut side = StreamSide::new(StreamKind::Logs {
            compose: true,
            docker: true,
            preserve_metadata: false,
        });
        let mut output = Vec::new();
        side.feed(b"api  | ready\napi  | 20%\r", &mut output)
            .unwrap();
        side.feed(
            b"done  \napi  | 20%\rdone  \napi  | ok\r\napi  | ok\r\n",
            &mut output,
        )
        .unwrap();
        side.finish(&mut output).unwrap();
        assert_eq!(
            output,
            "api| ready\napi  | 20%\rdone  \napi  | 20%\rdone  \napi| ok ×2\n".as_bytes()
        );
    }

    #[test]
    fn log_lines_are_assembled_bounded_and_deduplicated() {
        let mut side = StreamSide::new(StreamKind::Logs {
            compose: false,
            docker: true,
            preserve_metadata: false,
        });
        let mut output = Vec::new();
        side.feed(b"2026-08-01 10:00:00 INFO rea", &mut output)
            .unwrap();
        side.feed(b"dy\n2026-08-01 10:00:01 INFO ready\nnext\n", &mut output)
            .unwrap();
        side.finish(&mut output).unwrap();
        assert_eq!(
            output,
            "2026-08-01 10:00:00 INFO ready ×2 until 10:00:01\nnext\n".as_bytes()
        );

        let mut side = StreamSide::new(StreamKind::Logs {
            compose: false,
            docker: false,
            preserve_metadata: false,
        });
        let mut output = Vec::new();
        side.feed(&vec![b'x'; MAX_LINE_BYTES], &mut output).unwrap();
        side.feed(b"tail\n", &mut output).unwrap();
        side.finish(&mut output).unwrap();
        assert_eq!(
            output,
            [vec![b'x'; MAX_LINE_BYTES], b"tail\n".to_vec()].concat()
        );
    }

    #[test]
    fn oversized_metadata_line_fails_open_without_inserting_a_delimiter() {
        let mut side = StreamSide::new(StreamKind::Logs {
            compose: false,
            docker: true,
            preserve_metadata: true,
        });
        let mut input = vec![b'x'; MAX_LINE_BYTES + 17];
        input.extend_from_slice(b"tail\n");
        let mut output = Vec::new();
        side.feed(&input[..MAX_LINE_BYTES], &mut output).unwrap();
        side.feed(&input[MAX_LINE_BYTES..], &mut output).unwrap();
        side.finish(&mut output).unwrap();
        assert_eq!(output, input);
    }

    #[test]
    fn tsc_watch_emits_diagnostics_and_clean_transitions() {
        let mut side = StreamSide::new(StreamKind::Tsc);
        let mut output = Vec::new();
        side.feed(
            concat!(
                "[10:00:00] Starting compilation in watch mode...\n",
                "[\x1b[90m9:03:00 AM\x1b[0m] Found 0 errors. Watching for file changes.\n",
                "9:03:01 AM - File change detected. Starting incremental compilation...\n",
                "9:03:01 AM - Found 0 errors. Watching for file changes.\n",
                "src/app.ts:1:7 - error TS2322: bad type\n",
                "        ~\n",
                "09:03:02 - Found 1 error. Watching for file changes.\n",
                "Found 0 errors. Watching for file changes.\n",
                "Found 0 errors. Watching for file changes.\n",
            )
            .as_bytes(),
            &mut output,
        )
        .unwrap();
        side.finish(&mut output).unwrap();
        assert_eq!(
            output,
            concat!(
                "clean (0 errors)\n",
                "src/app.ts:1:7 TS2322: bad type\n",
                "        ~\n",
                "09:03:02 - Found 1 error. Watching for file changes.\n",
                "clean (0 errors)\n",
            )
            .as_bytes()
        );

        let mut unknown = StreamSide::new(StreamKind::Tsc);
        let mut output = Vec::new();
        unknown
            .feed(b"Found 0 errors in cache, build failed\n", &mut output)
            .unwrap();
        unknown
            .feed(b"Found 0 errors. Watching for file changes.\n", &mut output)
            .unwrap();
        unknown.finish(&mut output).unwrap();
        assert_eq!(
            output,
            b"Found 0 errors in cache, build failed\nFound 0 errors. Watching for file changes.\n"
        );
    }

    #[test]
    fn jest_preserves_late_diagnostics_before_a_mid_line_screen_clear() {
        let mut side = StreamSide::new(StreamKind::Jest);
        let mut output = Vec::new();
        let before = b"PASS app.test.ts\nTest Suites: 1 passed, 1 total\nTests: 1 passed, 1 total\nlate failure: worker exited 17\x1b[";
        let after = b"2J\x1b[HPASS retry.test.ts\nTest Suites: 1 passed, 1 total\nTests: 1 passed, 1 total\n";
        side.feed(before, &mut output).unwrap();
        side.feed(after, &mut output).unwrap();
        side.finish(&mut output).unwrap();
        assert_eq!(output, [before.as_slice(), after].concat());
    }

    #[test]
    fn jest_frames_and_gh_jobs_only_emit_transitions() {
        let frame = concat!(
            "FAIL src/app.test.ts\n",
            "  ● works\n",
            "    Expected: 1\n",
            "    Received: 2\n",
            "Test Suites: 1 failed, 1 total\n",
            "Tests:       1 failed, 1 total\n",
        );
        let mut jest = StreamSide::new(StreamKind::Jest);
        let mut output = Vec::new();
        jest.feed(frame.as_bytes(), &mut output).unwrap();
        jest.idle_flush(&mut output).unwrap();
        jest.feed(b"\x1b[2J\x1b[H", &mut output).unwrap();
        jest.feed(frame.as_bytes(), &mut output).unwrap();
        jest.finish(&mut output).unwrap();
        assert_eq!(
            output
                .windows(b"Test Suites:".len())
                .filter(|window| *window == b"Test Suites:")
                .count(),
            1
        );

        let mut gh = StreamSide::new(StreamKind::Gh);
        let mut output = Vec::new();
        gh.feed(
            concat!(
                "JOBS\n",
                "* build (ID 123)\n",
                "  * checkout\n",
                "\n",
                "JOBS\n",
                "✓ build in 2s (ID 123)\n",
                "\n",
            )
            .as_bytes(),
            &mut output,
        )
        .unwrap();
        gh.finish(&mut output).unwrap();
        assert_eq!(output, b"build: running\nbuild: running->passed\n");
    }

    #[test]
    fn watch_frames_fail_open_before_buffers_can_grow_unbounded() {
        let mut gh = StreamSide::new(StreamKind::Gh);
        let mut compact = Vec::new();
        gh.feed(b"\x1b[31mwaiting\x1b[0m   \n", &mut compact)
            .unwrap();
        gh.finish(&mut compact).unwrap();
        assert_eq!(compact, b"waiting\n");

        let line = vec![b'x'; MAX_LINE_BYTES - 1];
        let mut input = Vec::new();
        while input.len() <= MAX_FRAME_BYTES {
            input.extend_from_slice(&line);
            input.push(b'\n');
        }

        for kind in [StreamKind::Jest, StreamKind::Gh] {
            let mut side = StreamSide::new(kind);
            let mut output = Vec::new();
            side.feed(&input, &mut output).unwrap();
            side.finish(&mut output).unwrap();
            assert_eq!(output, input);
        }
    }

    #[test]
    fn processed_lines_mark_the_side_as_compacted() {
        let mut side = StreamSide::new(StreamKind::Gh);
        assert!(!side.compacted, "a fresh side has compacted nothing");

        let mut output = Vec::new();
        side.feed(b"\x1b[31mwaiting\x1b[0m   \n", &mut output)
            .unwrap();
        side.finish(&mut output).unwrap();

        assert_eq!(output, b"waiting\n");
        assert!(side.compacted, "a rewritten line is compaction evidence");
    }

    #[test]
    fn raw_passthrough_sides_stay_uncompacted() {
        // preserve_metadata routes bytes straight through, so nothing should
        // be reported as compacted even though lines were observed.
        let mut side = StreamSide::new(StreamKind::Logs {
            compose: false,
            docker: true,
            preserve_metadata: true,
        });

        let mut output = Vec::new();
        side.feed(b"plain log line\n", &mut output).unwrap();
        side.finish(&mut output).unwrap();

        assert_eq!(output, b"plain log line\n");
        assert!(!side.compacted, "passthrough must not claim compaction");
    }

    #[test]
    fn idle_flush_compaction_is_recorded() {
        // Transitions emitted only on idle flush still count, so a stream that
        // never rewrites a line inline cannot hide its compaction.
        let mut side = StreamSide::new(StreamKind::Jest);
        let mut output = Vec::new();
        side.feed(
            b"PASS src/app.test.ts\nTest Suites: 1 passed, 1 total\n",
            &mut output,
        )
        .unwrap();
        side.idle_flush(&mut output).unwrap();
        side.finish(&mut output).unwrap();

        assert!(
            side.compacted,
            "idle-flushed transitions count as compaction"
        );
    }

    #[test]
    fn final_log_fragment_stays_separate_from_complete_repeats() {
        let mut side = StreamSide::new(StreamKind::Logs {
            compose: false,
            docker: true,
            preserve_metadata: false,
        });
        let mut output = Vec::new();
        side.feed(b"retry\nretry\nret", &mut output).unwrap();
        side.feed(b"ry  ", &mut output).unwrap();
        side.finish(&mut output).unwrap();
        assert_eq!(output, "retry ×2\nretry  ".as_bytes());
    }

    #[test]
    fn github_watch_shows_the_preamble_before_an_idle_prompt() {
        let mut side = StreamSide::new(StreamKind::Gh);
        let mut output = Vec::new();
        side.feed(b"Connecting\nToken: ", &mut output).unwrap();
        side.idle_flush(&mut output).unwrap();
        assert_eq!(output, b"Connecting\nToken: ");
        side.feed(b"ok\n", &mut output).unwrap();
        side.finish(&mut output).unwrap();
        assert_eq!(output, b"Connecting\nToken: ok\n");
    }

    #[test]
    fn idle_flush_shows_a_pending_prompt_and_keeps_its_answer_on_the_same_line() {
        // Watch modes prompt without a trailing newline; holding the partial
        // line until the next newline would hide the prompt while it waits.
        let mut side = StreamSide::new(StreamKind::Jest);
        let mut output = Vec::new();
        side.feed(b"pattern \xe2\x80\xba ", &mut output).unwrap();
        side.idle_flush(&mut output).unwrap();
        assert_eq!(output, "pattern \u{203a} ".as_bytes());

        side.feed(b"app\nPASS src/app.test.ts\n", &mut output)
            .unwrap();
        side.finish(&mut output).unwrap();
        let text = String::from_utf8(output).unwrap();
        assert!(
            text.starts_with("pattern \u{203a} app\n"),
            "the rest of the prompt line continues it verbatim: {text:?}"
        );
        assert!(text.contains("PASS src/app.test.ts"), "{text:?}");
    }
}
