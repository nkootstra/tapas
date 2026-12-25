use super::{
    EvidenceClass, FilterError, FilterOutput, StreamFilterDecision, StreamFilterInput,
    StreamFilterOutput, append_line, command_basename, contains_any, find_subslice, generic,
    strip_ansi,
};
use crate::signals::Signals;

type Gate = fn(Signals) -> bool;
type Matcher = fn(&[u8]) -> bool;
type Apply = fn(&[u8], &[u8]) -> Option<Vec<u8>>;

/// Each matcher accepts only input holding one of its gate's signal needles,
/// so a matcher whose signal is absent can be skipped without changing which
/// filter applies.
const PIPE_FILTERS: &[(Gate, Matcher, Apply)] = &[
    (Signals::cargo_test, matches_cargo_test, apply_cargo_test),
    (Signals::jest, matches_jest, apply_jest),
    (Signals::js_test, matches_js_test, apply_js_test),
    (Signals::tsc, matches_tsc, apply_tsc),
    (Signals::go_test, matches_go_test, apply_go_test),
    (Signals::pytest, matches_pytest, apply_pytest),
];

pub(crate) fn handles_argv(argv: &[&[u8]]) -> bool {
    let Some(command) = argv.first().copied().map(command_basename) else {
        return false;
    };
    let arg1 = argv.get(1).copied().unwrap_or_default();
    if matches!(
        command,
        b"nextest" | b"phpunit" | b"phpstan" | b"pest" | b"rspec" | b"unittest"
    ) || command == b"artisan" && arg1 == b"test"
        || command == b"cargo" && arg1 == b"nextest" && argv.get(2) == Some(&b"run".as_slice())
        || command == b"dotnet" && arg1 == b"test"
        || command == b"rails" && crate::process::invocation::is_rails_test(arg1)
    {
        return true;
    }
    if !crate::catalog::family_handles!(argv, crate::catalog::TEST_TOOLS_FILTER_COMMANDS) {
        return false;
    }
    matches!(
        command,
        b"pytest"
            | b"jest"
            | b"vitest"
            | b"mocha"
            | b"tsc"
            | b"vue-tsc"
            | b"svelte-check"
            | b"astro"
            | b"ctest"
            | b"playwright"
    ) || command == b"cargo" && arg1 == b"test"
        || command == b"go" && arg1 == b"test"
        || command == b"node" && arg1 == b"--test"
        || is_script_runner(command)
        || matches!(command, b"turbo" | b"composer")
}

fn is_script_runner(command: &[u8]) -> bool {
    matches!(command, b"npm" | b"pnpm" | b"yarn" | b"bun")
}

/// Shortens the output of a failed script that can run any tools. Drops only
/// what those tools print about passing work, and repeats.
pub(crate) fn compact_failed_output(input: &[u8]) -> Vec<u8> {
    let tasks = script::compact_turbo(input).or_else(|| script::compact_pnpm(input));
    generic::fold_repeated_lines(&compact_tools(tasks.as_deref().unwrap_or(input)))
}

/// Shortens both streams of a script or a build tool that can run any tools.
/// Returns `None` when neither holds a report that can be shorter.
pub(crate) fn compact_script_streams(stdout: &[u8], stderr: &[u8]) -> Option<[Vec<u8>; 2]> {
    let script = Script::detect(&[stdout, stderr]);
    let mut output = [stdout, stderr].map(|stream| compact_tools_of(script, stream));
    if deno::has_report(stdout) {
        output[1] = deno::without_progress(&output[1]);
    }
    (output[0] != stdout || output[1] != stderr).then_some(output)
}

fn compact_tools(input: &[u8]) -> Vec<u8> {
    compact_tools_of(Script::detect(&[input]), input)
}

