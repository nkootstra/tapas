use super::{
    EvidenceClass, FilterError, StreamFilterDecision, StreamFilterInput, StreamFilterOutput,
    command_basename,
};

mod ansible;
mod biome;
pub(super) mod checks;
pub(super) mod codeql;
mod concise;
mod findings;
mod golangci_lint;
mod in_script;
mod lint;
mod mypy;
mod plan;
mod precommit;
mod prettier;
mod rubocop;
mod ruff;

use ansible::classify_ansible;
use biome::classify_biome;
pub(in crate::filters) use biome::{compact_biome_diagnostics, has_biome_report};
pub(super) use concise::compact_runs;
use concise::{
    classify_compiler, classify_concise, classify_markdownlint, classify_pyright,
    classify_shellcheck, classify_ty, classify_yamllint,
};
use findings::Findings;
use golangci_lint::classify_golangci_lint;
pub(super) use in_script::compact_lint_reports;
use lint::{compact_lint, lint_reports_findings, matches_lint};
pub(in crate::filters) use lint::{compact_lint_rows, has_lint_totals};
use mypy::classify_mypy;
use plan::{compact_plan, plan_command};
pub(super) use precommit::compact_hooks;
use precommit::{compact_precommit, matches_precommit};
use prettier::{compact_prettier, matches_prettier};
use rubocop::classify_rubocop;
pub(in crate::filters) use rubocop::count_new_cops;
use ruff::classify_ruff;

pub(super) enum RecognizedStream {
    Diagnostics(Vec<u8>),
    Clean(Vec<u8>),
}

pub(super) fn split_location(line: &[u8], require_column: bool) -> Option<(&[u8], &[u8], &[u8])> {
    for separator in line
        .iter()
        .enumerate()
        .filter_map(|(index, byte)| (*byte == b':' && index > 0).then_some(index))
    {
        let line_number = &line[separator + 1..];
        let line_digits = line_number
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        if line_digits == 0 || line_number.get(line_digits) != Some(&b':') {
            continue;
        }

        let after_line = &line_number[line_digits + 1..];
        let column_digits = after_line
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        if column_digits > 0 && after_line.get(column_digits) == Some(&b':') {
            let location_end = separator + 1 + line_digits + 1 + column_digits;
            return Some((
                &line[..separator],
                &line[separator + 1..location_end],
                &line[location_end + 1..],
            ));
        }
        if !require_column {
            let location_end = separator + 1 + line_digits;
            return Some((
                &line[..separator],
                &line[separator + 1..location_end],
                after_line,
            ));
        }
    }
    None
}

/// Shortens the errors and warnings of a C or C++ compiler in the output of a
/// build tool. Returns `None` when there are none.
pub(crate) fn compact_compiler_reports(input: &[u8]) -> Option<Vec<u8>> {
    match classify_compiler(input)? {
        RecognizedStream::Diagnostics(output) => Some(output),
        _ => None,
    }
}

pub(crate) fn handles_argv(argv: &[&[u8]]) -> bool {
    crate::catalog::family_handles!(argv, crate::catalog::DIAGNOSTICS_FILTER_COMMANDS)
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
    let Some(command) = argv.first().copied().map(command_basename) else {
        return Err(FilterError::InvalidInput);
    };
    if lossless || crate::invocation_policy::requests_passthrough(argv) {
        return Ok(StreamFilterDecision::Passthrough);
    }

    // These rewrite a report only when every line of it is understood. The
    // flag marks a tool whose silent success means nothing was found.
    type Classify = fn(&[u8]) -> Option<RecognizedStream>;
    let strict: Option<(bool, Classify)> = match command {
        b"mypy" => Some((false, classify_mypy)),
        b"ruff" => Some((false, classify_ruff)),
        b"golangci-lint" if argv.get(1).copied() == Some(b"run") => {
            Some((true, classify_golangci_lint))
        }
        b"golangci-lint" => return Ok(StreamFilterDecision::Passthrough),
        b"biome" if biome_default_report(argv) => Some((false, classify_biome)),
        // Biome never prints eslint's stylish format; other reporters stay exact.
        b"biome" => return Ok(StreamFilterDecision::Passthrough),
        b"rubocop" => Some((false, classify_rubocop)),
        b"flake8" | b"pylint" | b"oxlint" => Some((false, classify_concise)),
        b"pyright" | b"basedpyright" => Some((false, classify_pyright)),
        b"ansible-playbook" => Some((false, classify_ansible)),
        b"yamllint" => Some((false, classify_yamllint)),
        b"markdownlint" | b"markdownlint-cli2" => Some((false, classify_markdownlint)),
        b"ty" => Some((false, classify_ty)),
        b"cc" | b"c++" | b"gcc" | b"g++" | b"clang" | b"clang++" => {
            Some((false, classify_compiler))
        }
        b"shellcheck" => Some((
            false,
            if stdout.starts_with(b"\nIn ") || stdout.starts_with(b"\x1b") {
                classify_shellcheck
            } else {
                classify_concise
            },
        )),
        _ => None,
    };
    if let Some((empty_success_is_clean, classify)) = strict {
        let new_cops = (command == b"rubocop").then(|| count_new_cops(stderr));
        return Ok(strict_route(
            stdout,
            new_cops.flatten().as_deref().unwrap_or(stderr),
            exit_code,
            empty_success_is_clean,
            classify,
        ));
    }

    if matches!(command, b"terraform" | b"tofu") {
        if !matches!(
            plan_command(argv),
            Some(b"plan" | b"apply" | b"destroy" | b"refresh" | b"show" | b"init" | b"validate")
        ) || argv.contains(&b"-json".as_slice())
        {
            return Ok(StreamFilterDecision::Unchanged);
        }
        // An error on stderr follows the plan or progress on stdout.
        return Ok(StreamFilterDecision::Applied(StreamFilterOutput::new(
            compact_plan(stdout),
            compact_plan(stderr),
            EvidenceClass::FactComplete,
        )));
    }

    type Compact = fn(&[u8], &[u8]) -> Vec<u8>;
    let output: Option<(Compact, EvidenceClass)> = match command {
        // A failing run with no recognizable findings (a crash or config
        // error) stays as-is rather than collapsing to "lint ok".
        b"eslint" | b"stylelint"
            if (matches_lint(stdout) || matches_lint(stderr))
                && (exit_code == 0 || lint_reports_findings(stdout, stderr)) =>
        {
            Some((compact_lint, EvidenceClass::FactComplete))
        }
        b"pre-commit" | b"prek" if matches_precommit(stdout) || matches_precommit(stderr) => {
            Some((
                |stdout, stderr| {
                    let hooks = compact_precommit(stdout, stderr);
                    super::test_tools::compact_script_streams(&hooks, b"")
                        .map_or(hooks, |[hooks, _]| hooks)
                },
                EvidenceClass::FactComplete,
            ))
        }
        b"prettier"
            if prettier_status_mode(argv)
                && (matches_prettier(stdout) || matches_prettier(stderr)) =>
        {
            Some((compact_prettier, EvidenceClass::FactComplete))
        }
        _ => None,
    };

    Ok(output.map_or_else(
        || StreamFilterDecision::Unchanged,
        |(compact, evidence)| {
            StreamFilterDecision::compact_single_stream(stdout, stderr, evidence, &compact)
        },
    ))
}

