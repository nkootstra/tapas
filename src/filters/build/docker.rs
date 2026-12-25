use crate::filters::{is_newline, starts_with_any};
use std::collections::{HashMap, HashSet};

use super::{append_line, contains_ignore_ascii_case, find_subslice};

pub(super) fn route(command: &[u8], argv: &[&[u8]]) -> bool {
    command == b"docker"
        && (argv.get(1) == Some(&b"build".as_slice())
            || argv.get(1) == Some(&b"buildx".as_slice())
                && argv.get(2) == Some(&b"build".as_slice())
            || argv.get(1) == Some(&b"compose".as_slice())
                && argv.get(2) == Some(&b"build".as_slice()))
        || command == b"docker-compose" && argv.get(1) == Some(&b"build".as_slice())
}

pub(super) fn pull_route(command: &[u8], argv: &[&[u8]]) -> bool {
    command == b"docker"
        && argv
            .get(if argv.get(1) == Some(&b"image".as_slice()) {
                2
            } else {
                1
            })
            .is_some_and(|action| matches!(*action, b"pull" | b"push"))
}

/// Drops the progress of each layer.
pub(super) fn compact_pull(input: &[u8]) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    for line in input.split(is_newline) {
        if !is_layer_progress(line) && !line.is_empty() {
            append_line(&mut output, line);
        }
    }
    (!output.is_empty()).then_some(output)
}

/// `4bcff63911fc: Pull complete`
pub(in crate::filters) fn is_layer_progress(line: &[u8]) -> bool {
    line.len() > 14
        && line[..12].iter().all(u8::is_ascii_hexdigit)
        && line[12..].starts_with(b": ")
        && starts_with_any(
            &line[14..],
            &[
                b"Pull".as_slice(),
                b"Push",
                b"Waiting",
                b"Preparing",
                b"Download",
                b"Verifying Checksum",
                b"Extracting",
                b"Already exists",
                b"Layer already exists",
                b"Mounted from ",
            ],
        )
}

/// Counts the finished steps and keeps the images, warnings and audit results.
pub(super) fn compact(input: &[u8]) -> Option<Vec<u8>> {
    let mut completed = HashSet::new();
    let mut kept = Vec::new();
    for line in input.split(is_newline) {
        if !line.starts_with(b"#") {
            if !line.is_empty() {
                return None;
            }
            continue;
        }
        let id_end = line.iter().position(|byte| byte.is_ascii_whitespace())?;
        let id = &line[..id_end];
        let text = line[id_end..].trim_ascii();
        if text == b"DONE" || text.starts_with(b"DONE ") {
            completed.insert(id);
        } else if let Some(name) = text.strip_prefix(b"naming to ") {
            kept.extend_from_slice(b"image: ");
            append_line(&mut kept, name.strip_suffix(b" done").unwrap_or(name));
        } else if text.starts_with(b"writing image ") || is_noteworthy(text) {
            append_line(&mut kept, without_seconds(text));
        }
    }
    if completed.is_empty() {
        return None;
    }
    let mut output = format!("BuildKit: {} steps completed\n", completed.len()).into_bytes();
    output.extend_from_slice(&kept);
    Some(output)
}

/// `--progress=plain` asks for what the steps print.
pub(super) fn shows_steps(argv: &[&[u8]]) -> bool {
    argv.iter().any(|argument| *argument == b"--progress=plain")
        || argv
            .windows(2)
            .any(|pair| pair == [b"--progress".as_slice(), b"plain"])
}

/// Keeps the name of each step and what it printed, without the numbers.
pub(super) fn compact_steps(input: &[u8]) -> Option<Vec<u8>> {
    let mut output = Vec::with_capacity(input.len());
    let mut names = HashSet::new();
    let mut steps = false;
    for raw in input.split_inclusive(is_newline) {
        let Some((_, text)) = step_line(raw) else {
            if !raw.trim_ascii().is_empty() {
                output.extend_from_slice(raw);
            }
            continue;
        };
        steps = true;
        let is_name = text.starts_with(b"[");
        if text.is_empty()
            || is_progress(text)
            || text.starts_with(b"DONE ")
            || text.starts_with(b"[internal] ")
            || is_name && !names.insert(text)
        {
            continue;
        }
        append_line(&mut output, without_seconds(text));
    }
    steps.then_some(output)
}

fn is_noteworthy(text: &[u8]) -> bool {
    // The command line of a compiler has flags such as `-Werror=format`, which
    // its warnings can also name.
    let words = if find_subslice(text, b" -W").is_some() {
        &[&b"warning:"[..], b"error:"][..]
    } else {
        &[&b"warn"[..], b"error", b"deprecated", b"vulnerab", b"fail"]
    };
    words
        .iter()
        .any(|word| contains_ignore_ascii_case(text, word))
}

