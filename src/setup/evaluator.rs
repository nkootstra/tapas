use std::io::{self, Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};

use super::Target;
use super::command_list;
use super::hooks::{
    claude_auto_read_only, codex_command, codex_read_only, eligible, event_command, literal_words,
    reads_local_files, shell_escape, shell_words, words_read_only,
};
use super::json::{self, Value};

pub(crate) const MAX_HOOK_INPUT: u64 = 64 * 1024;

/// Copilot also sends the command's output. It moves output of more than about
/// 50 KB to a file before the hook runs, and JSON escapes make the rest longer.
const MAX_OUTPUT_HOOK_INPUT: u64 = 1024 * 1024;

/// The link to Tapas that setup creates for agents whose permission rules see
/// the rewritten command. See [`read_launcher_permits`].
pub(super) const READ_LAUNCHER: &str = "tapas-read";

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
    if target != Target::Cursor {
        return evaluate(target, stdin, stdout);
    }
    // Cursor can block the command when the answer is not a JSON object, so
    // give an empty one to leave the command alone, also after an error.
    let mut answer = Vec::new();
    if evaluate(target, stdin, &mut answer).is_err() || answer.is_empty() {
        answer = b"{}\n".to_vec();
    }
    stdout.write_all(&answer)?;
    Ok(0)
}

fn evaluate(target: Target, stdin: &mut dyn Read, stdout: &mut dyn Write) -> io::Result<i32> {
    let limit = if target == Target::Copilot {
        MAX_OUTPUT_HOOK_INPUT
    } else {
        MAX_HOOK_INPUT
    };
    let mut input = Vec::new();
    stdin.take(limit + 1).read_to_end(&mut input)?;
    if input.len() as u64 > limit {
        return Ok(0);
    }
    let Ok(value) = json::parse(&input) else {
        return Ok(0);
    };
    if target == Target::Copilot {
        if let Some(result) = shortened_result(&value) {
            let reply = Value::Object(vec![(b"modifiedResult".to_vec(), result)]);
            stdout.write_all(&json::serialize(&reply))?;
            stdout.write_all(b"\n")?;
        }
        return Ok(0);
    }
    if !accepts_hook_event(target, &value) {
        return Ok(0);
    }
    if value.get(b"tool_input").is_some_and(runs_in_background) {
        return Ok(0);
    }
    let Some(command) = event_command(&value) else {
        return Ok(0);
    };
    let cwd = match value.get(b"cwd") {
        Some(Value::String(cwd)) => Some(cwd.as_slice()),
        _ => None,
    };
    let Some(updated_command) = rewrite(target, command, cwd, in_auto_mode(&value))? else {
        return Ok(0);
    };
    if target == Target::OpenCode {
        stdout.write_all(&updated_command)?;
        stdout.write_all(b"\n")?;
        return Ok(0);
    }

    let mut updated_input = value
        .get(b"tool_input")
        .cloned()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "tool_input disappeared"))?;
    updated_input
        .insert(b"command", Value::String(updated_command))
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "tool_input is not an object"))?;

    if target == Target::Cursor {
        let output = Value::Object(vec![(b"updated_input".to_vec(), updated_input)]);
        stdout.write_all(&json::serialize(&output))?;
        stdout.write_all(b"\n")?;
        return Ok(0);
    }
    let mut hook_output = Vec::with_capacity(2 + usize::from(target.grants_rewrite_permission()));
    hook_output.push((
        b"hookEventName".to_vec(),
        Value::String(target.hook_event().to_vec()),
    ));
    if target.grants_rewrite_permission() {
        hook_output.push((
            b"permissionDecision".to_vec(),
            Value::String(b"allow".to_vec()),
        ));
    }
    let input_key = if target == Target::Gemini {
        &b"tool_input"[..]
    } else {
        b"updatedInput"
    };
    hook_output.push((input_key.to_vec(), updated_input));
    let output = Value::Object(vec![(
        b"hookSpecificOutput".to_vec(),
        Value::Object(hook_output),
    )]);
    stdout.write_all(&json::serialize(&output))?;
    stdout.write_all(b"\n")?;
    Ok(0)
}

