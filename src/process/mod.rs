use std::borrow::Cow;
use std::ffi::OsString;
use std::io::{self, Write};

pub(crate) mod capture;
pub mod invocation;
mod stream;
mod unix;

pub(crate) use unix::{LaunchError, spawn_with_text_busy_retry};

use crate::filters::{EvidenceClass, StreamFilterDecision, StreamFilterInput};
use capture::CaptureMode;
use invocation::{StreamDecision, classify, classify_stream, is_raw_curl, requests_exact_output};

pub const MAX_OUTPUT_BYTES: usize = 16 * 1024 * 1024;
const INCOMPLETE_OUTPUT_DIAGNOSTIC: &[u8] =
    b"(tapas: output incomplete; descendants kept stdout/stderr open after child exit)\n";

#[derive(Clone, Copy, Debug, Default)]
pub struct RunOptions {
    pub raw: bool,
    pub explain: bool,
}

#[derive(Debug)]
pub struct RunReport {
    pub exit_code: i32,
    /// Basename of the logical command that ran, used as the key when grouping
    /// compaction metrics across invocations.
    pub command: String,
    pub input_bytes: usize,
    pub displayed_bytes: usize,
    pub diagnostic_bytes: usize,
    pub filter_name: &'static str,
    pub plugin_id: Option<String>,
    pub plugin_disposition: Option<&'static str>,
    pub evidence: EvidenceClass,
    pub capture_complete: bool,
    pub capture_overflowed: bool,
    /// Whether filtering altered the bytes that reached the caller. Inherited
    /// and passthrough runs never compact, so they report `false` even though
    /// their byte counters are populated.
    pub changed: bool,
    /// Net number of output lines the caller did not see: raw stdout and
    /// stderr lines minus displayed lines, floored at zero. Runs that never
    /// compact report zero.
    pub lines_dropped: usize,
}

/// Lines across stdout and stderr, counted the way a reader would: every
/// newline ends one, and trailing bytes without a newline form one more.
fn output_lines(streams: [&[u8]; 2]) -> usize {
    streams
        .iter()
        .map(|bytes| {
            let newlines = bytes.iter().filter(|byte| **byte == b'\n').count();
            newlines + usize::from(bytes.last().is_some_and(|byte| *byte != b'\n'))
        })
        .sum()
}

pub fn run(
    argv: &[OsString],
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
    options: RunOptions,
) -> io::Result<RunReport> {
    run_observed(argv, stdout, stderr, options, |_, _, _| {})
}

