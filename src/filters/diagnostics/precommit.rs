use super::super::{append_line, strip_ansi_csi as strip_ansi};
use crate::filters::{is_newline, starts_with_any};

pub(super) fn matches_precommit(input: &[u8]) -> bool {
    input
        .split(is_newline)
        .any(|raw| hook_status(strip_ansi(raw).trim_ascii_end()).is_some())
}

pub(super) fn compact_precommit(stdout: &[u8], stderr: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(stdout.len() + stderr.len());
    let mut quiet = Quiet::default();
    scan_precommit(stdout, &mut output, &mut quiet);
    scan_precommit(stderr, &mut output, &mut quiet);
    append_count(&mut output, b"passed: ", quiet.passed);
    append_count(&mut output, b"no files to check: ", quiet.without_files);
    if !quiet.skipped.is_empty() {
        append_line(&mut output, &[b"skipped: ", &quiet.skipped[..]].concat());
    }
    output
}

/// The hooks that did not fail.
#[derive(Default)]
struct Quiet {
    passed: usize,
    without_files: usize,
    /// The names of the hooks that `SKIP` or `--skip` turned off.
    skipped: Vec<u8>,
}

fn append_count(output: &mut Vec<u8>, label: &[u8], hooks: usize) {
    if hooks > 0 {
        output.extend_from_slice(label);
        output.extend_from_slice(hooks.to_string().as_bytes());
        output.extend_from_slice(if hooks == 1 { b" hook\n" } else { b" hooks\n" });
    }
}

/// pre-commit and prek pad every status line to at least this width.
const NARROWEST: usize = 79;

/// Counts the hooks that passed in the output of a script.
pub(in crate::filters) fn compact_hooks(input: &[u8]) -> Option<Vec<u8>> {
    let mut start = None;
    let mut quiet_end = 0;
    let mut quiet = 0;
    let mut end = 0;
    for raw in input.split_inclusive(is_newline) {
        let begin = end;
        end += raw.len();
        let clean = strip_ansi(raw);
        let line = clean.trim_ascii_end();
        // Other programs print shorter lines such as `Checking cache....Passed`.
        if let Some(status) = hook_status(line).filter(|_| widths(line).1 >= NARROWEST) {
            start.get_or_insert(begin);
            // What the last hook printed must stay below its failure.
            if status != b"Failed" {
                quiet += 1;
                quiet_end = end;
            }
        }
    }
    let start = start.filter(|_| quiet > 1)?;
    let mut output = input[..start].to_vec();
    output.extend(compact_precommit(&input[start..quiet_end], b""));
    output.extend_from_slice(&input[quiet_end..]);
    Some(output)
}

fn scan_precommit(input: &[u8], output: &mut Vec<u8>, quiet: &mut Quiet) {
    // A hook that passed is only worth showing when it printed something, so
    // its line waits here until then.
    let mut passed_hook: Option<Vec<u8>> = None;
    let mut has_failed = false;
    // Every status line is padded to the same width. Another one is output of a
    // hook, such as `Applying 0001_initial...Passed`.
    let mut width = (0, usize::MAX);
    // For a workspace, prek indents everything below the name of a project.
    let mut nested = false;
    for raw in input.split(is_newline) {
        let clean = strip_ansi(raw);
        let line = clean.trim_ascii_end();
        let (least, most) = widths(line);
        let both = (width.0.max(least), width.1.min(most));
        if let Some(status) = hook_status(line)
            && both.0 <= both.1
        {
            width = both;
            nested |= line.starts_with(b" ");
            passed_hook = None;
            has_failed = status == b"Failed";
            if has_failed {
                append_depadded_status(output, line, status);
            } else if status == b"Passed" {
                quiet.passed += 1;
                passed_hook = Some(line.to_vec());
            } else if line.ends_with(b"(no files to check)Skipped") {
                quiet.without_files += 1;
            } else {
                if !quiet.skipped.is_empty() {
                    quiet.skipped.extend_from_slice(b", ");
                }
                quiet
                    .skipped
                    .extend_from_slice(hook_name(line, status).trim_ascii_start());
            }
            continue;
        }
        if line.is_empty() || is_environment_setup(line) {
            continue;
        }
        if nested && !line.starts_with(b" ") {
            passed_hook = None;
        }
        let detail = if nested {
            line.trim_ascii_start()
        } else {
            line
        };
        if !has_failed && starts_with_any(detail, &[b"- hook id: ", b"- duration: "]) {
            continue;
        }
        if let Some(hook) = passed_hook.take() {
            append_depadded_status(output, &hook, b"Passed");
        }
        append_line(output, line);
    }
}

/// The least and the most columns that a line can take. A character outside
/// ASCII takes none, one or two.
fn widths(line: &[u8]) -> (usize, usize) {
    let text = String::from_utf8_lossy(line);
    let ascii = text.bytes().filter(u8::is_ascii).count();
    (ascii, ascii + 2 * (text.chars().count() - ascii))
}

fn is_environment_setup(line: &[u8]) -> bool {
    starts_with_any(
        line,
        &[
            b"[INFO] Initializing environment for ".as_slice(),
            b"[INFO] Installing environment for ",
            b"[INFO] Once installed this environment will be reused.",
            b"[INFO] This may take a few minutes...",
        ],
    )
}

fn hook_status(line: &[u8]) -> Option<&'static [u8]> {
    [b"Passed".as_slice(), b"Failed", b"Skipped"]
        .into_iter()
        .find(|status| line_ends_with_dot_status(line, status))
}

fn line_ends_with_dot_status(line: &[u8], status: &[u8]) -> bool {
    let Some(prefix) = line.strip_suffix(status) else {
        return false;
    };
    let prefix = prefix
        .strip_suffix(b"(no files to check)")
        .unwrap_or(prefix);
    prefix
        .iter()
        .rev()
        .take_while(|byte| **byte == b'.')
        .count()
        >= 3
}

fn append_depadded_status(output: &mut Vec<u8>, line: &[u8], status: &[u8]) {
    output.extend_from_slice(hook_name(line, status));
    output.push(b' ');
    append_line(output, status);
}

fn hook_name<'a>(line: &'a [u8], status: &[u8]) -> &'a [u8] {
    let mut end = line.len() - status.len();
    while end > 0 && line[end - 1] == b'.' {
        end -= 1;
    }
    line[..end].trim_ascii_end()
}