/// The command a hook would run instead of `call`, if it would change it.
/// `--discover` asks this too, so its answer cannot drift from the hooks'.
pub(crate) fn rewrite(
    target: Target,
    call: &[u8],
    cwd: Option<&[u8]>,
    auto: bool,
) -> io::Result<Option<Vec<u8>>> {
    if target != Target::Codex {
        return wrap_commands(target, call, cwd, auto);
    }
    let Some(command) = cwd.and_then(|cwd| codex_command(call, cwd)) else {
        return Ok(None);
    };
    let mut updated = command.environment.to_vec();
    updated.extend_from_slice(&launcher(target)?);
    updated.extend_from_slice(&command.command);
    Ok(Some(updated))
}

/// Copilot's result of a shell call with its output shortened, or `None` to
/// leave the result alone. The text ends with a line that has the exit code.
fn shortened_result(event: &Value) -> Option<Value> {
    if event.get(b"toolName")?.as_str()? != "bash" {
        return None;
    }
    let mut result = event.get(b"toolResult")?.clone();
    let text = result.get(b"textResultForLlm")?.as_str()?;
    let (output, status) = text.rsplit_once('\n')?;
    // A command that still runs in the background has no exit code here.
    let exit_code = status
        .strip_prefix("<shellId: ")?
        .strip_suffix('>')?
        .rsplit_once(" completed with exit code ")?
        .1
        .parse()
        .ok()?;
    // Copilot saved the whole output to a file and shows where.
    // A `cd` that failed left the next command in another directory.
    if output.starts_with("Output too large to read at once") || output.contains(": cd: ") {
        return None;
    }
    let call = event
        .get(b"toolArgs")?
        .get(b"command")?
        .as_str()?
        .as_bytes();
    let commands = command_list::split(call)?;
    let (last, earlier) = commands.split_last()?;
    // The output and exit code must belong to the last command.
    let silent = |command: &[u8]| {
        is_assignment(command)
            || shell_words(command)
                .is_some_and(|words| matches!(words[0].as_slice(), b"cd" | b"true"))
    };
    if !earlier.iter().all(|span| silent(&call[span.clone()])) {
        return None;
    }
    let command = without_stderr_redirects(&call[last.clone()]);
    let command = &command[prefix_width(command)..];
    let input = [output, "\n"].concat().into_bytes();
    let mut shortened = if stage_after_line_limit(command).as_deref() == Some(b"--group-hits") {
        let grouped = crate::filters::listing::group_hits(&input);
        (grouped.len() < input.len()).then_some(grouped)?
    } else {
        if !eligible(command) {
            return None;
        }
        let words = shell_words(command)?;
        let argv: Vec<_> = words
            .iter()
            .map(|word| std::ffi::OsString::from_vec(word.clone()))
            .collect();
        let (shortened, report) = crate::process::filter_agent_output(&argv, input, exit_code)?;
        if !keeps_diagnostics(&words, output, &shortened, &report) {
            return None;
        }
        std::str::from_utf8(&shortened).ok()?;
        crate::cli::compaction::record_if_enabled(&report);
        shortened
    };
    if shortened.last() != Some(&b'\n') {
        shortened.push(b'\n');
    }
    shortened.extend_from_slice(status.as_bytes());
    std::str::from_utf8(&shortened).ok()?;
    result
        .insert(b"textResultForLlm", Value::String(shortened))
        .ok()?;
    Some(result)
}

