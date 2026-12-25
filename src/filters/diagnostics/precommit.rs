use super::super::{append_line, strip_ansi_csi as strip_ansi};
use crate::filters::{is_newline, starts_with_any};

pub(super) fn matches_precommit(input: &[u8]) -> bool {
    input
        .split(is_newline)
        .any(|raw| hook_status(strip_ansi(raw).trim_ascii_end()).is_some())
}

pub(super) fn compact_precommit(stdout: &[u8], stderr: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(stdout.len() + stderr.len());
    let mut passed = 0usize;
    scan_precommit(stdout, &mut output, &mut passed);
    scan_precommit(stderr, &mut output, &mut passed);
    if passed > 0 {
        output.extend_from_slice(b"passed: ");
        output.extend_from_slice(passed.to_string().as_bytes());
        output.extend_from_slice(if passed == 1 { b" hook\n" } else { b" hooks\n" });
    }
    output
}

/// pre-commit pads every status line to at least this width.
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
        if let Some(status) = hook_status(line).filter(|_| characters(line) >= NARROWEST) {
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

fn scan_precommit(input: &[u8], output: &mut Vec<u8>, passed: &mut usize) {
    // A hook that passed or was skipped is only worth showing when it printed
    // something, so its line waits here until then.
    let mut quiet_hook: Option<(Vec<u8>, &[u8])> = None;
    // Every status line is padded to the same width. Another one is output of a
    // hook, such as `Applying 0001_initial...Passed`.
    let mut width = None;
    for raw in input.split(is_newline) {
        let clean = strip_ansi(raw);
        let line = clean.trim_ascii_end();
        if let Some(status) = hook_status(line)
            && *width.get_or_insert(characters(line)) == characters(line)
        {
            quiet_hook = None;
            match status {
                b"Failed" => append_depadded_status(output, line, status),
                _ => quiet_hook = Some((line.to_vec(), status)),
            }
            *passed += usize::from(status == b"Passed");
            continue;
        }
        if line.is_empty() || is_environment_setup(line) {
            continue;
        }
        if quiet_hook.is_some() && starts_with_any(line, &[b"- hook id: ", b"- duration: "]) {
            continue;
        }
        if let Some((hook, status)) = quiet_hook.take() {
            append_depadded_status(output, &hook, status);
        }
        append_line(output, line);
    }
}

fn characters(line: &[u8]) -> usize {
    String::from_utf8_lossy(line).chars().count()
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
    let mut end = line.len() - status.len();
    while end > 0 && line[end - 1] == b'.' {
        end -= 1;
    }
    output.extend_from_slice(line[..end].trim_ascii_end());
    output.push(b' ');
    append_line(output, status);
}