fn compact_tools_of(script: Script, input: &[u8]) -> Vec<u8> {
    // First, so the filters below see what the failed step of an image build ran.
    let image = docker::compact_in_script(input);
    let mut output = go::compact_reports(&script.compact(image.as_deref().unwrap_or(input)));
    for compact in [
        nextest::compact,
        dotnet::compact_in_script,
        java::compact_in_script,
        maven_script::compact_in_script,
        apple::compact_in_script,
        apt::compact_in_script,
        pip::compact_in_script,
        installs::compact_in_script,
        diagnostics::compact_hooks,
        diagnostics::count_new_cops,
        sphinx::compact_in_script,
        codeql::compact_in_script,
        phpunit::compact,
        phpstan::compact,
        deno::compact,
        ruby::compact_in_script,
        catalog_routes::compact_ctest_in_script,
        catalog_routes::compact_browser_downloads,
        dependabot::compact_in_script,
    ] {
        if let Some(compacted) = compact(&output) {
            output = compacted;
        }
    }
    if cargo::matches_cargo_test(&output) || cargo::has_progress(&output) {
        output = cargo::compact(&output);
    }
    for compact in [
        // Finds the feature combinations that printed nothing but cargo's progress.
        checks::compact_in_script,
        diagnostics::compact_lint_reports,
        diagnostics::compact_runs,
        pytest::compact_passed,
        pytest::compact_failed,
        traceback::compact_repeated,
        backtrace::compact,
    ] {
        if let Some(compacted) = compact(&output) {
            output = compacted;
        }
    }
    output
}

pub fn matches(input: &[u8]) -> bool {
    PIPE_FILTERS.iter().any(|(_, matches, _)| matches(input))
}

pub fn apply_matched(input: &[u8]) -> Result<FilterOutput, FilterError> {
    try_apply_matched(input)?.ok_or(FilterError::InvalidInput)
}

pub(crate) fn try_apply_matched(input: &[u8]) -> Result<Option<FilterOutput>, FilterError> {
    try_apply_gated(input, None)
}

/// Like `try_apply_matched`, but skips the matchers whose signal `signals`
/// does not hold.
pub(crate) fn try_apply_signaled(
    input: &[u8],
    signals: Signals,
) -> Result<Option<FilterOutput>, FilterError> {
    try_apply_gated(input, Some(signals))
}

