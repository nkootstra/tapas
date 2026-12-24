use crate::filters::{is_newline, starts_with_any};

pub(super) fn matches_go_test(input: &[u8]) -> bool {
    find_subslice(input, b"=== RUN").is_some()
        || find_subslice(input, b"--- FAIL:").is_some()
        || find_subslice(input, b"--- PASS:").is_some()
        || input.starts_with(b"Benchmark")
        || find_subslice(input, b"\nBenchmark").is_some()
        || find_subslice(input, b"=== FUZZ").is_some()
        || input.starts_with(b"ok  \t")
        || find_subslice(input, b"\nok  \t").is_some()
        || input.starts_with(b"FAIL\t")
        || find_subslice(input, b"\nFAIL\t").is_some()
}

pub(super) fn apply_go_test(stdout: &[u8], stderr: &[u8]) -> Option<Vec<u8>> {
    let mut output = Vec::with_capacity(stdout.len() + stderr.len());
    let mut has_benchmark_or_fuzz = false;
    scan_go_test(stdout, &mut output, &mut has_benchmark_or_fuzz);
    scan_go_test(stderr, &mut output, &mut has_benchmark_or_fuzz);
    let has_failure = find_subslice(&output, b"--- FAIL:").is_some()
        || find_subslice(&output, b"FAIL\t").is_some();
    if has_benchmark_or_fuzz || has_failure {
        Some(output)
    } else if has_go_success(stdout) || has_go_success(stderr) {
        Some(b"all tests passed\n".to_vec())
    } else {
        None
    }
}

fn has_go_success(input: &[u8]) -> bool {
    find_subslice(input, b"ok  \t").is_some()
        || find_subslice(input, b"ok\t").is_some()
        || find_subslice(input, b"\nPASS\n").is_some()
        || input.starts_with(b"PASS\n")
}

/// Failure output that Go prints outside the `--- FAIL:` blocks.
enum Report {
    None,
    /// A `panic:` or `fatal error:` and the goroutine stacks after it.
    Panic {
        skip_frame_location: bool,
    },
    /// A race detector report between two `==================` lines.
    DataRace,
}

fn scan_go_test(input: &[u8], output: &mut Vec<u8>, has_benchmark_or_fuzz: &mut bool) {
    let mut pending = Vec::new();
    let mut last_fuzz_progress = Vec::new();
    let mut report = Report::None;
    for raw in input.split(is_newline) {
        let stripped = strip_ansi(raw);
        let text = stripped.trim_ascii_end();
        let line = text.trim_ascii_start();
        if line.is_empty() {
            continue;
        }
        match &mut report {
            Report::DataRace => {
                if line == RACE_SEPARATOR {
                    report = Report::None;
                } else {
                    append_line(output, text);
                }
                continue;
            }
            Report::Panic {
                skip_frame_location,
            } if !is_package_result(line) => {
                let is_location = raw.starts_with(b"\t");
                if is_location && std::mem::take(skip_frame_location) {
                    continue;
                }
                if is_go_internal_frame(line) {
                    *skip_frame_location = true;
                } else if !line.starts_with(b"exit status ") {
                    append_line(output, text);
                }
                continue;
            }
            _ => {}
        }
        if line == RACE_SEPARATOR {
            continue;
        }
        if line == b"WARNING: DATA RACE" {
            output.append(&mut pending);
            append_line(output, line);
            report = Report::DataRace;
            continue;
        }
        let unindented = !raw.starts_with(b" ") && !raw.starts_with(b"\t");
        if unindented && (line.starts_with(b"panic: ") || line.starts_with(b"fatal error: ")) {
            output.append(&mut pending);
            append_line(output, line);
            report = Report::Panic {
                skip_frame_location: false,
            };
            continue;
        }
        if unindented && (line.starts_with(b"# ") || is_go_diagnostic(line)) {
            output.append(&mut pending);
            append_line(output, line);
            continue;
        }
        if is_go_benchmark(line) {
            output.append(&mut pending);
            append_line(output, line);
            *has_benchmark_or_fuzz = true;
            continue;
        }
        if line.starts_with(b"fuzz: ") {
            last_fuzz_progress.clear();
            append_line(&mut last_fuzz_progress, line);
            *has_benchmark_or_fuzz = true;
            continue;
        }
        if line.starts_with(b"--- FUZZ:") || line.starts_with(b"=== FUZZ") {
            output.append(&mut pending);
            append_line(output, line);
            *has_benchmark_or_fuzz = true;
            continue;
        }
        if line.starts_with(b"--- FAIL:") {
            output.append(&mut pending);
            append_line(output, text);
            continue;
        }
        if line.starts_with(b"--- PASS:") || line.starts_with(b"--- SKIP:") {
            pending.clear();
            continue;
        }
        if let Some(name) = line.strip_prefix(b"=== RUN ") {
            // What a test printed before its subtests started still counts.
            if !name.contains(&b'/') {
                pending.clear();
            }
            continue;
        }
        if line.starts_with(b"=== ") {
            continue;
        }
        if is_package_result(line) {
            report = Report::None;
            if line.starts_with(b"FAIL") {
                output.append(&mut pending);
            }
            pending.clear();
            append_line(output, line);
        } else if !matches!(text, b"FAIL" | b"PASS") && !line.starts_with(b"exit status ") {
            // Printed by a test, so it matters only if that test fails.
            append_line(&mut pending, text);
        }
    }
    output.extend_from_slice(&last_fuzz_progress);
}

const RACE_SEPARATOR: &[u8] = b"==================";

fn is_package_result(line: &[u8]) -> bool {
    line.starts_with(b"FAIL\t") || line.starts_with(b"ok\t") || line.starts_with(b"ok  ")
}

/// Stack frames from the Go runtime and the testing package. They appear in
/// every panic and never point at the code under test.
fn is_go_internal_frame(line: &[u8]) -> bool {
    starts_with_any(
        line,
        &[
            b"testing.".as_slice(),
            b"runtime.",
            b"panic(",
            b"created by testing.",
            b"created by runtime.",
        ],
    )
}

/// A compiler or vet diagnostic such as `./cart_test.go:14:2: undefined: x`.
fn is_go_diagnostic(line: &[u8]) -> bool {
    let Some(extension) = find_subslice(line, b".go:") else {
        return false;
    };
    if line[..extension].contains(&b' ') {
        return false;
    }
    let rest = &line[extension + 4..];
    let digits = rest.iter().take_while(|byte| byte.is_ascii_digit()).count();
    digits > 0 && rest.get(digits) == Some(&b':')
}

fn is_go_benchmark(line: &[u8]) -> bool {
    line.starts_with(b"Benchmark") && line.contains(&b'\t')
}
use super::{append_line, find_subslice, strip_ansi};