fn prettier_status_mode(argv: &[&[u8]]) -> bool {
    argv.iter()
        .skip(1)
        .any(|argument| matches!(*argument, b"--check" | b"-c" | b"--write" | b"-w"))
}

/// `biome check|lint|format|ci` with the default reporter. Other reporters
/// (json, github, summary, …) are machine or already-compact output.
fn biome_default_report(argv: &[&[u8]]) -> bool {
    matches!(
        argv.get(1).copied(),
        Some(b"check" | b"lint" | b"format" | b"ci")
    ) && !argv[2..]
        .iter()
        .any(|argument| argument.starts_with(b"--reporter"))
}

fn strict_route(
    stdout: &[u8],
    stderr: &[u8],
    exit_code: i32,
    empty_success_is_clean: bool,
    classify: fn(&[u8]) -> Option<RecognizedStream>,
) -> StreamFilterDecision {
    if std::str::from_utf8(stdout).is_err()
        || std::str::from_utf8(stderr).is_err()
        || looks_structured(stdout)
        || looks_structured(stderr)
    {
        return StreamFilterDecision::Passthrough;
    }

    let stdout_recognized = classify(stdout);
    let stderr_recognized = classify(stderr);
    let has_diagnostics = matches!(stdout_recognized, Some(RecognizedStream::Diagnostics(_)))
        || matches!(stderr_recognized, Some(RecognizedStream::Diagnostics(_)));
    let has_recognized = stdout_recognized.is_some() || stderr_recognized.is_some();

    if exit_code != 0 && !has_diagnostics {
        return StreamFilterDecision::Passthrough;
    }
    if !has_recognized {
        if empty_success_is_clean && exit_code == 0 && stdout.is_empty() && stderr.is_empty() {
            return StreamFilterDecision::Applied(StreamFilterOutput::new(
                Vec::new(),
                Vec::new(),
                EvidenceClass::FactComplete,
            ));
        }
        return StreamFilterDecision::Passthrough;
    }

    StreamFilterDecision::Applied(StreamFilterOutput::new(
        recognized_or_original(stdout_recognized, stdout),
        recognized_or_original(stderr_recognized, stderr),
        EvidenceClass::FactComplete,
    ))
}

fn recognized_or_original(recognized: Option<RecognizedStream>, original: &[u8]) -> Vec<u8> {
    match recognized {
        Some(RecognizedStream::Diagnostics(output) | RecognizedStream::Clean(output)) => output,
        None => original.to_vec(),
    }
}

fn looks_structured(input: &[u8]) -> bool {
    let input = input.trim_ascii_start();
    input.starts_with(b"{")
        // `[WARNING]: …` is a message of Ansible, not JSON.
        || input.starts_with(b"[") && !input.get(1).is_some_and(u8::is_ascii_uppercase)
        || input.starts_with(b"<")
        || input.starts_with(b"---")
        || input.starts_with(b"%YAML")
        || input.starts_with(b"::error")
        || input.starts_with(b"::warning")
        || input.starts_with(b"::notice")
        || input.starts_with(b"##vso[task.logissue")
}