/// Whether shortening kept what the command may have written to stderr. The
/// filters expect stderr apart, but Copilot reports both streams as one text.
fn keeps_diagnostics(
    words: &[Vec<u8>],
    output: &str,
    shortened: &[u8],
    report: &crate::process::RunReport,
) -> bool {
    let program = words[0].as_slice();
    // This filter keeps every line it does not know.
    if program == b"cargo"
        && words.get(1).is_some_and(|word| word == b"test")
        && report.filter_name == "test-tools"
    {
        return true;
    }
    let reads = words_read_only(words);
    // A failure can have its cause in a line without any telling word, and Git
    // reports what it changed on stderr.
    if shortened.trim_ascii().is_empty() || !reads && (report.exit_code != 0 || program == b"git") {
        return false;
    }
    let shortened = String::from_utf8_lossy(shortened);
    output.lines().all(|line| {
        let diagnostic = if reads {
            line.split_once(": ").is_some_and(|(prefix, _)| {
                ["error", "fatal", "hint", "warning"]
                    .iter()
                    .any(|word| prefix.eq_ignore_ascii_case(word))
                    || prefix.as_bytes() == program
            })
        } else {
            let line = line.to_ascii_lowercase();
            [
                "error",
                "warn",
                "fail",
                "fatal",
                "cannot",
                "unable",
                "denied",
                "not ",
                "leak",
                "panic",
                "err!",
                "n't ",
                "refused",
                "skip",
                "timed out",
                "unset",
                "no space",
            ]
            .iter()
            .any(|word| line.contains(word))
        };
        !diagnostic || shortened.contains(line.trim())
    })
}

fn launcher(target: Target) -> io::Result<Vec<u8>> {
    let mut launcher = match read_launcher() {
        Some(path) if target.rewrites_local_reads_only() => {
            // Agents save an approval under the name as written and compare it
            // with the next command, so quote it only when the shell needs it.
            let plain = |byte: &u8| byte.is_ascii_alphanumeric() || b"/._-".contains(byte);
            if path.as_encoded_bytes().iter().all(plain) {
                path.into_encoded_bytes()
            } else {
                shell_escape(&path)
            }
        }
        _ => shell_escape(std::env::current_exe()?.as_os_str()),
    };
    launcher.push(b' ');
    Ok(launcher)
}

/// The name this process was started with, when that is `tapas-read`.
pub(crate) fn read_launcher() -> Option<std::ffi::OsString> {
    std::env::args_os()
        .next()
        .filter(|name| std::path::Path::new(name).file_name() == Some(READ_LAUNCHER.as_ref()))
}

/// Whether `tapas-read` may run with these arguments: as a hook, as the stage
/// the hook adds after `head`, or for a command that reads local files.
pub(crate) fn read_launcher_permits(args: &[std::ffi::OsString]) -> bool {
    args.first()
        .is_some_and(|first| first == "--hook-eval" || first == "--group-hits")
        || !args.is_empty()
            && reads_local_files(
                &args
                    .iter()
                    .map(|arg| arg.as_bytes().to_vec())
                    .collect::<Vec<_>>(),
            )
}

// Puts the launcher in front of each supported command in a shell list and
// keeps every other byte, so the operators still decide what runs.
fn wrap_commands(
    target: Target,
    call: &[u8],
    cwd: Option<&[u8]>,
    auto: bool,
) -> io::Result<Option<Vec<u8>>> {
    // Auto mode reviews every command, so there none may stay unknown.
    let commands = if auto {
        command_list::split(call).unwrap_or_default()
    } else {
        command_list::split_leading(call)
    };
    if target.rewrites_local_reads_only() && read_launcher().is_none() {
        return Ok(None);
    }
    // The classifier reviews the whole call, so one command it would refuse
    // behind a launcher keeps the others unwrapped too.
    if target == Target::Claude
        && auto
        && !commands.iter().all(|span| {
            let command = without_stderr_redirects(&call[span.clone()]);
            only_reads(command) || is_inert_builtin(command) || is_assignment(command)
        })
    {
        return Ok(None);
    }
    let launcher = launcher(target)?;
    let mut updated = Vec::with_capacity(call.len() + launcher.len());
    let mut copied = 0;
    for span in commands {
        let command = without_stderr_redirects(&call[span.clone()]);
        // A variable can make a command that only reads run another program, so
        // agents that approve reads get those as written.
        let prefix = if target.rewrites_local_reads_only() {
            0
        } else {
            prefix_width(command)
        };
        let start = span.start + prefix;
        let command = &command[prefix..];
        if let Some(stage) = stage_after_line_limit(command)
            && (stage == b"--group-hits" || !target.rewrites_local_reads_only() && !auto)
        {
            let end = span.start + call[span].trim_ascii_end().len();
            updated.extend_from_slice(&call[copied..end]);
            updated.extend_from_slice(b" | ");
            updated.extend_from_slice(&launcher);
            updated.extend_from_slice(&stage);
            copied = end;
            continue;
        }
        if target == Target::Claude
            && (runs_git_in_claude_worktree(command, cwd)
                || auto && !claude_auto_read_only(command))
            || !accepts_command(target, command)
                && (target.rewrites_local_reads_only() || !plugin_accepts(command, cwd))
        {
            continue;
        }
        updated.extend_from_slice(&call[copied..start]);
        updated.extend_from_slice(&launcher);
        copied = start;
    }
    if updated.is_empty() {
        return Ok(None);
    }
    updated.extend_from_slice(&call[copied..]);
    Ok(Some(updated))
}

