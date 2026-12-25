use std::collections::HashSet;

use crate::filters::{find_subslice, is_newline, starts_with_any};

use super::warnings::{Warning, group_warnings};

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
