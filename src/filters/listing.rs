use super::{
    EvidenceClass, FilterError, FilterOutput, StreamFilterDecision, StreamFilterInput,
    StreamFilterOutput, command_basename, find_subslice,
};
use crate::filters::is_newline;

pub(crate) fn handles_argv(argv: &[&[u8]]) -> bool {
    crate::catalog::family_handles!(argv, crate::catalog::LISTING_FILTER_COMMANDS)
        || argv
            .first()
            .is_some_and(|command| matches!(command_basename(command), b"diff" | b"head" | b"tail"))
}

pub fn matches(input: &[u8]) -> bool {
    matches_tree(input) || matches_ls_long(input) || matches_find_ls(input) || matches_du(input)
}

pub fn apply_matched(input: &[u8]) -> Result<FilterOutput, FilterError> {
    try_apply_matched(input)?.ok_or(FilterError::InvalidInput)
}

pub(crate) fn try_apply_matched(input: &[u8]) -> Result<Option<FilterOutput>, FilterError> {
    if matches_tree(input) {
        return Ok(Some(FilterOutput::new(
            apply_tree_pipe(input),
            EvidenceClass::FactComplete,
        )));
    }
    if matches_ls_long(input) {
        let bytes = apply_ls_long(input).ok_or(FilterError::InvalidInput)?;
        return Ok(Some(FilterOutput::new(
            bytes,
            EvidenceClass::PotentiallyLossy,
        )));
    }
    if matches_find_ls(input) {
        return Ok(Some(FilterOutput::new(
            apply_find_ls(input),
            EvidenceClass::PotentiallyLossy,
        )));
    }
    if matches_du(input) {
        return Ok(Some(FilterOutput::new(
            apply_du(input, true),
            EvidenceClass::PotentiallyLossy,
        )));
    }
    Ok(None)
}

