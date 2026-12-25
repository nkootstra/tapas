pub(crate) mod boxed;
pub mod build;
pub mod data;
pub mod diagnostics;
pub mod generic;
pub mod git;
pub mod infra;
pub mod listing;
mod log_run;
pub mod package;
pub mod test_tools;
mod util;

pub(crate) use crate::catalog::command_basename_bytes as command_basename;
pub(crate) use log_run::{LogRun, fold_repeated_log_lines};
pub(crate) use util::{
    append_line, contains_any, contains_ignore_ascii_case, drop_steps, find_subslice, memchr,
    rfind_subslice, starts_with_any, strip_ansi, strip_ansi_csi, trim_ascii_end_space,
};

// Named predicates let the filters share slice::Split code instead of
// generating a different iterator type for each identical closure.
pub(crate) fn is_newline(byte: &u8) -> bool {
    *byte == b'\n'
}

pub(crate) fn is_space(byte: &u8) -> bool {
    *byte == b' '
}

fn is_blank(byte: &u8) -> bool {
    matches!(byte, b' ' | b'\t')
}

fn is_pipe(byte: &u8) -> bool {
    *byte == b'|'
}

/// Rewrites a command's stdout and stderr into the one stream to show. Passed
/// by reference so the routing around it is compiled only once.
pub(crate) type CompactStreams<'a> = dyn Fn(&[u8], &[u8]) -> Vec<u8> + 'a;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvidenceClass {
    ByteExact,
    FactComplete,
    PotentiallyLossy,
}

#[derive(Debug, Eq, PartialEq)]
pub struct FilterOutput {
    pub bytes: Vec<u8>,
    pub evidence: EvidenceClass,
}

impl FilterOutput {
    pub fn new(bytes: Vec<u8>, evidence: EvidenceClass) -> Self {
        Self { bytes, evidence }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub struct StreamFilterOutput {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub evidence: EvidenceClass,
}

#[derive(Clone, Copy)]
pub(crate) struct StreamFilterInput<'a> {
    pub(crate) argv: &'a [&'a [u8]],
    pub(crate) stdout: &'a [u8],
    pub(crate) stderr: &'a [u8],
    pub(crate) exit_code: i32,
    pub(crate) lossless: bool,
}

impl<'a> StreamFilterInput<'a> {
    pub(crate) fn new(
        argv: &'a [&'a [u8]],
        stdout: &'a [u8],
        stderr: &'a [u8],
        exit_code: i32,
        lossless: bool,
    ) -> Self {
        Self {
            argv,
            stdout,
            stderr,
            exit_code,
            lossless,
        }
    }
}

/// Internal routing result that lets dispatchers represent passthrough without
/// an owned copy of the captured streams.
pub(crate) enum StreamFilterDecision {
    /// The family recognized and owns this route, but its output must remain
    /// byte-exact instead of falling through to another filter.
    Passthrough,
    /// The family did not apply a route-specific decision. Dispatch may use
    /// the family's configured fallback behavior.
    Unchanged,
    Applied(StreamFilterOutput),
}

impl StreamFilterOutput {
    pub fn new(stdout: Vec<u8>, stderr: Vec<u8>, evidence: EvidenceClass) -> Self {
        Self {
            stdout,
            stderr,
            evidence,
        }
    }

    pub fn passthrough(stdout: &[u8], stderr: &[u8]) -> Self {
        Self::new(stdout.to_vec(), stderr.to_vec(), EvidenceClass::ByteExact)
    }

    pub(crate) fn compact_single_stream(
        stdout: &[u8],
        stderr: &[u8],
        evidence: EvidenceClass,
        compact: &CompactStreams<'_>,
    ) -> Self {
        if !stdout.is_empty() && !stderr.is_empty() {
            return Self::passthrough(stdout, stderr);
        }
        // At most one stream has bytes here; its compacted form replaces it.
        let compacted = compact(stdout, stderr);
        if stderr.is_empty() {
            Self::new(compacted, Vec::new(), evidence)
        } else {
            Self::new(Vec::new(), compacted, evidence)
        }
    }
}

impl StreamFilterDecision {
    pub(crate) fn compact_single_stream(
        stdout: &[u8],
        stderr: &[u8],
        evidence: EvidenceClass,
        compact: &CompactStreams<'_>,
    ) -> Self {
        if !stdout.is_empty() && !stderr.is_empty() {
            return Self::Unchanged;
        }
        Self::Applied(StreamFilterOutput::compact_single_stream(
            stdout, stderr, evidence, compact,
        ))
    }

    /// Compacts the stream that holds the report, stdout first. When a
    /// successful command also wrote to the other stream, that text stays as
    /// it was.
    #[inline(never)]
    pub(crate) fn compact_report(
        stdout: &[u8],
        stderr: &[u8],
        exit_code: i32,
        matches: &dyn Fn(&[u8]) -> bool,
        compact: &CompactStreams<'_>,
    ) -> Self {
        let evidence = if exit_code == 0 {
            EvidenceClass::PotentiallyLossy
        } else {
            EvidenceClass::FactComplete
        };
        if stdout.is_empty() || stderr.is_empty() {
            return Self::compact_single_stream(stdout, stderr, evidence, compact);
        }
        if exit_code != 0 {
            return Self::Unchanged;
        }
        let (stdout, stderr) = if matches(stdout) {
            (compact(stdout, b""), stderr.to_vec())
        } else if matches(stderr) {
            (stdout.to_vec(), compact(b"", stderr))
        } else {
            return Self::Unchanged;
        };
        Self::Applied(StreamFilterOutput::new(stdout, stderr, evidence))
    }

    /// The result of a filter that rewrote stdout and leaves stderr as it was.
    #[inline(never)]
    pub(crate) fn compacted(
        stdout: Vec<u8>,
        stderr: &[u8],
        evidence: EvidenceClass,
    ) -> Result<Self, FilterError> {
        Ok(Self::Applied(StreamFilterOutput::new(
            stdout,
            stderr.to_vec(),
            evidence,
        )))
    }

    pub(crate) fn into_output(self, stdout: &[u8], stderr: &[u8]) -> StreamFilterOutput {
        match self {
            Self::Passthrough | Self::Unchanged => StreamFilterOutput::passthrough(stdout, stderr),
            Self::Applied(output) => output,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FilterError {
    InvalidInput,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passthrough_decision_converts_to_byte_exact_output() {
        let output = StreamFilterDecision::Passthrough.into_output(b"stdout\0\xff", b"stderr\n");

        assert_eq!(output.stdout, b"stdout\0\xff");
        assert_eq!(output.stderr, b"stderr\n");
        assert_eq!(output.evidence, EvidenceClass::ByteExact);
    }
}