pub(crate) fn run_observed(
    argv: &[OsString],
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
    options: RunOptions,
    observe: impl FnOnce(&RunReport, &[u8], &[u8]),
) -> io::Result<RunReport> {
    let invocation = classify(argv);
    let logical = invocation.logical_argv;
    // Report the command the user asked for, not a transparent runner that was
    // unwrapped on the way to it, so metrics group under a stable key.
    let command = command_name(logical);
    let lossless = crate::environment::flag_on("TAPAS_LOSSLESS");
    let exact_output = requests_exact_output(logical);
    // Keep the outer runner visible for lifecycle decisions. A transparent
    // runner can hide a development/watch command after argv unwrapping.
    let stream = merge_stream_decisions(classify_stream(logical), classify_stream(argv));
    let stream_filtering = stream == StreamDecision::StreamFilter
        && !unix::stdout_is_tty()
        && !options.raw
        && !lossless
        && !exact_output
        && !crate::environment::flag_off("TAPAS_STREAM")
        && invocation.passthrough_reason.is_none()
        && !is_raw_curl(logical);
    if stream_filtering {
        let streamed = stream::run(argv, logical, stdout, stderr)?;
        let diagnostic_bytes = write_incomplete_diagnostic(streamed.incomplete, stderr)?;
        let report = RunReport {
            exit_code: streamed.exit_code,
            command: command.clone(),
            input_bytes: streamed.input_bytes,
            displayed_bytes: streamed.displayed_bytes + diagnostic_bytes,
            diagnostic_bytes,
            filter_name: streamed.filter_name,
            plugin_id: None,
            plugin_disposition: None,
            evidence: EvidenceClass::FactComplete,
            capture_complete: !streamed.incomplete,
            capture_overflowed: false,
            changed: streamed.changed,
            lines_dropped: streamed.lines_dropped,
        };
        return return_report(report, stderr, options.explain);
    }
    let unfiltered = options.raw
        || lossless
        || exact_output
        || invocation.passthrough_reason.is_some()
        || stream != StreamDecision::Capture
        || is_raw_curl(logical);

    if unfiltered && unix::outputs_are_tty() {
        let report = RunReport {
            exit_code: capture::run_inherited(argv)?,
            command: command.clone(),
            input_bytes: 0,
            displayed_bytes: 0,
            diagnostic_bytes: 0,
            filter_name: "passthrough",
            plugin_id: None,
            plugin_disposition: None,
            evidence: EvidenceClass::ByteExact,
            capture_complete: true,
            capture_overflowed: false,
            changed: false,
            lines_dropped: 0,
        };
        return return_report(report, stderr, options.explain);
    }

    // Route selection remains a pre-execution decision, but modes that cannot
    // dispatch plugins avoid plugin state and executable I/O entirely.
    let plugin_route = if unfiltered {
        Ok(None)
    } else {
        crate::plugins::resolve_route(argv)
    };

    let mode = if unfiltered {
        CaptureMode::Passthrough
    } else {
        CaptureMode::Buffered {
            limit: MAX_OUTPUT_BYTES,
        }
    };
    let force_c_locale = !unfiltered && command_is(logical, b"ls");
    let captured = capture::run_captured(argv, mode, force_c_locale, stdout, stderr)?;

    if captured.streamed {
        let diagnostic_bytes = write_incomplete_diagnostic(captured.incomplete, stderr)?;
        let report = RunReport {
            exit_code: captured.exit_code,
            command: command.clone(),
            input_bytes: captured.input_bytes,
            displayed_bytes: captured.input_bytes + diagnostic_bytes,
            diagnostic_bytes,
            filter_name: "passthrough",
            plugin_id: None,
            plugin_disposition: None,
            evidence: EvidenceClass::ByteExact,
            capture_complete: !captured.incomplete,
            capture_overflowed: captured.overflowed,
            changed: false,
            lines_dropped: 0,
        };
        return return_report(report, stderr, options.explain);
    }

    if captured.incomplete {
        stdout.write_all(&captured.stdout)?;
        stderr.write_all(&captured.stderr)?;
        let diagnostic_bytes = write_incomplete_diagnostic(true, stderr)?;
        let report = RunReport {
            exit_code: captured.exit_code,
            command: command.clone(),
            input_bytes: captured.input_bytes,
            displayed_bytes: captured.input_bytes + diagnostic_bytes,
            diagnostic_bytes,
            filter_name: "passthrough",
            plugin_id: None,
            plugin_disposition: None,
            evidence: EvidenceClass::ByteExact,
            capture_complete: false,
            capture_overflowed: false,
            changed: false,
            lines_dropped: 0,
        };
        return return_report(report, stderr, options.explain);
    }

    if let Ok(Some(route)) = plugin_route {
        let id = route.id().to_owned();
        let raw_lines = output_lines([&captured.stdout, &captured.stderr]);
        let dispatched = crate::plugins::dispatch(
            &route,
            argv,
            captured.exit_code,
            captured.outcome,
            &captured.stdout,
            &captured.stderr,
        );
        let plugin_transformed = matches!(dispatched, crate::plugins::Dispatch::Transformed(_));
        let (visible_stdout, visible_stderr, filter_name, evidence, plugin_disposition) =
            match dispatched {
                crate::plugins::Dispatch::Transformed(output) => (
                    output.stdout,
                    output.stderr,
                    "plugin",
                    output.evidence,
                    Some("active"),
                ),
                crate::plugins::Dispatch::Original => (
                    captured.stdout,
                    captured.stderr,
                    "passthrough",
                    EvidenceClass::ByteExact,
                    Some("fallback"),
                ),
            };
        let diagnostic_bytes = if visible_stdout.is_empty() && visible_stderr.is_empty() {
            let hint = no_output_hint(argv, captured.exit_code);
            stdout.write_all(&hint)?;
            hint.len()
        } else {
            stdout.write_all(&visible_stdout)?;
            stderr.write_all(&visible_stderr)?;
            0
        };
        let lines_dropped =
            raw_lines.saturating_sub(output_lines([&visible_stdout, &visible_stderr]));
        let report = RunReport {
            exit_code: captured.exit_code,
            command: command.clone(),
            input_bytes: captured.input_bytes,
            displayed_bytes: visible_stdout.len() + visible_stderr.len() + diagnostic_bytes,
            diagnostic_bytes,
            filter_name,
            plugin_disposition,
            plugin_id: Some(id),
            evidence,
            capture_complete: true,
            capture_overflowed: false,
            changed: plugin_transformed,
            lines_dropped,
        };
        return return_report(report, stderr, options.explain);
    }

    let (filtered, changed) = filter_finished(argv, logical, &captured, lossless);
    let (visible_stdout, visible_stderr) = (filtered.stdout.as_ref(), filtered.stderr.as_ref());

    let diagnostic_bytes = if visible_stdout.is_empty() && visible_stderr.is_empty() {
        let hint = no_output_hint(argv, captured.exit_code);
        stdout.write_all(&hint)?;
        hint.len()
    } else {
        stdout.write_all(visible_stdout)?;
        stderr.write_all(visible_stderr)?;
        0
    };
    let report = RunReport {
        exit_code: captured.exit_code,
        command,
        input_bytes: captured.input_bytes,
        displayed_bytes: visible_stdout.len() + visible_stderr.len() + diagnostic_bytes,
        diagnostic_bytes,
        filter_name: filtered.filter_name,
        plugin_id: None,
        plugin_disposition: None,
        evidence: filtered.evidence,
        capture_complete: true,
        capture_overflowed: false,
        changed,
        lines_dropped: output_lines([&captured.stdout, &captured.stderr])
            .saturating_sub(output_lines([visible_stdout, visible_stderr])),
    };
    if !unfiltered && matches!(captured.outcome, capture::CommandOutcome::Exited(_)) {
        observe(&report, &captured.stdout, &captured.stderr);
    }
    return_report(report, stderr, options.explain)
}

