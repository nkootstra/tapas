use std::collections::HashSet;

use crate::filters::{is_newline, starts_with_any};

use super::warnings::{Warning, group_warnings};

#[derive(Default)]
struct GradleState {
    in_cause_block: bool,
    after_failure_context: usize,
}

pub(super) fn compact_gradle(stdout: &[u8], stderr: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(stdout.len() + stderr.len());
    let mut state = GradleState::default();
    for input in [stdout, stderr] {
        scan_gradle(input, &mut output, &mut state);
    }
    if output.is_empty() {
        b"gradle ok\n".to_vec()
    } else {
        group_warnings(&output, parse_kotlin_warning)
    }
}

fn scan_gradle(input: &[u8], output: &mut Vec<u8>, state: &mut GradleState) {
    if input.is_empty() {
        return;
    }
    for raw in input.split(is_newline) {
        let clean = strip_ansi(raw);
        let line = trim_ascii(&clean);
        if line.is_empty() {
            state.in_cause_block = false;
            state.after_failure_context = 0;
            continue;
        }
        if line.starts_with(b"* Try:") {
            state.in_cause_block = false;
            state.after_failure_context = 0;
            continue;
        }
        if should_keep_gradle(line) {
            append_line(output, line);
            if line == b"* What went wrong:" || line.starts_with(b"Execution failed") {
                state.in_cause_block = true;
            }
            if is_gradle_failure_header(line) || is_gradle_exception_line(line) {
                state.after_failure_context = 3;
            }
        } else if state.in_cause_block && is_gradle_cause_context(line) {
            append_line(output, line);
        } else if state.after_failure_context > 0 && is_gradle_failure_context(line) {
            append_line(output, line);
            state.after_failure_context -= 1;
        }
    }
}

fn should_keep_gradle(line: &[u8]) -> bool {
    line.starts_with(b"> Task ") && find_subslice(line, b"FAILED").is_some()
        || line.starts_with(b"FAILURE:")
        || line == b"* What went wrong:"
        || line.starts_with(b"Execution failed")
        || line.starts_with(b"> Compilation error")
        || line.starts_with(b"e: ")
        || line.starts_with(b"w: ")
        || line.starts_with(b"Note: ")
        || is_javac_message(line)
        || is_gradle_failure_header(line)
        || is_gradle_exception_line(line)
        || find_subslice(line, b" tests completed").is_some()
        || line.starts_with(b"There were failing tests.")
        || line.starts_with(b"BUILD FAILED")
        || line.starts_with(b"BUILD SUCCESSFUL")
        || line.starts_with(b"See the report at:")
        || line.starts_with(b"file://")
}

/// `src/Cart.java:3: warning: [deprecation] text` and the names below an error.
fn is_javac_message(line: &[u8]) -> bool {
    contains_any(line, &[b": warning: ".as_slice(), b": error: "])
        || starts_with_any(
            line,
            &[
                b"warning: ".as_slice(),
                b"error: ",
                b"symbol: ",
                b"location: ",
            ],
        )
}

fn is_gradle_cause_context(line: &[u8]) -> bool {
    line.starts_with(b"> ")
        || line.starts_with(b"e: ")
        || line.starts_with(b"w: ")
        || find_subslice(line, b" error").is_some()
        || find_subslice(line, b"Error").is_some()
}

fn is_gradle_failure_header(line: &[u8]) -> bool {
    find_subslice(line, b" FAILED").is_some() || line.starts_with(b"FAILED ")
}

fn is_gradle_exception_line(line: &[u8]) -> bool {
    find_subslice(line, b"Exception").is_some()
        || find_subslice(line, b"AssertionError").is_some()
        || find_subslice(line, b"Error:").is_some()
}

fn is_gradle_failure_context(line: &[u8]) -> bool {
    line.starts_with(b"at ")
        && contains_any(
            line,
            &[b".kt:".as_slice(), b".java:", b".groovy:", b".scala:"],
        )
        || line.starts_with(b"Caused by:")
        || find_subslice(line, b"expected:<").is_some()
}

/// Drops from a script's output the tasks that finished without printing
/// anything, passed tests, compiler warnings printed before and the wrapper's
/// download. Everything else stays.
pub(in crate::filters) fn compact_in_script(input: &[u8]) -> Option<Vec<u8>> {
    find_subslice(input, b"> Task :")?;
    let input = &group_warnings(input, parse_kotlin_warning);
    let mut warnings = HashSet::new();
    let mut output = Vec::with_capacity(input.len());
    // A task name is printed again whenever its output continues.
    let mut task: Option<&[u8]> = None;
    for line in input.split_inclusive(is_newline) {
        let text = line.trim_ascii_end();
        if starts_with_any(text, &[b"> Task :", b"> Configure project "])
            && !text.ends_with(b" FAILED")
        {
            task = Some(line);
            continue;
        }
        if text.is_empty()
            || text.starts_with(b"w: ") && !warnings.insert(text)
            || text.ends_with(b" PASSED") && find_subslice(text, b" > ").is_some()
            || text.starts_with(b"....") && text.ends_with(b"%.............100%")
            || starts_with_any(text, ADVICE)
        {
            continue;
        }
        let task = task.take();
        if !starts_with_any(text, AFTER_TASKS) {
            output.extend_from_slice(task.unwrap_or_default());
        }
        output.extend_from_slice(line);
    }
    if let Some(task) = task {
        // The build stopped here.
        output.extend_from_slice(task);
    }
    Some(output)
}

