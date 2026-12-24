use super::{
    EvidenceClass, FilterError, FilterOutput, StreamFilterDecision, StreamFilterInput,
    StreamFilterOutput, command_basename, find_subslice, is_newline, strip_ansi,
};

pub(crate) fn handles_argv(argv: &[&[u8]]) -> bool {
    crate::catalog::family_handles!(argv, crate::catalog::DATA_FILTER_COMMANDS)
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
    if argv.is_empty() {
        return Err(FilterError::InvalidInput);
    }
    let command = command_basename(argv[0]);
    let aws_table_route = command == b"aws" && table::aws_requests_table(argv);
    if lossless || crate::invocation_policy::requests_passthrough(argv) && !aws_table_route {
        return Ok(StreamFilterDecision::Unchanged);
    }

    if command == b"aws" && exit_code == 0 && aws_table_route && table::matches_aws_table(stdout) {
        return StreamFilterDecision::compacted(
            table::compact_aws_table(stdout),
            stderr,
            EvidenceClass::PotentiallyLossy,
        );
    }
    if command == b"psql"
        && exit_code == 0
        && table::is_psql_table_route(argv)
        && table::matches_psql_table(stdout)
    {
        return StreamFilterDecision::compacted(
            table::compact_psql_table(stdout),
            stderr,
            EvidenceClass::PotentiallyLossy,
        );
    }

    if matches!(command, b"pup" | b"acli") && exit_code != 0 {
        return Ok(StreamFilterDecision::Unchanged);
    }
    let wants_json = matches!(command, b"jq" | b"pup" | b"acli")
        || command == b"gh" && gh_wants_data_output(argv);
    if wants_json
        && stderr.is_empty()
        && let Some(compact) = compact_json(stdout)
    {
        return Ok(StreamFilterDecision::Applied(StreamFilterOutput::new(
            compact,
            Vec::new(),
            EvidenceClass::PotentiallyLossy,
        )));
    }

    if command == b"pup" && matches_pup_table(stdout) {
        return StreamFilterDecision::compacted(
            compact_pup_table(stdout),
            stderr,
            EvidenceClass::PotentiallyLossy,
        );
    }

    // File readers are byte-exact: an agent reading a file needs its exact
    // bytes. Function-body elision is an explicit opt-in, and no other filter
    // (including the generic fallback) may touch file content.
    if matches!(command, b"cat" | b"bat" | b"batcat") {
        if !crate::environment::flag_on(CAT_OUTLINE_ENV) {
            return Ok(StreamFilterDecision::Passthrough);
        }
        return Ok(outline_file_read(argv, stdout, stderr, exit_code)
            .map_or(StreamFilterDecision::Passthrough, |output| {
                StreamFilterDecision::Applied(output)
            }));
    }

    if command == b"sqlite3" && matches_sqlite_table(stdout) {
        return StreamFilterDecision::compacted(
            compact_sqlite_table(stdout),
            stderr,
            EvidenceClass::PotentiallyLossy,
        );
    }

    if is_columnar_command(argv) && matches_columnar(stdout) {
        return StreamFilterDecision::compacted(
            compact_columnar(stdout),
            stderr,
            EvidenceClass::PotentiallyLossy,
        );
    }

    Ok(StreamFilterDecision::Unchanged)
}

/// Tables of `docker ps`, `docker images`, `docker compose ps` and
/// `kubectl get`, recognised by their header alone.
pub fn matches_container_pipe(input: &[u8]) -> bool {
    matches_columnar(input)
        && input
            .split(is_newline)
            .find(|line| !line.trim_ascii().is_empty())
            .is_some_and(|header| {
                header.starts_with(b"CONTAINER ID ")
                    || header.starts_with(b"REPOSITORY ")
                    || header.starts_with(b"NAME ") && find_subslice(header, b" STATUS").is_some()
            })
}

pub fn apply_container_pipe(input: &[u8]) -> Result<FilterOutput, FilterError> {
    Ok(FilterOutput::new(
        compact_columnar(input),
        EvidenceClass::PotentiallyLossy,
    ))
}

/// Environment flag that opts `cat`, `bat` and `batcat` into function-body
/// elision. Without it, file readers pass their output through unchanged.
pub const CAT_OUTLINE_ENV: &str = "TAPAS_CAT_OUTLINE";

/// The opt-in outline of a file read: source files with function bodies
/// replaced by `// ... (N lines)` markers. Returns `None` when the read is
/// not a plain read of a recognised source file, so the caller keeps the
/// original bytes.
pub fn outline_file_read(
    argv: &[&[u8]],
    stdout: &[u8],
    stderr: &[u8],
    exit_code: i32,
) -> Option<StreamFilterOutput> {
    let command = command_basename(argv.first()?);
    if crate::invocation_policy::requests_passthrough(argv) || stdout.len() <= 512 {
        return None;
    }
    let (compact, stderr) = match command {
        b"cat" => (compact_cat(stdout, argv)?, stderr.to_vec()),
        b"bat" | b"batcat"
            if exit_code == 0
                && stderr.is_empty()
                && std::str::from_utf8(stdout).is_ok()
                && bat_is_plain(argv) =>
        {
            (compact_cat(stdout, argv)?, Vec::new())
        }
        _ => return None,
    };
    Some(StreamFilterOutput::new(
        compact,
        stderr,
        EvidenceClass::PotentiallyLossy,
    ))
}

fn bat_is_plain(argv: &[&[u8]]) -> bool {
    argv.len() <= 2
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Language {
    Rust,
    Zig,
    Go,
    Python,
    TypeScript,
    JavaScript,
    Java,
    Cpp,
    Ruby,
    Data,
    Unknown,
}

mod cat;
mod exact;
mod json;
mod table;

use cat::compact_cat;
use exact::gh_wants_data_output;
pub use exact::{sigil_rle, ws_rle};
pub(crate) use json::compact_json;
use table::{
    compact_columnar, compact_pup_table, compact_sqlite_table, is_columnar_command,
    matches_columnar, matches_pup_table, matches_sqlite_table,
};