// The arguments of the Tapas stage that shortens what `head` or `tail` lets
// through, for a numbered search or for a build, test or package command.
// Plain `grep` filters may stand in between. Shortening after `head` or `tail`
// keeps the lines they pick and lets the command stop early.
fn stage_after_line_limit(pipeline: &[u8]) -> Option<Vec<u8>> {
    let (mut command, last) = last_stage(pipeline)?;
    if !limits_lines(last) {
        return None;
    }
    let mut whole = true;
    loop {
        command = without_stderr_redirects(command);
        if let Some(words) = shell_words(command) {
            let argv: Vec<_> = words.iter().map(Vec::as_slice).collect();
            return if crate::filters::listing::has_numbered_hits(&argv) {
                Some(b"--group-hits".to_vec())
            } else if (reports_line_by_line(&words) || whole && is_image_build_or_job_log(&argv))
                && !crate::invocation_policy::requests_passthrough(&argv)
                && eligible(command)
            {
                Some([b"--filter-output ", command.trim_ascii()].concat())
            } else {
                None
            };
        }
        match last_stage(command) {
            Some((earlier, stage)) if keeps_whole_lines(stage) => {
                command = earlier;
                whole = false;
            }
            _ => return None,
        }
    }
}

/// Whether a stage is `head` or `tail` with a plain line count. Those forms exit
/// 0, as the added stage does.
fn limits_lines(stage: &[u8]) -> bool {
    let mut words = stage
        .split(u8::is_ascii_whitespace)
        .filter(|word| !word.is_empty());
    if !matches!(words.next(), Some(b"head" | b"tail")) {
        return false;
    }
    let lines = match (words.next(), words.next(), words.next()) {
        (None, ..) => Some(&b"10"[..]),
        (Some(b"-n"), Some(lines), None) => Some(lines),
        (Some(option), None, _) => option
            .strip_prefix(b"-n")
            .or_else(|| option.strip_prefix(b"-")),
        _ => None,
    };
    // Some versions of `head` fail on a zero or very large count.
    matches!(lines, Some([b'1'..=b'9', rest @ ..]) if rest.len() < 9 && rest.iter().all(u8::is_ascii_digit))
}

/// Commands whose filters drop known noise line by line, so they also work on a
/// part of the output.
fn reports_line_by_line(words: &[Vec<u8>]) -> bool {
    const PROGRAMS: &[u8] = b"biome bun bunx cargo dotnet eslint go gradle gradlew jest mocha mvn \
        mvnw npm npx phpunit pnpm pytest swift tsc turbo uv uvx vitest xcodebuild yarn";
    let is_listed = |word: &[u8]| {
        crate::catalog::is_word(PROGRAMS, crate::catalog::command_basename_bytes(word))
    };
    let argv: Vec<_> = words
        .iter()
        .map(|word| std::ffi::OsString::from_vec(word.clone()))
        .collect();
    let inner = &crate::process::invocation::classify(&argv).logical_argv[0];
    is_listed(&words[0]) || words[0].ends_with(b"timeout") && is_listed(inner.as_bytes())
}