struct FilteredStreams<'a> {
    stdout: Cow<'a, [u8]>,
    stderr: Cow<'a, [u8]>,
    filter_name: &'static str,
    evidence: EvidenceClass,
}

type StreamMatcher = fn(&[&[u8]]) -> bool;
type StreamFilter =
    for<'a> fn(StreamFilterInput<'a>) -> Result<StreamFilterDecision, crate::filters::FilterError>;

struct StreamFilterSpec {
    name: &'static str,
    handles: StreamMatcher,
    apply: StreamFilter,
    on_unchanged: OnUnchanged,
}

#[derive(Clone, Copy)]
enum OnUnchanged {
    Continue,
    Passthrough,
}

const STREAM_FILTERS: &[StreamFilterSpec] = &[
    StreamFilterSpec {
        name: "git",
        handles: crate::filters::git::handles_argv,
        apply: crate::filters::git::dispatch_streams_decision,
        on_unchanged: OnUnchanged::Passthrough,
    },
    StreamFilterSpec {
        name: "test-tools",
        handles: crate::filters::test_tools::handles_argv,
        apply: crate::filters::test_tools::dispatch_streams_decision,
        on_unchanged: OnUnchanged::Continue,
    },
    StreamFilterSpec {
        name: "listing",
        handles: crate::filters::listing::handles_argv,
        apply: crate::filters::listing::dispatch_streams_decision,
        on_unchanged: OnUnchanged::Continue,
    },
    StreamFilterSpec {
        name: "build",
        handles: crate::filters::build::handles_argv,
        apply: crate::filters::build::dispatch_streams_decision,
        on_unchanged: OnUnchanged::Continue,
    },
    StreamFilterSpec {
        name: "package",
        handles: crate::filters::package::handles_argv,
        apply: crate::filters::package::dispatch_streams_decision,
        on_unchanged: OnUnchanged::Continue,
    },
    StreamFilterSpec {
        name: "infra",
        handles: crate::filters::infra::handles_argv,
        apply: crate::filters::infra::dispatch_streams_decision,
        on_unchanged: OnUnchanged::Continue,
    },
    StreamFilterSpec {
        name: "data",
        handles: crate::filters::data::handles_argv,
        apply: crate::filters::data::dispatch_streams_decision,
        on_unchanged: OnUnchanged::Continue,
    },
    StreamFilterSpec {
        name: "diagnostics",
        handles: crate::filters::diagnostics::handles_argv,
        apply: crate::filters::diagnostics::dispatch_streams_decision,
        on_unchanged: OnUnchanged::Continue,
    },
];