/// `w: file:///r/A.kt:1:2 Text`. The position ends with the space, which keeps
/// several of them apart.
fn parse_kotlin_warning(line: &[u8]) -> Option<Warning<'_>> {
    let line = line.trim_ascii_end();
    let place = line.strip_prefix(b"w: ")?;
    let end = place.iter().position(|byte| *byte == b' ')? + 1;
    let (place, text) = place.split_at(end);
    let digits = |end: usize| {
        let start = place[..end].iter().rposition(|byte| *byte == b':')?;
        let number = &place[start + 1..end];
        (!number.is_empty() && number.iter().all(u8::is_ascii_digit)).then_some(start)
    };
    let start = digits(digits(end - 1)?)?;
    Some(Warning {
        mark: b"w: ",
        path: &place[..start],
        position: &place[start..],
        separator: b"",
        text,
    })
}

/// `[WARNING] /r/A.java:[1,2] Text`, after `##[warning]` in Azure's and GitHub's
/// logs.
pub(super) fn parse_maven_warning(line: &[u8]) -> Option<Warning<'_>> {
    const MARK: &[u8] = b"[WARNING] ";
    let line = line.trim_ascii_end();
    let path = find_subslice(line, MARK)? + MARK.len();
    if !matches!(&line[..path - MARK.len()], b"" | b"##[warning]") {
        return None;
    }
    let position = path + find_subslice(&line[path..], b":[")?;
    let end = position + find_subslice(&line[position..], b"] ")? + 1;
    let is_position = line[position + 2..end - 1]
        .iter()
        .all(|byte| byte.is_ascii_digit() || *byte == b',');
    is_position.then_some(Warning {
        mark: &line[..path],
        path: &line[path..position],
        position: &line[position..end],
        separator: b" ",
        text: &line[end + 1..],
    })
}

/// What Gradle suggests below every failure or deprecation.
const ADVICE: &[&[u8]] = &[
    b"* Try:",
    b"> Run with --",
    b"> Get more help at https://help.gradle.org",
    b"You can use '--warning-mode all' ",
    b"For more on this, please refer to https://docs.gradle.org",
];

/// Lines of the build itself, which no task printed.
const AFTER_TASKS: &[&[u8]] = &[
    b"> Task :",
    b"FAILURE: ",
    b"BUILD ",
    b"[Incubating] ",
    b"Deprecated Gradle features ",
];

pub(super) fn matches_maven(input: &[u8]) -> bool {
    [
        b"[ERROR]".as_slice(),
        b"[WARNING]",
        b"BUILD FAILURE",
        b"BUILD SUCCESS",
    ]
    .iter()
    .any(|needle| find_subslice(input, needle).is_some())
}

pub(super) fn compact_maven(stdout: &[u8], stderr: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(stdout.len() + stderr.len());
    let mut error_context = 0usize;
    for input in [stdout, stderr] {
        if input.is_empty() {
            continue;
        }
        for raw in input.split(is_newline) {
            let clean = strip_ansi(raw);
            let line = trim_ascii(&clean);
            if line.is_empty() {
                error_context = 0;
                continue;
            }
            if should_keep_maven(line) {
                let emitted = if line.starts_with(b"[INFO] BUILD ") {
                    &line[b"[INFO] ".len()..]
                } else {
                    line
                };
                append_line(&mut output, emitted);
                error_context = usize::from(line.starts_with(b"[ERROR]")) * 4;
            } else if error_context > 0 && is_maven_error_continuation(line) {
                append_line(&mut output, line);
                error_context -= 1;
            }
        }
    }
    if output.is_empty() {
        b"maven ok\n".to_vec()
    } else {
        group_warnings(&output, parse_maven_warning)
    }
}

fn should_keep_maven(line: &[u8]) -> bool {
    line.starts_with(b"[ERROR]")
        || line.starts_with(b"[WARNING]")
        || matches!(line, b"[INFO] BUILD FAILURE" | b"[INFO] BUILD SUCCESS")
        || line.starts_with(b"[INFO] Total time:")
}

fn is_maven_error_continuation(line: &[u8]) -> bool {
    !line.starts_with(b"[")
        && (line.starts_with(b"symbol:")
            || line.starts_with(b"location:")
            || line.starts_with(b"required:")
            || line.starts_with(b"found:")
            || line.starts_with(b"reason:")
            || find_subslice(line, b"cannot find symbol").is_some())
}
use super::exact::{strip_ansi, trim_ascii};
use super::{append_line, contains_any, find_subslice};