fn try_apply_gated(
    input: &[u8],
    signals: Option<Signals>,
) -> Result<Option<FilterOutput>, FilterError> {
    Ok(PIPE_FILTERS.iter().find_map(|(gate, matches, apply)| {
        (signals.is_none_or(*gate) && matches(input))
            .then(|| apply(input, b""))
            .flatten()
            .map(|bytes| FilterOutput::new(bytes, EvidenceClass::FactComplete))
    }))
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
    let command = command_basename(argv[0]);
    let arg1 = argv.get(1).copied().unwrap_or_default();
    if nextest::route(argv) {
        if lossless
            || !streams_are_utf8(stdout, stderr)
            || crate::invocation_policy::requests_passthrough(argv)
        {
            return Ok(StreamFilterDecision::Passthrough);
        }
        return Ok(compact_owned_streams(stdout, stderr, nextest::compact));
    }
    if command == b"unittest" {
        if lossless || crate::invocation_policy::requests_passthrough(argv) {
            return Ok(StreamFilterDecision::Passthrough);
        }
        return Ok(compact_owned_streams(stdout, stderr, unittest::compact));
    }
    if matches!(
        command,
        b"phpunit" | b"phpstan" | b"pest" | b"artisan" | b"composer"
    ) {
        if lossless
            || !streams_are_utf8(stdout, stderr)
            || crate::invocation_policy::requests_passthrough(argv)
        {
            return Ok(StreamFilterDecision::Passthrough);
        }
        return Ok(
            match compact_owned_streams(stdout, stderr, |input| {
                phpunit::compact(input).or_else(|| phpstan::compact(input))
            }) {
                // Composer also installs packages, which another filter shortens.
                StreamFilterDecision::Passthrough if command == b"composer" => {
                    StreamFilterDecision::Unchanged
                }
                decision => decision,
            },
        );
    }
    if command == b"rails" {
        if lossless || !crate::process::invocation::is_rails_test(arg1) {
            return Ok(StreamFilterDecision::Passthrough);
        }
        return Ok(compact_ruby_tests(stdout, stderr));
    }
    if command == b"rspec" {
        if lossless
            || !streams_are_utf8(stdout, stderr)
            || crate::invocation_policy::requests_passthrough(argv)
            || !rspec::human_route(argv)
        {
            return Ok(StreamFilterDecision::Passthrough);
        }
        return Ok(compact_owned_streams(stdout, stderr, rspec::compact));
    }
    if command == b"dotnet" && arg1 == b"test" {
        if lossless
            || !streams_are_utf8(stdout, stderr)
            || crate::invocation_policy::requests_passthrough(argv)
        {
            return Ok(StreamFilterDecision::Passthrough);
        }
        let (short_stdout, short_stderr) = dotnet::compact(stdout, stderr);
        let nothing_left = short_stdout.is_empty() && short_stderr.is_empty();
        let unchanged = short_stdout == stdout && short_stderr == stderr;
        return Ok(if nothing_left || unchanged {
            StreamFilterDecision::Passthrough
        } else {
            StreamFilterDecision::Applied(StreamFilterOutput::new(
                short_stdout,
                short_stderr,
                EvidenceClass::FactComplete,
            ))
        });
    }
    if command == b"playwright" && arg1 == b"install" && !lossless {
        // `--with-deps` installs system packages first.
        return Ok(match compact_script_streams(stdout, stderr) {
            Some([stdout, stderr]) => StreamFilterDecision::Applied(StreamFilterOutput::new(
                stdout,
                stderr,
                EvidenceClass::FactComplete,
            )),
            None => StreamFilterDecision::Unchanged,
        });
    }
    if command == b"playwright" && arg1 == b"test" {
        let report = strip_ansi(stdout);
        if lossless
            || crate::invocation_policy::requests_passthrough(argv)
            || !catalog_routes::playwright_route(argv)
            || !streams_are_utf8(stdout, stderr)
            || !catalog_routes::matches_playwright(&report)
        {
            return Ok(StreamFilterDecision::Passthrough);
        }
        return StreamFilterDecision::compacted(
            catalog_routes::compact_playwright(&report),
            stderr,
            EvidenceClass::FactComplete,
        );
    }
    if lossless
        || std::str::from_utf8(stdout).is_err()
        || std::str::from_utf8(stderr).is_err()
        || crate::invocation_policy::requests_passthrough(argv)
    {
        return Ok(StreamFilterDecision::Unchanged);
    }
    let script_test = arg1 == b"test" && is_script_runner(command);

    if exit_code == 0
        && command == b"ctest"
        && catalog_routes::ctest_route(argv)
        && catalog_routes::matches_ctest(stdout, stderr)
    {
        return Ok(StreamFilterDecision::compact_report(
            stdout,
            stderr,
            exit_code,
            &|input| catalog_routes::matches_ctest(input, b""),
            &catalog_routes::compact_ctest,
        ));
    }

    if command == b"ctest" && exit_code != 0 {
        return match catalog_routes::compact_ctest_in_script(stdout) {
            Some(bytes) => {
                StreamFilterDecision::compacted(bytes, stderr, EvidenceClass::FactComplete)
            }
            None => Ok(StreamFilterDecision::Unchanged),
        };
    }

    if command == b"pytest" {
        if let Some(bytes) = pytest::compact_session(stdout, exit_code, !stderr.is_empty()) {
            return StreamFilterDecision::compacted(bytes, stderr, EvidenceClass::FactComplete);
        }
        if !stream_matches(stdout, stderr, matches_pytest) {
            return Ok(StreamFilterDecision::Unchanged);
        }
        if exit_code != 0
            && pytest::requests_sources(argv)
            && let Some(report) = pytest::compact_above_failures(stdout)
        {
            return StreamFilterDecision::compacted(report, stderr, EvidenceClass::FactComplete);
        }
        if exit_code != 0 && !stderr.is_empty() && matches_pytest(stdout) {
            // Plugins and the interpreter write warnings beside the report.
            return Ok(match apply_pytest(stdout, b"") {
                Some(bytes) if pytest::has_failure(&bytes) => StreamFilterDecision::Applied(
                    StreamFilterOutput::new(bytes, stderr.to_vec(), EvidenceClass::FactComplete),
                ),
                _ => StreamFilterDecision::Passthrough,
            });
        }
        // Preserve the full report when there is no safe pytest summary.
        return Ok(
            match apply_test_compaction(stdout, stderr, exit_code, matches_pytest, apply_pytest) {
                StreamFilterDecision::Unchanged => StreamFilterDecision::Passthrough,
                // Something other than a test made the run fail.
                StreamFilterDecision::Applied(output)
                    if exit_code != 0
                        && !pytest::has_failure(&output.stdout)
                        && !pytest::has_failure(&output.stderr) =>
                {
                    StreamFilterDecision::Passthrough
                }
                decision => decision,
            },
        );
    }
    if command == b"cargo" && arg1 == b"test" {
        if !stream_matches(stdout, stderr, matches_cargo_test) {
            return Ok(StreamFilterDecision::Unchanged);
        }
        // Cargo reports on stderr and the tests report on stdout.
        return Ok(compact_owned_streams(stdout, stderr, |stream| {
            Some(cargo::compact(stream))
        }));
    }
    if is_script_runner(command) || command == b"turbo" {
        if let Some(bytes) = script::compact_turbo(stdout).or_else(|| script::compact_pnpm(stdout))
        {
            return StreamFilterDecision::compacted(bytes, stderr, EvidenceClass::FactComplete);
        }
        // The short report of a passed run needs all of the output.
        let js_report = script_test
            && exit_code == 0
            && (stream_matches(stdout, stderr, matches_jest)
                || stream_matches(stdout, stderr, matches_js_test));
        if !js_report {
            let tools = compact_script_streams(stdout, stderr);
            if exit_code == 0 && (tools.is_some() || !super::build::is_js_build(argv)) {
                let [out, err] = tools
                    .as_ref()
                    .map_or([stdout, stderr], |[out, err]| [out, err]);
                if let Some([out, err]) = super::build::sum_up_script_chunks(out, err) {
                    return Ok(StreamFilterDecision::Applied(StreamFilterOutput::new(
                        out,
                        err,
                        EvidenceClass::PotentiallyLossy,
                    )));
                }
            }
            return Ok(match tools {
                Some([stdout, stderr]) => StreamFilterDecision::Applied(StreamFilterOutput::new(
                    stdout,
                    stderr,
                    EvidenceClass::FactComplete,
                )),
                None => StreamFilterDecision::Unchanged,
            });
        }
    }
    let jest = (matches!(command, b"jest" | b"vitest") || script_test)
        && stream_matches(stdout, stderr, matches_jest);
    let js_test = !jest
        && (script_test || command == b"mocha" || (command == b"node" && arg1 == b"--test"))
        && stream_matches(stdout, stderr, matches_js_test);
    if exit_code != 0 && (jest || js_test) {
        // Vitest prints its totals on one stream and the failures on the other.
        let compact = if jest { jest::compact } else { compact_js_test };
        return Ok(changed_streams(stdout, stderr, compact));
    }
    if command == b"go" && arg1 == b"test" && stream_matches(stdout, stderr, matches_go_test) {
        let keep_text = go::selects_tests(argv);
        let compact = |stream: &[u8]| {
            // Build errors are on the other stream, which stays as it is.
            if matches_go_test(stream) {
                go::compact(stream, keep_text)
            } else {
                stream.to_vec()
            }
        };
        let decision = changed_streams(stdout, stderr, compact);
        return Ok(match &decision {
            StreamFilterDecision::Applied(output)
                if exit_code != 0
                    && ![&output.stdout, &output.stderr]
                        .iter()
                        .any(|stream| go::has_failure(stream)) =>
            {
                StreamFilterDecision::Unchanged
            }
            _ => decision,
        });
    }
    let compact: Option<(Matcher, Apply)> = if jest {
        Some((matches_jest, apply_jest))
    } else if js_test {
        Some((matches_js_test, apply_js_test))
    } else if matches!(command, b"tsc" | b"vue-tsc" | b"svelte-check" | b"astro")
        && stream_matches(stdout, stderr, matches_tsc)
    {
        Some((matches_tsc, apply_tsc))
    } else {
        None
    };

    Ok(compact.map_or_else(
        || StreamFilterDecision::Unchanged,
        |(matches, compact)| apply_test_compaction(stdout, stderr, exit_code, matches, compact),
    ))
}