/// `docker build`, `docker buildx build` and `gh run view 1 --log-failed`. Their
/// filters leave out whole steps, so lines that a `grep` picked stay as they are.
fn is_image_build_or_job_log(argv: &[&[u8]]) -> bool {
    match argv {
        [b"docker", b"build", ..] | [b"docker", b"buildx", b"build", ..] => true,
        [b"gh", b"run", b"view", options @ ..] => options
            .iter()
            .any(|option| matches!(*option, b"--log" | b"--log-failed")),
        _ => false,
    }
}

/// Cuts a pipeline at its last `|` outside quotes.
fn last_stage(pipeline: &[u8]) -> Option<(&[u8], &[u8])> {
    let (mut pipe, mut quote, mut escaped) = (None, None, false);
    for (index, &byte) in pipeline.iter().enumerate() {
        if std::mem::take(&mut escaped) {
            continue;
        }
        match byte {
            b'\\' if quote != Some(b'\'') => escaped = true,
            b'\'' | b'"' if quote.is_none() => quote = Some(byte),
            _ if quote == Some(byte) => quote = None,
            b'|' if quote.is_none() => pipe = Some(index),
            _ => {}
        }
    }
    pipe.map(|pipe| (&pipeline[..pipe], &pipeline[pipe + 1..]))
}

/// Whether a stage is `grep` with one pattern and options that only choose
/// which lines pass.
fn keeps_whole_lines(stage: &[u8]) -> bool {
    let Some(words) = literal_words(without_stderr_redirects(stage)) else {
        return false;
    };
    let mut patterns = words[1..].iter().filter(|word| match word.as_slice() {
        [b'-', flags @ ..] => !flags.iter().all(|flag| b"EFivwx".contains(flag)),
        _ => true,
    });
    words[0] == b"grep"
        && patterns.next().is_some_and(|word| !word.starts_with(b"-"))
        && patterns.next().is_none()
}

// Drops trailing `2>&1` and `2>/dev/null` before a command is recognized. Both
// act on the launcher as they would on the command, because Tapas writes each
// stream's output back to that stream.
fn without_stderr_redirects(mut command: &[u8]) -> &[u8] {
    loop {
        command = command.trim_ascii_end();
        let Some(rest) = [&b"2>&1"[..], b"2>/dev/null", b"2> /dev/null"]
            .iter()
            .find_map(|redirect| command.strip_suffix(*redirect))
            .filter(|rest| rest.last().is_some_and(u8::is_ascii_whitespace))
        else {
            return command;
        };
        command = rest;
    }
}

/// Whether every stage of a pipeline only reads.
fn only_reads(command: &[u8]) -> bool {
    let command = without_stderr_redirects(command);
    if claude_auto_read_only(command) || is_plain_reader(command) {
        return true;
    }
    last_stage(command).is_some_and(|(earlier, last)| only_reads(last) && only_reads(earlier))
}

/// Readers that may stand beside a rewritten command in auto mode. They are
/// never rewritten there themselves.
fn is_plain_reader(command: &[u8]) -> bool {
    let Some(words) = shell_words(command) else {
        return false;
    };
    match words[0].as_slice() {
        b"cat" | b"cut" | b"head" | b"tail" | b"tr" | b"wc" => true,
        // A second file name is where `uniq` writes.
        b"uniq" => words[1..].iter().all(|word| word.starts_with(b"-")),
        b"sort" => {
            literal_words(command).is_some()
                && words[1..].iter().all(|word| match word.as_slice() {
                    [b'-', flags @ ..] => flags
                        .iter()
                        .all(|flag| b"bdfghknrsuV0123456789,".contains(flag)),
                    _ => true,
                })
        }
        // Only line numbers, because a script can also write files.
        b"sed" => {
            literal_words(command).is_some()
                && matches!(&words[1..], [quiet, script, files @ ..]
                    if quiet == b"-n"
                        && script.iter().all(|byte| b"0123456789,;$p ".contains(byte))
                        && !files.iter().any(|file| file.starts_with(b"-")))
        }
        _ => false,
    }
}

