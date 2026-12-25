use crate::filters::{is_newline, starts_with_any};
use std::collections::HashMap;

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
    let output = [compact(stdout, false), compact(stderr, false)].concat();
    (!output.is_empty()).then_some(output)
}

/// Drops the progress and the results of tests that passed. What those tests
/// printed goes too, unless the caller asked for some of the tests by name. A
/// note then says so, since `-v` is also how to see that text.
pub(super) fn compact(input: &[u8], keep_text: bool) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let mut skipped = Skipped::default();
    scan_go_test(input, &mut output, &mut skipped, keep_text);
    skipped.write(&mut output);
    skipped.write_omitted(&mut output);
    count_passed_packages(&output)
}

/// `go test -run TestCart ./cart`
pub(super) fn selects_tests(argv: &[&[u8]]) -> bool {
    argv.iter().any(|argument| {
        let flag = argument.strip_prefix(b"-").unwrap_or_default();
        let name = flag.strip_prefix(b"-").unwrap_or(flag);
        name == b"run" || name.starts_with(b"run=")
    })
}

pub(super) fn has_failure(output: &[u8]) -> bool {
    contains_any(
        output,
        &[
            b"--- FAIL:".as_slice(),
            b"FAIL\t",
            b"panic: ",
            b"fatal error: ",
        ],
    )
}

/// Shortens each `go test -v` report in the output of a script, from its first
/// test to the result of the package. Other tools may have printed the rest,
/// which stays, except for the modules that Go downloaded.
pub(super) fn compact_reports(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let mut skipped = Skipped::default();
    let mut report = None;
    let mut end = 0;
    for line in input.split_inclusive(is_newline) {
        let start = end;
        end += line.len();
        if line.starts_with(b"=== RUN ") {
            report.get_or_insert(start);
        } else if report.is_some() && starts_with_any(line, &[b"ok  \t".as_slice(), b"FAIL\t"]) {
            let start = report.take().unwrap_or(start);
            scan_go_test(&input[start..end], &mut output, &mut skipped, false);
        } else if report.is_none() && !line.starts_with(b"go: downloading ") && !has_no_tests(line)
        {
            if !line.starts_with(b"ok  \t") {
                skipped.write(&mut output);
            }
            output.extend_from_slice(line);
        }
    }
    skipped.write(&mut output);
    skipped.write_omitted(&mut output);
    // The run stopped before the package had a result.
    output.extend_from_slice(&input[report.unwrap_or(end)..]);
    count_passed_packages(&output)
}