/// Filters the output of a command that ran without Tapas. `output` holds both
/// streams as the agent received them. Returns `None` when the output stays as
/// it is.
pub(crate) fn filter_agent_output(
    argv: &[OsString],
    output: Vec<u8>,
    exit_code: i32,
) -> Option<(Vec<u8>, RunReport)> {
    let invocation = classify(argv);
    let logical = invocation.logical_argv;
    if invocation.passthrough_reason.is_some()
        || requests_exact_output(logical)
        || is_raw_curl(logical)
        || crate::environment::flag_on("TAPAS_LOSSLESS")
        || merge_stream_decisions(classify_stream(logical), classify_stream(argv))
            == StreamDecision::Inherit
    {
        return None;
    }
    let captured = capture::CapturedOutput {
        input_bytes: output.len(),
        stdout: output,
        stderr: Vec::new(),
        exit_code,
        outcome: capture::CommandOutcome::Exited(exit_code),
        incomplete: false,
        streamed: false,
        overflowed: false,
    };
    let (filtered, _) = filter_finished(argv, logical, &captured, false);
    let visible = [filtered.stdout, filtered.stderr].concat();
    if visible.len() >= captured.input_bytes {
        return None;
    }
    let report = RunReport {
        exit_code,
        command: command_name(logical),
        input_bytes: captured.input_bytes,
        displayed_bytes: visible.len(),
        diagnostic_bytes: 0,
        filter_name: filtered.filter_name,
        plugin_id: None,
        plugin_disposition: None,
        evidence: filtered.evidence,
        capture_complete: true,
        capture_overflowed: false,
        changed: true,
        lines_dropped: output_lines([&captured.stdout, &[]])
            .saturating_sub(output_lines([&visible, &[]])),
    };
    Some((visible, report))
}

/// Filters captured output and tells whether that changed it. Output of a
/// failed command stays as it is when the filter may have dropped facts.
fn filter_finished<'a>(
    argv: &[OsString],
    logical: &[OsString],
    captured: &'a capture::CapturedOutput,
    lossless: bool,
) -> (FilteredStreams<'a>, bool) {
    // A transparent runner's package-install prelude belongs to the runner,
    // not the inner command's formatter.
    let is_runner = !std::ptr::eq(logical, argv);
    if is_runner && let Some(end) = runner_prelude_end(captured) {
        return filter_after_prelude(logical, captured, end, lossless);
    }
    let has_runner_prelude = is_runner
        && (crate::filters::build::has_package_prelude(&captured.stdout)
            || crate::filters::build::has_package_prelude(&captured.stderr));
    let filter_argv = if has_runner_prelude { argv } else { logical };
    let filtered = filter_captured_output(filter_argv, captured, lossless);
    let changed =
        filtered.stdout.as_ref() != captured.stdout || filtered.stderr.as_ref() != captured.stderr;
    if captured.exit_code != 0 && changed && filtered.evidence == EvidenceClass::PotentiallyLossy {
        return (passthrough_streams(captured), false);
    }
    // A rewrite that saves nothing only moves the output away from what the
    // command printed. Masked secrets in `env` output may take more room.
    let shown = filtered.stdout.len() + filtered.stderr.len();
    if changed
        && captured.input_bytes > 0
        && shown >= captured.input_bytes
        && !command_is(filter_argv, b"env")
    {
        return (passthrough_streams(captured), false);
    }
    (filtered, changed)
}

/// Where stderr's install messages end, when stdout holds the tool's own output.
fn runner_prelude_end(captured: &capture::CapturedOutput) -> Option<usize> {
    let has_prelude = crate::filters::build::has_package_prelude;
    if captured.stdout.is_empty() || has_prelude(&captured.stdout) {
        return None;
    }
    let mut end = None;
    let mut offset = 0;
    for line in captured.stderr.split_inclusive(|byte| *byte == b'\n') {
        offset += line.len();
        if has_prelude(line) {
            end = Some(offset);
        }
    }
    end
}

/// Filters what the tool printed and puts the runner's messages back unchanged.
fn filter_after_prelude<'a>(
    logical: &[OsString],
    captured: &'a capture::CapturedOutput,
    end: usize,
    lossless: bool,
) -> (FilteredStreams<'a>, bool) {
    let (prelude, stderr) = captured.stderr.split_at(end);
    let tool = capture::CapturedOutput {
        stdout: captured.stdout.clone(),
        stderr: stderr.to_vec(),
        input_bytes: captured.input_bytes - prelude.len(),
        ..*captured
    };
    let (filtered, changed) = filter_finished(logical, logical, &tool, lossless);
    if !changed {
        return (passthrough_streams(captured), false);
    }
    let filtered = FilteredStreams {
        stdout: Cow::Owned(filtered.stdout.into_owned()),
        stderr: Cow::Owned([prelude, &filtered.stderr].concat()),
        ..filtered
    };
    (filtered, true)
}