fn is_inert_builtin(command: &[u8]) -> bool {
    shell_words(command)
        .is_some_and(|words| matches!(words[0].as_slice(), b"cd" | b"echo" | b"pwd" | b"true"))
}

/// The length of what stands before a command and leaves its output alone, as in
/// `CI=1 npm test`, `env CI=1 npm test` and `time npm test`.
fn prefix_width(command: &[u8]) -> usize {
    // Where the word after the one at `start` begins, if that one is accepted.
    let skip = |start: usize, accepts: &dyn Fn(&[u8]) -> bool| {
        let rest = &command[start..];
        let (word, after) = rest.split_at(word_width(rest));
        let next = after.iter().position(|byte| !b" \t".contains(byte))?;
        accepts(word).then_some(start + word.len() + next)
    };
    let skip_assignments = |mut width| {
        while let Some(next) = skip(width, &|word| {
            is_assignment(word) && !changes_launcher(word)
        }) {
            width = next;
        }
        width
    };
    let width = skip_assignments(skip(0, &|word| word == b"time").unwrap_or(0));
    // Without a variable, `env` has options or prints the variables.
    let env = skip(width, &|word| word == b"env").unwrap_or(width);
    let end = skip_assignments(env);
    if end > env { end } else { width }
}

/// How far the first word of a command reaches.
fn word_width(command: &[u8]) -> usize {
    let (mut quote, mut escaped) = (None, false);
    command
        .iter()
        .position(|&byte| {
            if std::mem::take(&mut escaped) {
                return false;
            }
            match byte {
                b'\\' if quote != Some(b'\'') => escaped = true,
                b'\'' | b'"' if quote.is_none() => quote = Some(byte),
                _ if quote == Some(byte) => quote = None,
                _ => return quote.is_none() && byte.is_ascii_whitespace(),
            }
            false
        })
        .unwrap_or(command.len())
}

/// Whether an assignment would change how Tapas itself starts.
fn changes_launcher(assignment: &[u8]) -> bool {
    assignment.starts_with(b"DYLD_") || assignment.starts_with(b"LD_")
}

// Accepts only `NAME=value`, not `NAME=value command`.
fn is_assignment(command: &[u8]) -> bool {
    let Some(equals) = command.iter().position(|byte| *byte == b'=') else {
        return false;
    };
    let (name, value) = (&command[..equals], &command[equals + 1..]);
    !name.is_empty()
        && !name[0].is_ascii_digit()
        && name
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
        && !value.first().is_some_and(u8::is_ascii_whitespace)
        && shell_words(&[b"echo ", value].concat()).is_some_and(|words| words.len() <= 2)
}

fn plugin_accepts(command: &[u8], cwd: Option<&[u8]>) -> bool {
    let Some(cwd) = cwd else {
        return false;
    };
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
}

fn accepts_command(target: Target, command: &[u8]) -> bool {
    eligible(command)
        && (target != Target::Codex || codex_read_only(command))
        && (!target.rewrites_local_reads_only()
            || claude_auto_read_only(command)
                && shell_words(command).is_some_and(|words| reads_local_files(&words)))
}

// Claude Code refuses git behind any launcher in a worktree-isolated session,
// because it cannot prove the launcher keeps git on that worktree.
fn runs_git_in_claude_worktree(command: &[u8], cwd: Option<&[u8]>) -> bool {
    let Some(cwd) = cwd else {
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
pub(crate) fn runs_in_background(input: &Value) -> bool {
    [&b"run_in_background"[..], b"is_background"]
        .iter()
        .any(|key| input.get(key) == Some(&Value::Bool(true)))
}

fn accepts_hook_event(target: Target, value: &Value) -> bool {
    target != Target::Codex
        || matches!(
            (value.get(b"hook_event_name"), value.get(b"tool_name")),
            (Some(Value::String(event)), Some(Value::String(tool)))
                if event == b"PreToolUse" && tool == b"Bash"
        )
}
