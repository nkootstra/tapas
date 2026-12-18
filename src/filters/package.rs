use std::cell::LazyCell;

use super::{
    EvidenceClass, FilterError, FilterOutput, StreamFilterDecision, StreamFilterInput,
    StreamFilterOutput, append_line, byte_after_lines, command_basename, find_subslice,
    starts_with_any, strip_ansi, trim_ascii_end_space as trim_end,
};

const TREE_PREFIXES: &[&[u8]] = &[
    b"\xe2\x94\x9c\xe2\x94\x80\xe2\x94\x80 ",
    b"\xe2\x94\x94\xe2\x94\x80\xe2\x94\x80 ",
    b"\xe2\x94\x9c\xe2\x94\x80\xe2\x94\xac ",
    b"\xe2\x94\x94\xe2\x94\x80\xe2\x94\xac ",
    b"\xe2\x94\x9c\xe2\x94\x80 ",
    b"\xe2\x94\x94\xe2\x94\x80 ",
];

pub(crate) fn handles_argv(argv: &[&[u8]]) -> bool {
    crate::catalog::filter_family_handles(argv, crate::catalog::PACKAGE_FILTER_COMMANDS)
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
    let arg1 = argv.get(1).copied().unwrap_or_default();
    let arg2 = argv.get(2).copied().unwrap_or_default();
    let uv_list = command == b"uv" && arg1 == b"pip" && arg2 == b"list";
    if lossless || std::str::from_utf8(stdout).is_err() || std::str::from_utf8(stderr).is_err() {
        return Ok(if uv_list {
            StreamFilterDecision::Passthrough
        } else {
            StreamFilterDecision::Unchanged
        });
    }

    // Own the fallback too: generic whitespace folding can change editable paths.
    if uv_list {
        if exit_code == 0
            && matches!(&argv[3..], [] | [b"--system"])
            && let Some(rows) = pip::compact_uv_list(stdout)
        {
            return Ok(StreamFilterDecision::Applied(StreamFilterOutput::new(
                rows,
                stderr.to_vec(),
                EvidenceClass::FactComplete,
            )));
        }
        return Ok(StreamFilterDecision::Passthrough);
    }

    let pnpm_route = (command == b"pnpm").then(|| pnpm::classify(argv));
    if pnpm_route == Some(pnpm::Route::Exact)
        || crate::invocation_policy::requests_passthrough(argv)
            && !pnpm_route.is_some_and(pnpm::Route::is_human)
    {
        return Ok(StreamFilterDecision::Unchanged);
    }
    if pnpm_route.is_some_and(pnpm::Route::is_human) {
        if exit_code != 0 {
            return Ok(StreamFilterDecision::Unchanged);
        }
        let compacted = match pnpm_route {
            Some(pnpm::Route::List) => tree::compact_pnpm_list(stdout),
            Some(pnpm::Route::Outdated) => pnpm::compact_outdated(stdout),
            _ => None,
        };
        return Ok(compacted.map_or(StreamFilterDecision::Unchanged, |stdout| {
            let evidence = if pnpm_route == Some(pnpm::Route::List) {
                EvidenceClass::PotentiallyLossy
            } else {
                EvidenceClass::FactComplete
            };
            StreamFilterDecision::Applied(StreamFilterOutput::new(
                stdout,
                stderr.to_vec(),
                evidence,
            ))
        }));
    }
    // Searched only when a decision needs it: most successful runs settle on
    // a cheaper install marker first.
    let recognized_error =
        LazyCell::new(|| has_package_error_marker(stdout) || has_package_error_marker(stderr));
    if exit_code != 0 && !stderr.is_empty() && !*recognized_error {
        return Ok(StreamFilterDecision::Unchanged);
    }

    let package_tree_route = command == b"bun" && arg1 == b"pm" && arg2 == b"ls"
        || command == b"npm" && matches!(arg1, b"ls" | b"list")
        || command == b"yarn" && arg1 == b"list";
    if package_tree_route && matches_package_tree(stdout) {
        return Ok(StreamFilterDecision::Applied(StreamFilterOutput::new(
            compact_package_tree(stdout, b""),
            stderr.to_vec(),
            EvidenceClass::PotentiallyLossy,
        )));
    }

    let js_install_route = matches!(command, b"npm" | b"pnpm" | b"yarn" | b"bun")
        && matches!(arg1, b"install" | b"i" | b"ci" | b"add" | b"remove" | b"rm");
    let composer_route = command == b"composer"
        && matches!(
            arg1,
            b"install" | b"require" | b"update" | b"upgrade" | b"remove" | b"create-project"
        );
    if (js_install_route || composer_route)
        && (matches_npm_install(stdout) || matches_npm_install(stderr) || *recognized_error)
    {
        // A Composer solver failure states the conflict in `Problem N` blocks
        // that the install allowlist does not retain; keep the stream whole.
        if composer_route && (has_composer_conflict(stdout) || has_composer_conflict(stderr)) {
            return Ok(StreamFilterDecision::Unchanged);
        }
        let evidence = if exit_code == 0 {
            EvidenceClass::PotentiallyLossy
        } else {
            EvidenceClass::FactComplete
        };
        return Ok(StreamFilterDecision::compact_single_stream(
            stdout,
            stderr,
            evidence,
            compact_npm_install,
        ));
    }

    let pip_command = matches!(command, b"pip" | b"pip3");
    if pip_command && exit_code != 0 {
        return Ok(StreamFilterDecision::Unchanged);
    }
    let pip_table_route = pip_command && matches!(arg1, b"list" | b"outdated");
    if pip_table_route {
        return Ok(StreamFilterDecision::Applied(StreamFilterOutput::new(
            compact_pip_table(stdout, b""),
            stderr.to_vec(),
            EvidenceClass::FactComplete,
        )));
    }
    let pip_install_route = pip_command && matches!(arg1, b"install" | b"download" | b"wheel");
    if pip_install_route
        && (looks_like_pip_install(stdout) || looks_like_pip_install(stderr) || *recognized_error)
    {
        let evidence = if exit_code == 0 {
            EvidenceClass::PotentiallyLossy
        } else {
            EvidenceClass::FactComplete
        };
        return Ok(StreamFilterDecision::compact_single_stream(
            stdout,
            stderr,
            evidence,
            compact_pip,
        ));
    }

    let uv_route = command == b"uv"
        && (matches!(arg1, b"sync" | b"add" | b"remove" | b"lock" | b"tree")
            || arg1 == b"pip" && matches!(arg2, b"install" | b"sync" | b"compile"));
    if exit_code == 0 && uv_route && matches_uv_output(stdout, stderr) {
        return Ok(StreamFilterDecision::compact_single_stream(
            stdout,
            stderr,
            EvidenceClass::PotentiallyLossy,
            compact_uv,
        ));
    }

    Ok(StreamFilterDecision::Unchanged)
}