fn filter_captured_output<'a>(
    argv: &[OsString],
    captured: &'a capture::CapturedOutput,
    lossless: bool,
) -> FilteredStreams<'a> {
    filter_captured_output_with_filters(argv, captured, lossless, STREAM_FILTERS)
}

fn filter_captured_output_with_filters<'a>(
    argv: &[OsString],
    captured: &'a capture::CapturedOutput,
    lossless: bool,
    filters: &[StreamFilterSpec],
) -> FilteredStreams<'a> {
    if requests_exact_output(argv) {
        return passthrough_streams(captured);
    }

    let argv_bytes: Vec<&[u8]> = argv
        .iter()
        .map(|argument| argument.as_encoded_bytes())
        .collect();
    let input = StreamFilterInput::new(
        &argv_bytes,
        &captured.stdout,
        &captured.stderr,
        captured.exit_code,
        lossless,
    );

    for filter in filters {
        if !(filter.handles)(&argv_bytes) {
            continue;
        }
        match (filter.apply)(input) {
            Ok(StreamFilterDecision::Passthrough) => {
                return passthrough_streams(captured);
            }
            Ok(StreamFilterDecision::Applied(output)) => {
                return FilteredStreams {
                    stdout: Cow::Owned(output.stdout),
                    stderr: Cow::Owned(output.stderr),
                    filter_name: filter.name,
                    evidence: output.evidence,
                };
            }
            Ok(StreamFilterDecision::Unchanged)
                if matches!(filter.on_unchanged, OnUnchanged::Passthrough) =>
            {
                return passthrough_streams(captured);
            }
            Ok(StreamFilterDecision::Unchanged) | Err(_) => {}
        }
    }

    // `sed` or `gh pr diff` may print a file with a drawn table.
    let exact = prints_exact_text(&argv_bytes);
    let table = argv
        .first()
        .filter(|program| {
            crate::catalog::should_auto_wrap(program)
                && (!exact || command_is(argv, b"sqlite3") || command_is(argv, b"psql"))
        })
        .and_then(|_| crate::filters::boxed::compact_tables(&captured.stdout));
    let result = if let Some(bytes) = table {
        crate::pipeline::DispatchResult {
            bytes: Cow::Owned(bytes),
            filter_name: "tables",
            evidence: EvidenceClass::FactComplete,
        }
    } else if should_content_redispatch(argv) {
        crate::pipeline::filter(&captured.stdout)
    } else if exact {
        return passthrough_streams(captured);
    } else if crate::filters::generic::matches(&captured.stdout) {
        match crate::filters::generic::apply_matched(&captured.stdout) {
            Ok(output) => crate::pipeline::DispatchResult {
                bytes: Cow::Owned(output.bytes),
                filter_name: "generic",
                evidence: output.evidence,
            },
            Err(_) => crate::pipeline::DispatchResult {
                bytes: Cow::Borrowed(&captured.stdout),
                filter_name: "passthrough",
                evidence: EvidenceClass::ByteExact,
            },
        }
    } else {
        crate::pipeline::DispatchResult {
            bytes: Cow::Borrowed(&captured.stdout),
            filter_name: "passthrough",
            evidence: EvidenceClass::ByteExact,
        }
    };
    FilteredStreams {
        stdout: result.bytes,
        stderr: Cow::Borrowed(&captured.stderr),
        filter_name: result.filter_name,
        evidence: result.evidence,
    }
}

fn passthrough_streams(captured: &capture::CapturedOutput) -> FilteredStreams<'_> {
    FilteredStreams {
        stdout: Cow::Borrowed(&captured.stdout),
        stderr: Cow::Borrowed(&captured.stderr),
        filter_name: "passthrough",
        evidence: EvidenceClass::ByteExact,
    }
}