/// Replaces rows of passed packages that follow each other with their number.
/// A row with more than a time, like the coverage, stays.
fn count_passed_packages(input: &[u8]) -> Vec<u8> {
    let is_passed = |line: &&[u8]| {
        line.starts_with(b"ok  \t") && line.iter().filter(|byte| **byte == b'\t').count() == 2
    };
    let mut output = Vec::with_capacity(input.len());
    let lines: Vec<&[u8]> = input.split_inclusive(is_newline).collect();
    let mut rest = lines.as_slice();
    while let Some((line, after)) = rest.split_first() {
        let passed = rest.iter().take_while(|line| is_passed(line)).count();
        if passed > 2 {
            output.extend_from_slice(format!("ok  \t{passed} packages\n").as_bytes());
            rest = &rest[passed..];
        } else {
            output.extend_from_slice(line);
            rest = after;
        }
    }
    output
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

fn scan_go_test(input: &[u8], output: &mut Vec<u8>, skipped: &mut Skipped, keep_text: bool) {
    let mut pending = Pending::default();
    let mut last_fuzz_progress = Vec::new();
    let mut report = Report::None;
    // Without `-v`, what a failed test logged follows its name.
    let mut after_failure = false;
    // The total of a package, printed above its result.
    let mut coverage = Vec::new();
    for raw in input.split(is_newline) {
        let stripped = strip_ansi(raw);
        let text = stripped.trim_ascii_end();
        let line = text.trim_ascii_start();
        if line.is_empty() || has_no_tests(line) {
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
            pending.show_all(output);
            append_line(output, line);
            report = Report::DataRace;
            continue;
        }
        let unindented = !raw.starts_with(b" ") && !raw.starts_with(b"\t");
        if unindented && (line.starts_with(b"panic: ") || line.starts_with(b"fatal error: ")) {
            pending.show_all(output);
            append_line(output, line);
            report = Report::Panic {
                skip_frame_location: false,
            };
            continue;
        }
        if unindented && (line.starts_with(b"# ") || is_go_diagnostic(line)) {
            pending.show_all(output);
            append_line(output, line);
            continue;
        }
        if is_go_benchmark(line) {
            pending.show_all(output);
            append_line(output, line);
            continue;
        }
        if line.starts_with(b"fuzz: ") {
            last_fuzz_progress.clear();
            append_line(&mut last_fuzz_progress, line);
            continue;
        }
        if line.starts_with(b"--- FUZZ:") || line.starts_with(b"=== FUZZ") {
            pending.show_all(output);
            append_line(output, line);
            continue;
        }
        if let Some(name) = line.strip_prefix(b"--- FAIL: ") {
            // Without `-v`, no line tells which test printed the text before.
            output.extend_from_slice(&pending.take(b""));
            output.extend_from_slice(&pending.take(test_name(name)));
            append_line(output, text);
            pending.current.clear();
            after_failure = true;
            continue;
        }
        if let Some(name) = line.strip_prefix(b"--- SKIP: ") {
            let name = test_name(name);
            skipped.add(pending.take(name), name);
            pending.current.clear();
            after_failure = false;
            continue;
        }
        if let Some(name) = line.strip_prefix(b"--- PASS: ") {
            let printed = pending.take(test_name(name));
            if keep_text && !printed.is_empty() {
                output.extend_from_slice(&printed);
                append_line(output, text);
            } else if !printed.is_empty() {
                skipped.omitted += 1;
            }
            pending.current.clear();
            after_failure = false;
            continue;
        }
        if let Some(event) = line.strip_prefix(b"=== ") {
            if let Some(name) = [b"RUN ".as_slice(), b"CONT ", b"NAME "]
                .iter()
                .find_map(|kind| event.strip_prefix(*kind))
            {
                pending.current = test_name(name).to_vec();
            }
            after_failure = false;
            continue;
        }
        if is_package_result(line) {
            report = Report::None;
            // Left is what belongs to no test that passed, like a warning.
            pending.show_all(output);
            pending.current.clear();
            after_failure = false;
            output.extend_from_slice(line);
            if find_subslice(line, COVERAGE).is_none() {
                output.extend_from_slice(&coverage);
            }
            coverage.clear();
            output.push(b'\n');
        } else if text.starts_with(b"coverage: ") {
            coverage = [b"\t", text].concat();
        } else if !matches!(text, b"FAIL" | b"PASS") && !line.starts_with(b"exit status ") {
            if after_failure {
                append_line(output, text);
            } else {
                // Printed by a test, so it matters only if that test fails.
                pending.add(text);
            }
        }
    }
    pending.show_all(output);
    output.extend_from_slice(&last_fuzz_progress);
}

/// What the end of the output says about the tests that it leaves out.
#[derive(Default)]
struct Skipped {
    /// The skipped tests of each reason, in the order of the first one.
    tests: Vec<(Vec<u8>, Vec<Vec<u8>>)>,
    /// How many passed tests printed text that the output leaves out.
    omitted: usize,
}

impl Skipped {
    fn add(&mut self, reason: Vec<u8>, test: &[u8]) {
        match self.tests.iter_mut().find(|(known, _)| *known == reason) {
            Some((_, tests)) => tests.push(test.to_vec()),
            None => self.tests.push((reason, vec![test.to_vec()])),
        }
    }

    /// Writes each reason once, above the names of its tests.
    fn write(&mut self, output: &mut Vec<u8>) {
        for (reason, tests) in self.tests.drain(..) {
            output.extend_from_slice(&reason);
            output.extend_from_slice(b"--- SKIP: ");
            append_line(output, &name_tests(tests));
        }
    }

    fn write_omitted(&self, output: &mut Vec<u8>) {
        if self.omitted > 0 {
            let tests = if self.omitted == 1 { "test" } else { "tests" };
            let note = format!(
                "(tapas: omitted what {} passed {tests} printed; -run NAME shows it)\n",
                self.omitted
            );
            output.extend_from_slice(note.as_bytes());
        }
    }
}

/// What each running test printed, since it matters only if that test fails.
/// Tests that run in parallel take turns.
#[derive(Default)]
struct Pending {
    current: Vec<u8>,
    /// Where the text of each test is in `texts`, which has the printed order.
    tests: HashMap<Vec<u8>, usize>,
    texts: Vec<Vec<u8>>,
}

impl Pending {
    fn add(&mut self, line: &[u8]) {
        let at = if let Some(at) = self.tests.get(&self.current) {
            *at
        } else {
            self.tests.insert(self.current.clone(), self.texts.len());
            self.texts.push(Vec::new());
            self.texts.len() - 1
        };
        append_line(&mut self.texts[at], line);
    }

    fn take(&mut self, test: &[u8]) -> Vec<u8> {
        self.tests
            .remove(test)
            .map_or_else(Vec::new, |at| std::mem::take(&mut self.texts[at]))
    }

    fn show_all(&mut self, output: &mut Vec<u8>) {
        self.tests.clear();
        for text in self.texts.drain(..) {
            output.extend_from_slice(&text);
        }
    }
}

/// The name in `  TestCart/empty (0.00s)`.
fn test_name(text: &[u8]) -> &[u8] {
    text.trim_ascii()
        .split(|byte| *byte == b' ')
        .next()
        .unwrap_or_default()
}

const COVERAGE: &[u8] = b"\tcoverage: ";
const RACE_SEPARATOR: &[u8] = b"==================";

fn is_package_result(line: &[u8]) -> bool {
    starts_with_any(line, &[b"FAIL\t".as_slice(), b"ok\t", b"ok  "])
        // A package without tests: `example.com/cart\t\tcoverage: 0.0% of statements`
        || find_subslice(line, COVERAGE).is_some()
}

/// `?   \texample.com/cart\t[no test files]`
fn has_no_tests(line: &[u8]) -> bool {
    line.starts_with(b"?   \t") && line.trim_ascii_end().ends_with(b"\t[no test files]")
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
use super::{append_line, contains_any, find_subslice, name_tests, strip_ansi};
