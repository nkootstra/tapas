use super::{
    EvidenceClass, FilterError, FilterOutput, LogRun, StreamFilterDecision, StreamFilterInput,
    StreamFilterOutput, append_line, command_basename, data::compact_json, find_subslice,
    strip_ansi_csi as strip_ansi,
};

pub(crate) fn handles_argv(argv: &[&[u8]]) -> bool {
    crate::catalog::family_handles!(argv, crate::catalog::INFRA_FILTER_COMMANDS)
}

pub fn dispatch_streams_argv(
    argv: &[&[u8]],
    stdout: &[u8],
    stderr: &[u8],
    exit_code: i32,
    lossless: bool,
) -> Result<StreamFilterOutput, FilterError> {
    dispatch_streams_decision(StreamFilterInput::new(
        argv, stdout, stderr, exit_code, lossless,
    ))
    .map(|decision| decision.into_output(stdout, stderr))
}

pub(crate) fn dispatch_streams_decision(
    input: StreamFilterInput<'_>,
) -> Result<StreamFilterDecision, FilterError> {
    let StreamFilterInput {
        argv,
        stdout,
        stderr,
        exit_code,
        lossless,
    } = input;
    let Some(command) = argv.first().copied().map(command_basename) else {
        return Err(FilterError::InvalidInput);
    };
    if lossless || crate::invocation_policy::requests_passthrough(argv) {
        return Ok(StreamFilterDecision::Unchanged);
    }
    let arg1 = argv.get(1).copied().unwrap_or_default();
    let arg2 = argv.get(2).copied().unwrap_or_default();
    let arg3 = argv.get(3).copied().unwrap_or_default();

    if command == b"helm"
        && exit_code == 0
        && stderr.is_empty()
        && std::str::from_utf8(stdout).is_ok()
        && is_helm_table(argv)
    {
        return Ok(StreamFilterDecision::Applied(StreamFilterOutput::new(
            collapse_table(stdout),
            Vec::new(),
            EvidenceClass::PotentiallyLossy,
        )));
    }

    let gh_pending_checks = command == b"gh"
        && arg1 == b"pr"
        && arg2 == b"checks"
        && exit_code == 8
        && stderr.is_empty();
    let gh_owned_failure = command == b"gh"
        && (arg1 == b"pr" && matches!(arg2, b"view" | b"checks")
            || arg1 == b"issue" && arg2 == b"view"
            || arg1 == b"run" && arg2 == b"list");
    if command == b"curl"
        && is_single_verbose_invocation(argv)
        && matches_classic_verbose_trace(stderr)
    {
        return Ok(StreamFilterDecision::Applied(StreamFilterOutput::new(
            stdout.to_vec(),
            compact_curl(stderr),
            EvidenceClass::FactComplete,
        )));
    }
    if exit_code != 0 && (!stderr.is_empty() || gh_owned_failure) && !gh_pending_checks {
        return Ok(StreamFilterDecision::Unchanged);
    }
    if is_logs_invocation(command, argv) {
        let compose = command == b"docker-compose" || command == b"docker" && arg1 == b"compose";
        return Ok(StreamFilterDecision::compact_single_stream(
            stdout,
            stderr,
            EvidenceClass::FactComplete,
            &|stdout, stderr| compact_logs(stdout, stderr, compose),
        ));
    }

    let output = if command == b"acli"
        && argv[1..]
            .iter()
            .take_while(|argument| **argument != b"--")
            .any(|argument| *argument == b"--json" || argument.starts_with(b"--json="))
    {
        compact_json(stdout)
    } else if command == b"gh" && std::str::from_utf8(stdout).is_ok() {
        compact_gh(argv, stdout)
    } else if command == b"acli" {
        compact_acli(arg1, arg2, arg3, stdout)
    } else {
        None
    };

    Ok(output.map_or_else(
        || StreamFilterDecision::Unchanged,
        |stdout| {
            StreamFilterDecision::Applied(StreamFilterOutput::new(
                stdout,
                stderr.to_vec(),
                EvidenceClass::FactComplete,
            ))
        },
    ))
}

/// `helm list` and `helm history <release>` without options that change the
/// columns.
fn is_helm_table(argv: &[&[u8]]) -> bool {
    matches!(argv, [_, b"list"] | [_, b"history", _])
}

pub fn matches_curl_pipe(input: &[u8]) -> bool {
    matches_classic_verbose_trace(input)
}

pub fn apply_curl_pipe(input: &[u8]) -> Result<FilterOutput, FilterError> {
    if !matches_curl_pipe(input) {
        return Err(FilterError::InvalidInput);
    }
    Ok(FilterOutput::new(
        compact_curl_trace(input),
        EvidenceClass::FactComplete,
    ))
}

mod atlassian;
mod curl;
pub(super) mod dependabot;
mod github;
mod logs;
mod repeats;
mod table;

use atlassian::compact_acli;
use curl::{
    compact_curl, compact_curl_trace, is_single_verbose_invocation, matches_classic_verbose_trace,
};
use github::compact_gh;
use logs::{compact_logs, is_logs_invocation};
use table::collapse_table;