/// Whether the command shows file text or stored values, where all spacing matters:
/// `gh pr diff`, `sqlite3`, `yq`, or a reader started elsewhere, such as `ssh host 'cat file'`.
fn prints_exact_text(argv: &[&[u8]]) -> bool {
    let Some((program, args)) = argv.split_first() else {
        return false;
    };
    let subcommand = args.first().copied().unwrap_or_default();
    let action = args.get(1).copied().unwrap_or_default();
    let exact = match crate::catalog::command_basename_bytes(program) {
        b"gh" => {
            subcommand == b"api"
                || matches!((subcommand, action), (b"pr", b"diff") | (b"gist", b"view"))
        }
        b"helm" => matches!(subcommand, b"template" | b"show" | b"get"),
        b"kubectl" => subcommand == b"describe",
        b"aws" => (subcommand, action) == (b"s3", b"cp"),
        b"sqlite3" | b"psql" | b"yq" => true,
        _ => false,
    };
    let is_reader = |word: &[u8]| {
        matches!(
            crate::catalog::command_basename_bytes(word),
            b"cat" | b"sed" | b"awk" | b"head" | b"tail" | b"bat" | b"diff"
        )
    };
    exact
        || args.iter().any(|argument| {
            argument
                .split(|byte| byte.is_ascii_whitespace() || b";|&('\"".contains(byte))
                .any(is_reader)
        })
}

fn command_is(argv: &[OsString], expected: &[u8]) -> bool {
    argv.first()
        .and_then(|program| crate::catalog::command_basename(program))
        .is_some_and(|name| name.as_encoded_bytes() == expected)
}

fn merge_stream_decisions(logical: StreamDecision, outer: StreamDecision) -> StreamDecision {
    match (logical, outer) {
        (StreamDecision::StreamFilter, _) | (_, StreamDecision::StreamFilter) => {
            StreamDecision::StreamFilter
        }
        (StreamDecision::Inherit, _) | (_, StreamDecision::Inherit) => StreamDecision::Inherit,
        _ => StreamDecision::Capture,
    }
}

fn should_content_redispatch(argv: &[OsString]) -> bool {
    argv.first()
        .and_then(|command| crate::catalog::command_basename(command.as_os_str()))
        .is_some_and(|command| matches!(command.as_encoded_bytes(), b"sh" | b"bash" | b"zsh"))
        && argv.iter().any(|argument| argument == "-c")
        && !argv.iter().any(|argument| {
            matches!(
                argument.as_encoded_bytes(),
                b"-i" | b"--interactive" | b"-l" | b"--login"
            )
        })
}

fn write_incomplete_diagnostic(incomplete: bool, stderr: &mut dyn Write) -> io::Result<usize> {
    if !incomplete {
        return Ok(0);
    }
    stderr.write_all(INCOMPLETE_OUTPUT_DIAGNOSTIC)?;
    Ok(INCOMPLETE_OUTPUT_DIAGNOSTIC.len())
}

fn return_report(
    report: RunReport,
    stderr: &mut dyn Write,
    explain: bool,
) -> io::Result<RunReport> {
    if explain {
        write_explain(&report, stderr)?;
    }
    Ok(report)
}

fn write_explain(report: &RunReport, stderr: &mut dyn Write) -> io::Result<()> {
    let omitted = report.input_bytes.saturating_sub(
        report
            .displayed_bytes
            .saturating_sub(report.diagnostic_bytes),
    );
    let saved = omitted
        .saturating_mul(100)
        .checked_div(report.input_bytes)
        .unwrap_or(0);
    let plugin = report.plugin_id.as_deref().unwrap_or("none");
    let disposition = report.plugin_disposition.unwrap_or("none");
    writeln!(
        stderr,
        "\n(tapas explain: filter={} plugin={} disposition={} raw={} displayed={} omitted={} diagnostics={} saved={}% exit={} history=not-recorded)",
        report.filter_name,
        plugin,
        disposition,
        report.input_bytes,
        report.displayed_bytes,
        omitted,
        report.diagnostic_bytes,
        saved,
        report.exit_code,
    )
}

fn command_name(argv: &[OsString]) -> String {
    argv.first()
        .and_then(|program| crate::catalog::command_basename(program.as_os_str()))
        .map_or_else(String::new, |program| {
            program.to_string_lossy().into_owned()
        })
}