/// The names of the first tests, and how many there are.
fn name_tests(mut tests: Vec<Vec<u8>>) -> Vec<u8> {
    const NAMED: usize = 3;
    let count = tests.len();
    tests.sort_unstable();
    tests.dedup();
    let mut names = tests[..tests.len().min(NAMED)].join(&b", "[..]);
    if tests.len() > NAMED {
        names.extend_from_slice(b", ...");
    }
    if count > 1 {
        names.extend_from_slice(format!(" ({count} tests)").as_bytes());
    }
    names
}

fn changed_streams(
    stdout: &[u8],
    stderr: &[u8],
    compact: impl Fn(&[u8]) -> Vec<u8>,
) -> StreamFilterDecision {
    let output = StreamFilterOutput::new(
        compact(stdout),
        compact(stderr),
        EvidenceClass::FactComplete,
    );
    if output.stdout == stdout && output.stderr == stderr {
        StreamFilterDecision::Unchanged
    } else {
        StreamFilterDecision::Applied(output)
    }
}

/// Compacts the stream holding the report and keeps the other as it is. A
/// failing run that wrote to both is left alone: its cause may be in either.
fn apply_test_compaction(
    stdout: &[u8],
    stderr: &[u8],
    exit_code: i32,
    matches: Matcher,
    compact: Apply,
) -> StreamFilterDecision {
    if exit_code != 0 && !stdout.is_empty() && !stderr.is_empty() {
        return StreamFilterDecision::Unchanged;
    }
    let in_stdout = matches(stdout);
    let report = if in_stdout { stdout } else { stderr };
    let Some(bytes) = compact(report, b"") else {
        return StreamFilterDecision::Unchanged;
    };
    let (stdout, stderr) = if in_stdout {
        (bytes, stderr.to_vec())
    } else {
        (stdout.to_vec(), bytes)
    };
    StreamFilterDecision::Applied(StreamFilterOutput::new(
        stdout,
        stderr,
        EvidenceClass::FactComplete,
    ))
}