/// Reports whether a line, ignoring surrounding whitespace, starts with
/// `Problem ` and a digit. Searches for `Problem ` across the whole input and
/// checks only the lines that hold it.
fn has_composer_conflict(input: &[u8]) -> bool {
    let mut from = 0;
    while let Some(found) = find_subslice(&input[from..], b"Problem ") {
        let at = from + found;
        let indent = input[..at]
            .iter()
            .rev()
            .take_while(|byte| **byte != b'\n' && byte.is_ascii_whitespace())
            .count();
        let line_start = at - indent;
        if (line_start == 0 || input[line_start - 1] == b'\n')
            && input.get(at + 8).is_some_and(u8::is_ascii_digit)
        {
            return true;
        }
        from = at + 1;
    }
    false
}

fn matches_uv_output(stdout: &[u8], stderr: &[u8]) -> bool {
    [stdout, stderr].into_iter().any(|input| {
        input.split(|byte| *byte == b'\n').any(|line| {
            let line = trim_end(line);
            [
                b"Resolved ".as_slice(),
                b"Prepared ",
                b"Installed ",
                b"Uninstalled ",
                b"Audited ",
                b"error:",
                b"warning:",
            ]
            .iter()
            .any(|prefix| line.starts_with(prefix))
                || matches!(line.trim_ascii_start().first(), Some(b'+' | b'-'))
                    && find_subslice(line, b"==").is_some()
                || TREE_PREFIXES.iter().any(|prefix| line.starts_with(prefix))
        })
    })
}

fn compact_uv(stdout: &[u8], stderr: &[u8]) -> Vec<u8> {
    let mut output = Vec::new();
    for input in [stdout, stderr] {
        for raw in input.split(|byte| *byte == b'\n') {
            let line = trim_end(raw);
            if line.is_empty() {
                continue;
            }
            if [
                b"Resolved ".as_slice(),
                b"Prepared ",
                b"Installed ",
                b"Uninstalled ",
                b"Audited ",
                b"error:",
                b"warning:",
            ]
            .iter()
            .any(|prefix| line.starts_with(prefix))
                || matches!(line.trim_ascii_start().first(), Some(b'+' | b'-'))
                || TREE_PREFIXES.iter().any(|prefix| line.starts_with(prefix))
            {
                append_line(&mut output, line);
            }
        }
    }
    output
}

pub fn matches_pipe(input: &[u8]) -> bool {
    matches_npm_install(input)
}

/// Pipe dispatch calls this only after `matches_pipe` accepted the input.
pub fn apply_pipe(input: &[u8]) -> Result<FilterOutput, FilterError> {
    Ok(FilterOutput::new(
        compact_npm_install(input, b""),
        EvidenceClass::PotentiallyLossy,
    ))
}

mod bun_yarn;
mod exact;
mod npm;
mod npm_install;
mod pip;
mod pnpm;
mod tree;

use npm::{has_package_error_marker, matches_package_tree};
use npm_install::compact_npm_install;
use pip::{compact_pip, compact_pip_table, looks_like_pip_install, matches_npm_install};
use tree::compact_package_tree;

#[cfg(test)]
mod tests {
    use super::has_composer_conflict;

    #[test]
    fn composer_conflict_matches_per_line_scan() {
        fn per_line(input: &[u8]) -> bool {
            input.split(|byte| *byte == b'\n').any(|raw| {
                raw.trim_ascii()
                    .strip_prefix(b"Problem ")
                    .is_some_and(|rest| rest.first().is_some_and(u8::is_ascii_digit))
            })
        }
        const PIECES: [&[u8]; 8] = [b"Problem ", b"1", b"x", b" ", b"\t", b"\r", b"\n", b"P"];
        let mut state = 0x6c07_8965_u32;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        for _ in 0..20_000 {
            let input: Vec<u8> = (0..next() % 12)
                .flat_map(|_| PIECES[next() as usize % PIECES.len()].iter().copied())
                .collect();
            assert_eq!(
                has_composer_conflict(&input),
                per_line(&input),
                "input {:?}",
                String::from_utf8_lossy(&input)
            );
        }
    }
}