fn no_output_hint(argv: &[OsString], exit_code: i32) -> Vec<u8> {
    let command = argv
        .first()
        .and_then(|program| crate::catalog::command_basename(program.as_os_str()))
        .map_or(b"command".as_slice(), |name| name.as_encoded_bytes());
    let bytes: Vec<&[u8]> = argv.iter().map(|word| word.as_encoded_bytes()).collect();
    if exit_code == 0
        && command == b"git"
        && let Some(subcommand @ (&b"status" | &b"diff")) =
            bytes.get(crate::filters::git::subcommand_index(&bytes))
    {
        let mut hint = b"(tapas: no changes; git ".to_vec();
        hint.extend_from_slice(subcommand);
        hint.extend_from_slice(b" exited 0 with no output)\n");
        return hint;
    }
    let mut hint = b"(tapas: ".to_vec();
    hint.extend_from_slice(command);
    hint.extend_from_slice(b" exited ");
    hint.extend_from_slice(exit_code.to_string().as_bytes());
    hint.extend_from_slice(b" with no output)\n");
    hint
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recognizes_family(_: &[&[u8]]) -> bool {
        true
    }

    fn claims_route(
        _: StreamFilterInput<'_>,
    ) -> Result<StreamFilterDecision, crate::filters::FilterError> {
        Ok(StreamFilterDecision::Passthrough)
    }

    fn declines_route(
        _: StreamFilterInput<'_>,
    ) -> Result<StreamFilterDecision, crate::filters::FilterError> {
        Ok(StreamFilterDecision::Unchanged)
    }

    #[test]
    fn route_owned_passthrough_prevents_generic_fallback_byte_exact() {
        let table = b"NAME       STATUS\nservice-a  running\n".repeat(300);
        assert!(crate::filters::generic::matches(&table));
        let captured = capture::CapturedOutput {
            stdout: table.clone(),
            stderr: b"retained diagnostic\n".to_vec(),
            exit_code: 0,
            outcome: capture::CommandOutcome::Exited(0),
            incomplete: false,
            streamed: false,
            overflowed: false,
            input_bytes: table.len() + b"retained diagnostic\n".len(),
        };
        let unchanged_family = StreamFilterSpec {
            name: "recognized-family",
            handles: recognizes_family,
            apply: declines_route,
            on_unchanged: OnUnchanged::Continue,
        };
        let argv = [OsString::from("recognized")];

        let unchanged =
            filter_captured_output_with_filters(&argv, &captured, false, &[unchanged_family]);

        assert_eq!(unchanged.filter_name, "generic");
        assert_ne!(unchanged.stdout.as_ref(), captured.stdout);

        let owning_family = StreamFilterSpec {
            name: "recognized-family",
            handles: recognizes_family,
            apply: claims_route,
            on_unchanged: OnUnchanged::Continue,
        };

        let filtered =
            filter_captured_output_with_filters(&argv, &captured, false, &[owning_family]);

        assert_eq!(filtered.filter_name, "passthrough");
        assert_eq!(filtered.evidence, EvidenceClass::ByteExact);
        assert_eq!(filtered.stdout.as_ref(), captured.stdout);
        assert_eq!(filtered.stderr.as_ref(), captured.stderr);
    }

    #[test]
    fn empty_git_output_is_reported_as_no_changes_only_for_status_and_diff() {
        // Long-form `git status` never reaches this hint -- it always prints `On branch
        // ...`, so the filter always emits a line. Cleanliness is stated there instead.
        // The porcelain forms and `git diff` do degenerate to genuinely empty output.
        let argv = [OsString::from("git"), OsString::from("diff")];
        assert_eq!(
            no_output_hint(&argv, 0),
            b"(tapas: no changes; git diff exited 0 with no output)\n".to_vec()
        );

        let argv = [OsString::from("git"), OsString::from("status")];
        assert_eq!(
            no_output_hint(&argv, 0),
            b"(tapas: no changes; git status exited 0 with no output)\n".to_vec()
        );

        // Everything else falls through to the generic shape, which claims only that
        // nothing was printed -- not that nothing exists.
        let argv = [OsString::from("git"), OsString::from("log")];
        assert_eq!(
            no_output_hint(&argv, 0),
            b"(tapas: git exited 0 with no output)\n".to_vec()
        );

        // A non-zero exit never claims "no changes"; the command may simply have failed.
        let argv = [OsString::from("git"), OsString::from("diff")];
        assert_eq!(
            no_output_hint(&argv, 1),
            b"(tapas: git exited 1 with no output)\n".to_vec()
        );
    }
}