fn stream_matches(stdout: &[u8], stderr: &[u8], matcher: fn(&[u8]) -> bool) -> bool {
    matcher(stdout) || matcher(stderr)
}

fn streams_are_utf8(stdout: &[u8], stderr: &[u8]) -> bool {
    std::str::from_utf8(stdout).is_ok() && std::str::from_utf8(stderr).is_ok()
}

/// Compacts each stream that holds a report. The other one, often warnings,
/// stays as it is.
/// The Minitest and RSpec runs that a Ruby task runner starts.
pub(super) fn compact_ruby_tests(stdout: &[u8], stderr: &[u8]) -> StreamFilterDecision {
    compact_owned_streams(stdout, stderr, ruby::compact_in_script)
}

fn compact_owned_streams(
    stdout: &[u8],
    stderr: &[u8],
    compact: fn(&[u8]) -> Option<Vec<u8>>,
) -> StreamFilterDecision {
    let (short_stdout, short_stderr) = (compact(stdout), compact(stderr));
    if short_stdout.is_none() && short_stderr.is_none() {
        return StreamFilterDecision::Passthrough;
    }
    let output = StreamFilterOutput::new(
        short_stdout.unwrap_or_else(|| stdout.to_vec()),
        short_stderr.unwrap_or_else(|| stderr.to_vec()),
        EvidenceClass::FactComplete,
    );
    if output.stdout.is_empty() && output.stderr.is_empty() {
        // Nothing but progress: showing it beats showing nothing.
        return StreamFilterDecision::Passthrough;
    }
    StreamFilterDecision::Applied(output)
}

