pub(super) fn apply_add(stdout: &[u8], stderr: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(stdout.len() + stderr.len());
    process_add_stream(stdout, &mut output);
    process_add_stream(stderr, &mut output);
    output
}

fn process_add_stream(input: &[u8], output: &mut Vec<u8>) {
    let mut ignored_block = false;
    for line in input.split(is_newline) {
        if line.is_empty() {
            ignored_block = false;
            continue;
        }
        if line.starts_with(b"The following paths are ignored") {
            ignored_block = true;
            continue;
        }
        if ignored_block && line.starts_with(b"  (") {
            continue;
        }
        if ignored_block && let Some(path) = line.strip_prefix(b"\t") {
            output.extend_from_slice(b"! ");
            output.extend_from_slice(path);
            output.push(b'\n');
            continue;
        }
        if let Some(rest) = line.strip_prefix(b"fatal: pathspec '") {
            if let Some(end) = rest.iter().position(|byte| *byte == b'\'') {
                output.extend_from_slice(b"! ");
                output.extend_from_slice(&rest[..end]);
                output.push(b'\n');
            } else {
                output.extend_from_slice(line);
                output.push(b'\n');
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix(b"warning: CRLF will be replaced by LF in ") {
            output.extend_from_slice(b"! ");
            output.extend_from_slice(rest.strip_suffix(b".").unwrap_or(rest));
            output.push(b'\n');
            continue;
        }
        if line.starts_with(b"The file will have its original line endings") {
            continue;
        }
        output.extend_from_slice(line);
        output.push(b'\n');
    }
}

/// Shortens the branch messages and drops the detached-HEAD advice; every other
/// line is a fact and stays.
pub(super) fn apply_checkout(stdout: &[u8], stderr: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(stdout.len() + stderr.len());
    for stream in [stderr, stdout] {
        // Only a block whose end is present is recognized as advice.
        let has_advice_end = find_subslice(stream, ADVICE_END).is_some();
        let mut in_advice = false;
        for line in stream.split(is_newline) {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            if in_advice {
                in_advice = !line.starts_with(ADVICE_END);
            } else if has_advice_end
                && starts_with_any(line, &[b"Note: switching to ", b"Note: checking out "])
            {
                in_advice = true;
            } else if !line.is_empty() && !line.starts_with(b"  (use \"git ") {
                write_checkout_line(&mut output, line);
            }
        }
    }
    output
}

const ADVICE_END: &[u8] = b"Turn off this advice by setting config variable advice.detachedHead";

fn write_checkout_line(output: &mut Vec<u8>, line: &[u8]) {
    let quoted = |prefix: &[u8], suffix: &[u8]| {
        line.strip_prefix(prefix)
            .and_then(|rest| rest.strip_suffix(suffix))
    };
    let (sigil, value): (&[u8], &[u8]) = if let Some(name) = quoted(b"Switched to branch '", b"'") {
        (b"^ ", name)
    } else if let Some(name) = quoted(b"Switched to a new branch '", b"'") {
        (b"^ new ", name)
    } else if let Some(name) = quoted(b"Switched to and reset branch '", b"'") {
        (b"^ reset ", name)
    } else if let Some(head) = line.strip_prefix(b"HEAD is now at ") {
        (b"^ detached ", head)
    } else if let Some(name) = quoted(b"Your branch is up to date with '", b"'.") {
        (b"= ", name)
    } else if line.len() > 2 && line[0].is_ascii_uppercase() && line[1] == b'\t' {
        output.push(if line[0] == b'D' { b'd' } else { line[0] });
        (b" ", &line[2..])
    } else {
        (b"", line)
    };
    output.extend_from_slice(sigil);
    output.extend_from_slice(value);
    output.push(b'\n');
}

/// Drops the progress counter and the skipped-commit advice; every other line
/// stays.
pub(super) fn apply_rebase(stdout: &[u8], stderr: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(stdout.len() + stderr.len());
    for stream in [stdout, stderr] {
        // Git rewrites its progress line with a bare carriage return.
        for line in stream.split(|byte| matches!(byte, b'\r' | b'\n')) {
            if line.is_empty()
                || line.starts_with(b"Rebasing (") && line.ends_with(b")")
                || starts_with_any(
                    line,
                    &[
                        b"hint: use --reapply-cherry-picks ",
                        b"hint: Disable this message with ",
                    ],
                )
            {
                continue;
            }
            let (sigil, value): (&[u8], &[u8]) =
                if let Some(branch) = line.strip_prefix(b"Successfully rebased and updated ") {
                    let branch = branch.strip_suffix(b".").unwrap_or(branch);
                    let branch = branch.strip_prefix(b"refs/heads/").unwrap_or(branch);
                    (b"@ rebased ", branch)
                } else if let Some(branch) = line
                    .strip_prefix(b"Current branch ")
                    .and_then(|rest| rest.strip_suffix(b" is up to date."))
                {
                    (b"@ up-to-date ", branch)
                } else if let Some(subject) = line.strip_prefix(b"Applying: ") {
                    (b"r ", subject)
                } else {
                    (b"", line)
                };
            output.extend_from_slice(sigil);
            output.extend_from_slice(value);
            output.push(b'\n');
        }
    }
    output
}

pub(super) fn apply_stash(stdout: &[u8], stderr: &[u8]) -> Vec<u8> {
    let source = if stdout.is_empty() { stderr } else { stdout };
    let trimmed = source.trim_ascii_start();
    let mut output = Vec::with_capacity(stdout.len() + stderr.len());
    if trimmed.starts_with(b"Saved working directory") {
        if let Some(line) = source
            .split(is_newline)
            .map(<[u8]>::trim_ascii)
            .find(|line| !line.is_empty())
        {
            write_stash_save(line, &mut output);
        }
    } else if !trimmed.is_empty()
        // With `-p` or `--stat`, the changes follow each entry.
        && trimmed
            .trim_ascii_end()
            .split(is_newline)
            .all(|line| line.starts_with(b"stash@{"))
    {
        for line in trimmed.trim_ascii_end().split(is_newline) {
            write_stash_list(line.trim_ascii(), &mut output);
        }
    } else {
        output.extend_from_slice(stdout);
        output.extend_from_slice(stderr);
    }
    output
}

fn write_stash_save(line: &[u8], output: &mut Vec<u8>) {
    let branch_start = find_subslice(line, b" WIP on ")
        .map(|position| position + b" WIP on ".len())
        .or_else(|| find_subslice(line, b" On ").map(|position| position + b" On ".len()));
    let Some(branch_start) = branch_start else {
        output.extend_from_slice(line);
        output.push(b'\n');
        return;
    };
    write_stash_body(b"$", &line[branch_start..], output);
}

fn write_stash_list(line: &[u8], output: &mut Vec<u8>) {
    let Some(open) = line.iter().position(|byte| *byte == b'{') else {
        return;
    };
    let Some(relative_close) = line[open..].iter().position(|byte| *byte == b'}') else {
        return;
    };
    let close = open + relative_close;
    let mut prefix = b"$".to_vec();
    prefix.extend_from_slice(&line[open + 1..close]);
    let body = line[close + 1..]
        .strip_prefix(b": ")
        .unwrap_or(&line[close + 1..]);
    let after_on = body
        .strip_prefix(b"WIP on ")
        .or_else(|| body.strip_prefix(b"On "));
    if let Some(after_on) = after_on {
        write_stash_body(&prefix, after_on, output);
    } else {
        output.extend_from_slice(&prefix);
        output.push(b' ');
        output.extend_from_slice(body);
        output.push(b'\n');
    }
}

fn write_stash_body(prefix: &[u8], after_on: &[u8], output: &mut Vec<u8>) {
    output.extend_from_slice(prefix);
    output.push(b' ');
    if let Some(colon) = after_on.iter().position(|byte| *byte == b':') {
        output.extend_from_slice(&after_on[..colon]);
        let remainder = after_on[colon + 1..].trim_ascii_start();
        if !remainder.is_empty() {
            output.push(b' ');
            output.extend_from_slice(remainder);
        }
    } else {
        output.extend_from_slice(after_on);
    }
    output.push(b'\n');
}

use super::find_subslice;
use crate::filters::{is_newline, starts_with_any};