/// `4.211 npm warn deprecated ...`: the seconds since the step started.
fn without_seconds(text: &[u8]) -> &[u8] {
    let end = text
        .iter()
        .position(|byte| *byte == b' ')
        .unwrap_or(text.len());
    match text.split_at(end) {
        (seconds, rest) if is_seconds(seconds) => rest.strip_prefix(b" ").unwrap_or(rest),
        _ => text,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Running,
    Done,
    Canceled,
    Failed,
}

/// A line, and for the line of a build also its step and text.
type Line<'a> = (&'a [u8], Option<(usize, &'a [u8])>);

/// Counts the finished steps of the image builds in the output of a script,
/// and shows what the failed step printed without the numbers in front.
pub(in crate::filters) fn compact_in_script(input: &[u8]) -> Option<Vec<u8>> {
    find_subslice(input, b"#1 ")?;

    // A script can build several images, so a number can return after its step ended.
    let mut steps: Vec<Step> = Vec::new();
    let mut current: HashMap<&[u8], usize> = HashMap::new();
    let mut lines: Vec<Line> = Vec::new();
    let mut last_step_line = 0;
    for raw in input.split_inclusive(is_newline) {
        let Some((id, text)) = step_line(raw) else {
            lines.push((raw, None));
            continue;
        };
        let step = *current
            .entry(id)
            .and_modify(|step| {
                if steps[*step] != Step::Running {
                    *step = steps.len();
                }
            })
            .or_insert(steps.len());
        if step == steps.len() {
            steps.push(Step::Running);
        }
        if text.starts_with(b"DONE ") || text == b"CACHED" {
            steps[step] = Step::Done;
        } else if text == b"CANCELED" {
            steps[step] = Step::Canceled;
        } else if text.starts_with(b"ERROR: ") {
            steps[step] = Step::Failed;
        }
        // CI splits a line that a progress bar rewrote. Its parts have no number,
        // just as what another program prints during the build.
        if let Some((_, Some((before, _)))) = lines.get(last_step_line)
            && *before == step
            && lines[last_step_line + 1..].iter().all(|(raw, _)| {
                raw.trim_ascii().is_empty()
                    || raw.contains(&b'%')
                    || find_subslice(raw, b"] #").is_some()
            })
        {
            for (raw, part) in &mut lines[last_step_line + 1..] {
                *part = Some((step, raw.trim_ascii_end()));
            }
        }
        last_step_line = lines.len();
        lines.push((raw, Some((step, text))));
    }
    if !steps.contains(&Step::Done) {
        return None;
    }

    let failed = steps.contains(&Step::Failed);
    let mut output = Vec::new();
    let mut counted = vec![false; steps.len()];
    let mut completed = 0;
    let mut printed: HashSet<&[u8]> = HashSet::new();
    let mut after_build = false;
    let mut index = 0;
    while let Some((raw, part)) = lines.get(index) {
        index += 1;
        let Some((step, text)) = *part else {
            if raw.trim_ascii().is_empty() && after_build {
                continue;
            }
            if raw.starts_with(b"------\n")
                && let Some(end) = repeated_failure(&lines[index..], &printed)
            {
                index += end;
                continue;
            }
            append_completed(&mut output, &mut completed);
            output.extend_from_slice(raw);
            after_build = false;
            continue;
        };
        after_build = true;
        let state = steps[step];
        if state == Step::Done {
            if !counted[step] {
                counted[step] = true;
                completed += 1;
            }
            if let Some(name) = text.strip_prefix(b"naming to ") {
                output.extend_from_slice(b"image: ");
                append_line(&mut output, name.strip_suffix(b" done").unwrap_or(name));
            } else if is_noteworthy(text) && !text.starts_with(b"[") {
                append_line(&mut output, without_seconds(text));
            }
        } else if !(state == Step::Canceled && failed || is_progress(text))
            // The name of a step returns when another one printed in between.
            && (!text.starts_with(b"[") || printed.insert(text))
        {
            append_completed(&mut output, &mut completed);
            let line = without_seconds(text);
            if line.len() == text.len() {
                output.extend_from_slice(raw);
            } else {
                printed.insert(text);
                append_line(&mut output, line);
            }
        }
    }
    append_completed(&mut output, &mut completed);
    Some(output)
}

/// `#12 4.211 text`: the number of the step and what follows it.
fn step_line(raw: &[u8]) -> Option<(&[u8], &[u8])> {
    let rest = raw.strip_prefix(b"#")?;
    let digits = rest.iter().take_while(|byte| byte.is_ascii_digit()).count();
    let text = rest[digits..].strip_prefix(b" ")?;
    (digits > 0).then_some((&rest[..digits], text.trim_ascii_end()))
}

fn is_progress(text: &[u8]) -> bool {
    text == b"..."
        || starts_with_any(
            text,
            &[
                b"sha256:".as_slice(),
                b"extracting sha256:",
                b"resolve ",
                b"transferring ",
                b"pushing layer ",
            ],
        )
}

/// The lines until the end of a block that repeats the last lines of the failed step.
fn repeated_failure(lines: &[Line], printed: &HashSet<&[u8]>) -> Option<usize> {
    lines.first()?.0.starts_with(b" > ").then_some(())?;
    let end = lines.iter().position(|(raw, _)| *raw == b"------\n")?;
    lines[1..end]
        .iter()
        .all(|(raw, _)| raw.trim_ascii().is_empty() || printed.contains(raw.trim_ascii_end()))
        .then_some(end + 1)
}

fn append_completed(output: &mut Vec<u8>, completed: &mut usize) {
    if *completed > 0 {
        append_line(
            output,
            format!("BuildKit: {completed} steps completed").as_bytes(),
        );
        *completed = 0;
    }
}

fn is_seconds(text: &[u8]) -> bool {
    text.contains(&b'.')
        && text
            .iter()
            .all(|byte| byte.is_ascii_digit() || *byte == b'.')
}