pub fn dispatch_streams_argv(
    argv: &[&[u8]],
    stdout: &[u8],
    stderr: &[u8],
    _exit_code: i32,
    lossless: bool,
) -> Result<StreamFilterOutput, FilterError> {
    dispatch_streams_decision(StreamFilterInput::new(
        argv, stdout, stderr, _exit_code, lossless,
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
    if matches!(command_basename(argv[0]), b"diff" | b"head" | b"tail") {
        return Ok(direct::dispatch(input));
    }
    if lossless || crate::invocation_policy::requests_passthrough(argv) {
        return Ok(StreamFilterDecision::Unchanged);
    }
    let command = command_basename(argv[0]);
    if command == b"grep" {
        let compact = if exit_code == 0 && stderr.is_empty() && std::str::from_utf8(stdout).is_ok()
        {
            grep::compact(argv, stdout)
        } else {
            None
        };
        // Generic filtering would collapse whitespace in paths and hits.
        return Ok(compact.unwrap_or(StreamFilterDecision::Passthrough));
    }
    if command == b"find" {
        if matches_find_plain(stdout) {
            return StreamFilterDecision::compacted(
                apply_find_plain(stdout, find_has_type_file(argv)),
                stderr,
                EvidenceClass::PotentiallyLossy,
            );
        }
        return Ok(StreamFilterDecision::Unchanged);
    }
    if command == b"tree" {
        if !matches_tree(stdout) {
            return Ok(StreamFilterDecision::Unchanged);
        }
        let Some(compact) = apply_tree_compact(stdout) else {
            return Ok(StreamFilterDecision::Unchanged);
        };
        return StreamFilterDecision::compacted(compact, stderr, EvidenceClass::PotentiallyLossy);
    }
    if command == b"ls" {
        let compact = if matches_ls_long(stdout) {
            apply_ls_long(stdout)
        } else {
            apply_ls_plain(stdout, ls_wants_columns(argv))
        };
        let Some(compact) = compact else {
            return Ok(StreamFilterDecision::Unchanged);
        };
        return StreamFilterDecision::compacted(compact, stderr, EvidenceClass::PotentiallyLossy);
    }
    if command == b"du" {
        if du::lists_all_files(argv) {
            if exit_code == 0
                && stderr.is_empty()
                && let Some(bytes) = du::compact_all(stdout)
            {
                return Ok(StreamFilterDecision::Applied(StreamFilterOutput::new(
                    bytes,
                    Vec::new(),
                    EvidenceClass::FactComplete,
                )));
            }
            return Ok(StreamFilterDecision::Passthrough);
        }
        if !matches_du(stdout) {
            return Ok(StreamFilterDecision::Unchanged);
        }
        return StreamFilterDecision::compacted(
            apply_du(stdout, du_has_summarize(argv)),
            stderr,
            EvidenceClass::PotentiallyLossy,
        );
    }
    if command == b"wc" {
        return StreamFilterDecision::compacted(
            apply_wc(stdout, b""),
            stderr,
            EvidenceClass::FactComplete,
        );
    }
    if command == b"env" && env_is_listing(argv) {
        return StreamFilterDecision::compacted(
            apply_env(stdout, b""),
            stderr,
            EvidenceClass::PotentiallyLossy,
        );
    }
    if command == b"rg" {
        if rg_is_file_mode(argv) && matches_rg_files(stdout) {
            return StreamFilterDecision::compacted(
                apply_rg_files(stdout),
                stderr,
                EvidenceClass::FactComplete,
            );
        }
        if matches_rg_pattern(stdout) || starts_with_context(stdout) {
            if !rg::numbered_matches(argv) {
                return Ok(StreamFilterDecision::Passthrough);
            }
            return StreamFilterDecision::compacted(
                apply_rg_pattern(stdout),
                stderr,
                EvidenceClass::FactComplete,
            );
        }
        if exit_code == 0
            && stderr.is_empty()
            && let Some(decision) = rg::plain_files(argv, stdout)
        {
            return Ok(decision);
        }
        // Generic filtering would collapse whitespace in the matching lines.
        return Ok(StreamFilterDecision::Passthrough);
    }
    Ok(StreamFilterDecision::Unchanged)
}

pub(crate) fn groups_grep_hits(argv: &[&[u8]]) -> bool {
    grep::numbered(argv) == Some(true)
}

/// Whether every hit of a search has its line number after its path, so that
/// `group_hits` can shorten part of its output without seeing the command.
pub(crate) fn has_numbered_hits(argv: &[&[u8]]) -> bool {
    !crate::invocation_policy::requests_passthrough(argv)
        && match command_basename(argv[0]) {
            b"grep" => grep::numbered(argv).is_some(),
            b"rg" => rg::numbered_matches(argv) && !rg_is_file_mode(argv),
            _ => false,
        }
}

pub(crate) fn group_hits(input: &[u8]) -> Vec<u8> {
    apply_rg_pattern(input)
}

/// Below this many matching lines a search is returned unchanged:
/// it is cheap to read, and agents often want every hit.
const MIN_SEARCH_LINES: usize = 200;

// Only shorten consecutive paths verified against sorted file operands.
// The match itself can contain arbitrary colons and whitespace.
fn explicit_paths(input: &[u8], paths: &[&[u8]]) -> Option<StreamFilterDecision> {
    if !crate::filters::generic::matches(input)
        || input
            .iter()
            .any(|b| b.is_ascii_control() && !matches!(b, b'\n' | b'\t'))
    {
        return None;
    }
    let mut bytes = Vec::with_capacity(input.len());
    let mut previous = b"".as_slice();
    let mut lines = input.split_inclusive(is_newline).peekable();
    while let Some(line) = lines.next() {
        let (path, hit) = line.split_at(line.iter().position(|b| *b == b':')?);
        if path != previous {
            if path.is_empty() || paths.binary_search(&path).is_err() {
                return None;
            }
            bytes.extend_from_slice(path);
            previous = path;
        }
        bytes.extend_from_slice(hit);
        let mut count = 1usize;
        while lines.next_if_eq(&line).is_some() {
            count += 1;
        }
        if count > 1 {
            bytes.truncate(bytes.trim_ascii_end().len());
            bytes.extend_from_slice(format!(" ×{count}\n").as_bytes());
        }
    }
    Some(StreamFilterDecision::Applied(StreamFilterOutput::new(
        bytes,
        Vec::new(),
        EvidenceClass::FactComplete,
    )))
}

mod direct;
mod du;
mod find;
mod grep;
mod ls;
mod pipe;
mod rg;
mod shell;
mod tree;
mod tree_pipe;

use du::{apply_du, matches_du};
use find::{apply_find_ls, apply_find_plain, find_has_type_file, matches_find_plain};
use ls::{apply_ls_plain, ls_wants_columns};
use pipe::{apply_ls_long, matches_find_ls, matches_ls_long, matches_tree};
use rg::{
    apply_rg_files, apply_rg_pattern, matches_rg_files, matches_rg_pattern, rg_is_file_mode,
    starts_with_context,
};
use shell::{apply_env, apply_wc, du_has_summarize, env_is_listing};
use tree::apply_tree_compact;
use tree_pipe::apply_tree_pipe;
