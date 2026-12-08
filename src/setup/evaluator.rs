use std::io::{self, Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};

use super::Target;
use super::hooks::{
    claude_auto_read_only, codex_command, codex_read_only, eligible, event_command, shell_escape,
    shell_words,
};
use super::json::{self, Value};

const MAX_HOOK_INPUT: u64 = 64 * 1024;

pub fn hook_eval(
    stdin: &mut dyn Read,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
    self_check: bool,
) -> io::Result<i32> {
    hook_eval_for_target(Target::Claude, stdin, stdout, stderr, self_check)
}

pub fn hook_eval_for_target(
    target: Target,
    stdin: &mut dyn Read,
    stdout: &mut dyn Write,
    _stderr: &mut dyn Write,
    self_check: bool,
) -> io::Result<i32> {
    if self_check {
        return Ok(i32::from(!accepts_command(target, b"git status")));
    }
    let mut input = Vec::new();
    stdin.take(MAX_HOOK_INPUT + 1).read_to_end(&mut input)?;
    if input.len() as u64 > MAX_HOOK_INPUT {
        return Ok(0);
    }
    let Ok(value) = json::parse(&input) else {
        return Ok(0);
    };
    if !accepts_hook_event(target, &value) {
        return Ok(0);
    }
    if runs_in_background(&value) {
        return Ok(0);
    }
    let Some(command) = event_command(&value) else {
        return Ok(0);
    };
    // Agents routinely write `cd <dir> && <command>`. Codex keeps its narrower
    // allowlist; Claude and OpenCode wrap the command after the `cd`.
    let (lead, command) = match target {
        Target::Codex => (&b""[..], command),
        Target::Claude | Target::OpenCode => {
            split_cd_prefix(command).unwrap_or((&b""[..], command))
        }
    };
    if target == Target::Claude && runs_git_in_claude_worktree(command, &value) {
        return Ok(0);
    }
    if target == Target::Claude && in_auto_mode(&value) && !claude_auto_read_only(command) {
        return Ok(0);
    }
    let dynamic = target != Target::Codex
        && !accepts_command(target, command)
        && value
            .get(b"cwd")
            .and_then(|cwd| match cwd {
                Value::String(cwd) => Some(cwd),
                _ => None,
            })
            .is_some_and(|cwd| {
                let Some(words) = shell_words(command) else {
                    return false;
                };
                let argv = words
                    .into_iter()
                    .map(std::ffi::OsString::from_vec)
                    .collect::<Vec<_>>();
                crate::plugins::hook_should_wrap(
                    &argv,
                    std::path::Path::new(std::ffi::OsStr::from_bytes(cwd)),
                )
            });
    let (environment, command) = match target {
        Target::OpenCode if accepts_command(target, command) || dynamic => {
            let executable = std::env::current_exe()?;
            let mut updated = lead.to_vec();
            updated.extend_from_slice(&shell_escape(executable.as_os_str()));
            updated.push(b' ');
            updated.extend_from_slice(command);
            stdout.write_all(&updated)?;
            stdout.write_all(b"\n")?;
            return Ok(0);
        }
        Target::Claude if accepts_command(target, command) || dynamic => {
            (b"".as_slice(), command.to_vec())
        }
        Target::Codex => {
            let Some(Value::String(cwd)) = value.get(b"cwd") else {
                return Ok(0);
            };
            let Some(command) = codex_command(command, cwd) else {
                return Ok(0);
            };
            (command.environment, command.command)
        }
        Target::Claude | Target::OpenCode => return Ok(0),
    };

    let mut updated_input = value
        .get(b"tool_input")
        .cloned()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "tool_input disappeared"))?;
    let executable = std::env::current_exe()?;
    let mut updated_command = lead.to_vec();
    updated_command.extend_from_slice(environment);
    updated_command.extend_from_slice(&shell_escape(executable.as_os_str()));
    updated_command.push(b' ');
    updated_command.extend_from_slice(&command);
    updated_input
        .insert(b"command", Value::String(updated_command))
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "tool_input is not an object"))?;

    let mut hook_output = Vec::with_capacity(2 + usize::from(target.grants_rewrite_permission()));
    hook_output.push((
        b"hookEventName".to_vec(),
        Value::String(b"PreToolUse".to_vec()),
    ));
    if target.grants_rewrite_permission() {
        hook_output.push((
            b"permissionDecision".to_vec(),
            Value::String(b"allow".to_vec()),
        ));
    }
    hook_output.push((b"updatedInput".to_vec(), updated_input));
    let output = Value::Object(vec![(
        b"hookSpecificOutput".to_vec(),
        Value::Object(hook_output),
    )]);
    stdout.write_all(&json::serialize(&output))?;
    stdout.write_all(b"\n")?;
    Ok(0)
}

// Splits `cd <dir> && <rest>` into the verbatim `cd <dir> && ` prefix and the
// remainder, so only the real command is wrapped. The prefix must be exactly a
// `cd` with one plain, non-option directory word and a single `&&`; anything
// the shell parser rejects (expansions, further operators) is left alone.
fn split_cd_prefix(command: &[u8]) -> Option<(&[u8], &[u8])> {
    let operator = command.windows(2).position(|pair| pair == b"&&")?;
    let words = shell_words(&command[..operator])?;
    let [program, directory] = words.as_slice() else {
        return None;
    };
    if program != b"cd" || directory.first() == Some(&b'-') {
        return None;
    }
    let rest = &command[operator + 2..];
    let start = rest.iter().position(|byte| !byte.is_ascii_whitespace())?;
    Some((&command[..operator + 2 + start], &rest[start..]))
}

fn accepts_command(target: Target, command: &[u8]) -> bool {
    eligible(command) && (target != Target::Codex || codex_read_only(command))
}

// Claude Code refuses git behind any launcher in a worktree-isolated session,
// because it cannot prove the launcher keeps git on that worktree.
fn runs_git_in_claude_worktree(command: &[u8], value: &Value) -> bool {
    let Some(Value::String(cwd)) = value.get(b"cwd") else {
        return false;
    };
    let in_worktree = std::path::Path::new(std::ffi::OsStr::from_bytes(cwd))
        .ancestors()
        .any(|path| {
            path.file_name() == Some(std::ffi::OsStr::new("worktrees"))
                && path.parent().and_then(std::path::Path::file_name)
                    == Some(std::ffi::OsStr::new(".claude"))
        });
    in_worktree
        && shell_words(command).is_some_and(|words| {
            words
                .first()
                .is_some_and(|program| crate::catalog::command_basename_bytes(program) == b"git")
        })
}

// Claude Code sends `permission_mode` with every PreToolUse event. In auto mode
// a classifier reviews the command before the hook rewrites it and denies
// mutating commands that arrive behind a launcher, so only read-only forms are
// rewritten there.
fn in_auto_mode(value: &Value) -> bool {
    matches!(value.get(b"permission_mode"), Some(Value::String(mode)) if mode == b"auto")
}

// A background call is a server or long job whose output the agent polls
// while it runs. Tapas would hold that output until exit, so leave it alone.
fn runs_in_background(value: &Value) -> bool {
    matches!(
        value
            .get(b"tool_input")
            .and_then(|input| input.get(b"run_in_background")),
        Some(Value::Bool(true))
    )
}

fn accepts_hook_event(target: Target, value: &Value) -> bool {
    target != Target::Codex
        || matches!(
            (value.get(b"hook_event_name"), value.get(b"tool_name")),
            (Some(Value::String(event)), Some(Value::String(tool)))
                if event == b"PreToolUse" && tool == b"Bash"
        )
}