mod backtrace;
pub(super) mod cargo;
mod catalog_routes;
mod deno;
mod go;
mod javascript;
mod jest;
mod nextest;
mod phpstan;
mod phpunit;
mod pytest;
mod rspec;
mod ruby;
mod script;
mod svelte_check;
mod traceback;
mod tsc;
mod unittest;

use super::build::{apple, docker, dotnet, java, maven_script, sphinx};
use super::diagnostics::{self, checks, codeql};
use super::infra::dependabot;
use super::package::{apt, installs, pip};
use cargo::{apply_cargo_test, matches_cargo_test};
use go::{apply_go_test, matches_go_test};
use javascript::{apply_js_test, compact_js_test, matches_js_test};
use jest::{apply_jest, matches_jest};
use pytest::{apply_pytest, matches_pytest};
use script::Script;
use tsc::{apply_tsc, matches_tsc};

#[cfg(test)]
mod tests {
    use super::{PIPE_FILTERS, Signals};

    /// `try_apply_signaled` skips a matcher whose gate is false, which is only
    /// sound if the matcher never accepts input without its signal.
    #[test]
    fn pipe_matchers_accept_only_input_with_their_signal() {
        let mut inputs: Vec<Vec<u8>> = [
            "test result: ok. 3 passed",
            "running 3 tests",
            "Test Suites: 1 passed",
            "Test Files  2 passed",
            "Tests: 3 passed",
            "x\nTests: 3 passed",
            "  3 passing (5ms)",
            "  1 failing",
            "# tests 3\n# pass 3",
            "\u{2139} tests 3\n\u{2139} pass 3",
            "src/a.ts(1,2): error TS2322: bad",
            "Found 0 errors.",
            "Found 2 errors in 1 file.",
            "=== RUN   TestA",
            "--- FAIL: TestA (0.00s)",
            "--- PASS: TestA (0.00s)",
            "BenchmarkA-8 100 10 ns/op",
            "x\nBenchmarkA-8 100 10 ns/op",
            "=== FUZZ  FuzzA",
            "ok  \texample.com/a\t0.1s",
            "x\nok  \texample.com/a\t0.1s",
            "FAIL\texample.com/a\t0.1s",
            "x\nFAIL\texample.com/a\t0.1s",
            "=== test session starts ===",
            "=== 3 passed in 0.1s ===",
            "=== 1 failed in 0.1s ===",
            "collected 3 items",
        ]
        .iter()
        .map(|input| input.as_bytes().to_vec())
        .collect();
        let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/regression/fixtures");
        for entry in std::fs::read_dir(fixtures).expect("fixtures directory") {
            let path = entry.expect("fixture entry").path();
            if path.is_file() {
                inputs.push(std::fs::read(path).expect("fixture"));
            }
        }
        let mut accepted = vec![0; PIPE_FILTERS.len()];
        for input in &inputs {
            let signals = Signals::compute(input);
            for (index, (gate, matches, _)) in PIPE_FILTERS.iter().enumerate() {
                if matches(input) {
                    accepted[index] += 1;
                    assert!(
                        gate(signals),
                        "matcher {index} accepts input without its signal: {}",
                        String::from_utf8_lossy(&input[..input.len().min(200)])
                    );
                }
            }
        }
        assert!(accepted.iter().all(|count| *count > 0), "{accepted:?}");
    }
}
