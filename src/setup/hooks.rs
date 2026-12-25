pub(super) fn parse_config(
    existing: Option<&[u8]>,
    config_name: &str,
    stderr: &mut dyn Write,
) -> io::Result<Value> {
    let input = existing.unwrap_or(b"{}");
    if existing.is_some()
        && (input.is_empty()
            || input.iter().all(u8::is_ascii_whitespace)
            || input.starts_with(&[0xef, 0xbb, 0xbf])
            || std::str::from_utf8(input).is_err())
    {
        writeln!(stderr, "{config_name}: invalid JSON")?;
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("invalid {config_name}"),
        ));
    }
    match json::parse(input) {
        Ok(value @ Value::Object(_)) => Ok(value),
        _ => {
            writeln!(stderr, "{config_name}: invalid JSON")?;
            Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("invalid {config_name}"),
            ))
        }
    }
}

#[cfg(test)]
pub(super) fn ensure_hook(root: &mut Value, hook_command: &[u8]) -> Result<bool, ()> {
    if root.get(b"hooks").is_none() {
        root.insert(b"hooks", Value::object()).map_err(|_| ())?;
    }
    let hooks = root.get_mut(b"hooks").ok_or(())?;
    if !matches!(hooks, Value::Object(_)) {
        return Err(());
    }
    if hooks.get(b"PreToolUse").is_none() {
        hooks
            .insert(b"PreToolUse", Value::Array(Vec::new()))
            .map_err(|_| ())?;
    }
    let Value::Array(entries) = hooks.get_mut(b"PreToolUse").ok_or(())? else {
        return Err(());
    };
    let entry = hook_entry(Target::Claude, hook_command);
    if entries.contains(&entry) {
        return Ok(true);
    }
    entries.push(entry);
    Ok(false)
}

pub(super) fn hook_entry(target: Target, hook_command: &[u8]) -> Value {
    let (matcher, timeout) = target.hook_matcher_and_timeout();
    let matcher = (b"matcher".to_vec(), Value::String(matcher.to_vec()));
    let mut handler = vec![
        (b"type".to_vec(), Value::String(b"command".to_vec())),
        (b"command".to_vec(), Value::String(hook_command.to_vec())),
        (b"timeout".to_vec(), Value::Number(timeout.to_vec())),
    ];
    if target == Target::Cursor {
        handler.push(matcher);
        return Value::Object(handler);
    }
    if target == Target::Droid {
        // Without this, Droid rates every rewritten command as high risk.
        handler.push((b"preserveRiskLevel".to_vec(), Value::Bool(true)));
    }
    Value::Object(vec![
        matcher,
        (
            b"hooks".to_vec(),
            Value::Array(vec![Value::Object(handler)]),
        ),
    ])
}

pub(super) fn hook_exists(root: &Value, target: Target, owned_entry: &Value) -> Result<bool, ()> {
    let hooks = if target.events_at_root() {
        root
    } else if let Some(hooks) = root.get(b"hooks") {
        hooks
    } else {
        return Ok(false);
    };
    if !matches!(hooks, Value::Object(_)) {
        return Err(());
    }
    let Some(events) = hooks.get(target.hook_event()) else {
        return Ok(false);
    };
    let Value::Array(entries) = events else {
        return Err(());
    };
    Ok(entries.contains(owned_entry))
}

#[cfg(test)]
pub(super) fn nested_hook_exists(entries: &[Value], hook_command: &[u8]) -> bool {
    entries.iter().any(|entry| {
        let Some(Value::Array(handlers)) = entry.get(b"hooks") else {
            return false;
        };
        handlers.iter().any(|handler| {
            matches!(handler.get(b"command"), Some(Value::String(command)) if command == hook_command)
        })
    })
}

#[cfg(test)]
pub(super) fn remove_hook(root: &mut Value, owned_entry: &Value) -> Result<bool, ()> {
    let Some(hooks) = root.get_mut(b"hooks") else {
        return Ok(false);
    };
    if !matches!(hooks, Value::Object(_)) {
        return Err(());
    }
    let Some(events) = hooks.get_mut(b"PreToolUse") else {
        return Ok(false);
    };
    let Value::Array(entries) = events else {
        return Err(());
    };
    let Some(position) = entries.iter().position(|entry| entry == owned_entry) else {
        return Ok(false);
    };
    entries.remove(position);
    Ok(true)
}

pub(super) fn event_command(value: &Value) -> Option<&[u8]> {
    let Value::String(command) = value.get(b"tool_input")?.get(b"command")? else {
        return None;
    };
    Some(command)
}

pub(super) fn eligible(command: &[u8]) -> bool {
    let Some(words) = shell_words(command) else {
        return false;
    };
    let argv = words
        .into_iter()
        .map(OsString::from_vec)
        .collect::<Vec<_>>();
    crate::process::invocation::is_supported(&argv)
}

pub(super) fn codex_read_only(command: &[u8]) -> bool {
    let Some(words) = literal_words(command) else {
        return false;
    };
    codex_words_read_only(&words)
}

pub(super) struct CodexCommand {
    pub environment: &'static [u8],
    pub command: Vec<u8>,
}

pub(super) fn codex_command(command: &[u8], cwd: &[u8]) -> Option<CodexCommand> {
    let mut words = literal_words(command)?;
    if !codex_words_read_only(&words) {
        return None;
    }
    let program = words[0].clone();
    let resolved = resolve_trusted_program(&program, cwd)?;
    words[0] = resolved.as_os_str().as_bytes().to_vec();
    let environment = match program.as_slice() {
        b"rg" => {
            words.insert(1, b"--no-config".to_vec());
            b"".as_slice()
        }
        b"git" => {
            let subcommand =
                usize::from(words.get(1).is_some_and(|word| word == b"--no-pager")) + 1;
            if matches!(
                words.get(subcommand).map(Vec::as_slice),
                Some(b"diff" | b"log" | b"show")
            ) {
                words.insert(subcommand + 1, b"--no-ext-diff".to_vec());
                words.insert(subcommand + 2, b"--no-textconv".to_vec());
            }
            b"GIT_OPTIONAL_LOCKS=0 GIT_CONFIG_COUNT=3 GIT_CONFIG_KEY_0=core.fsmonitor GIT_CONFIG_VALUE_0=false GIT_CONFIG_KEY_1=log.showSignature GIT_CONFIG_VALUE_1=false GIT_CONFIG_KEY_2=format.pretty GIT_CONFIG_VALUE_2=medium GIT_PAGER= "
                .as_slice()
        }
        _ => b"".as_slice(),
    };
    Some(CodexCommand {
        environment,
        command: shell_join(&words),
    })
}

/// Command forms the Claude hook may rewrite while Claude Code runs in auto
/// mode. The auto-mode classifier reviews the command the model wrote; a
/// launcher prefix on a mutating command reads to it as a bypass attempt and
/// the call is denied, so only read-only forms are rewritten there. File
/// readers such as `cat` are left out: wrapped reads of task output were denied
/// as well.
pub(super) fn claude_auto_read_only(command: &[u8]) -> bool {
    let Some(words) = shell_words(command) else {
        return false;
    };
    // A variable can hold any option, so the program may not have one that
    // writes or runs something.
    if words.iter().any(|word| word.contains(&b'$'))
        && literal_words(command).is_none()
        && !matches!(
            crate::catalog::command_basename_bytes(&words[0]),
            b"diff" | b"du" | b"grep" | b"jq" | b"ls"
        )
    {
        return false;
    }
    words_read_only(&words)
}

/// Whether the command only reads local files. `tapas-read` runs nothing else,
/// so an agent's user can approve that name once. A program given by path could
/// be anything, and the others here use the network or a daemon.
pub(super) fn reads_local_files(words: &[Vec<u8>]) -> bool {
    !words[0].contains(&b'/')
        && !matches!(
            words[0].as_slice(),
            b"curl" | b"docker" | b"docker-compose" | b"gh" | b"lsof"
        )
        && words_read_only(words)
}

pub(super) fn words_read_only(words: &[Vec<u8>]) -> bool {
    let program = crate::catalog::command_basename_bytes(&words[0]);
    let form = |form: &str| {
        form.split(' ').enumerate().all(|(index, word)| {
            word.as_bytes()
                == if index == 0 {
                    Some(program)
                } else {
                    words.get(index).map(Vec::as_slice)
                }
                .unwrap_or_default()
        })
    };
    if !CLAUDE_AUTO_FORMS.iter().any(|entry| form(entry)) {
        return program != b"cat" && program_read_only(program, &words[1..]);
    }
    !CLAUDE_AUTO_REFUSED
        .iter()
        .filter(|(entry, ..)| form(entry))
        .any(|(_, flags, values, long)| {
            words[1..].iter().any(|argument| {
                long.split(' ')
                    .any(|option| argument.starts_with(option.as_bytes()))
                    || flags
                        .bytes()
                        .any(|flag| short_cluster_has_flag(argument, flag, values.as_bytes()))
            })
        })
}

/// Read-only forms beyond the Codex allow-list, as leading words.
const CLAUDE_AUTO_FORMS: &[&str] = &[
    "curl",
    "df",
    "diff",
    "grep",
    "lsof",
    "docker compose config",
    "docker compose images",
    "docker compose logs",
    "docker compose ls",
    "docker compose ps",
    "docker compose version",
    "docker history",
    "docker images",
    "docker info",
    "docker inspect",
    "docker logs",
    "docker port",
    "docker ps",
    "docker top",
    "docker version",
    "docker-compose config",
    "docker-compose images",
    "docker-compose logs",
    "docker-compose ls",
    "docker-compose ps",
    "docker-compose version",
    "gh api",
    "gh issue list",
    "gh issue status",
    "gh issue view",
    "gh pr checks",
    "gh pr diff",
    "gh pr list",
    "gh pr status",
    "gh pr view",
    "gh release list",
    "gh release view",
    "gh repo view",
    "gh run list",
    "gh run view",
    "gh search",
    "gh status",
    "gh workflow list",
    "gh workflow view",
];

/// Options that make an allowed form write or run a program: (form, short flags, short options
/// that take a value, long option prefixes).
const CLAUDE_AUTO_REFUSED: &[(&str, &str, &str, &str)] = &[
    // Pagination runs `pr`.
    ("diff", "l", "CDFILSUWXx", "--pag"),
    (
        "curl",
        "cdDFKoOQTX",
        "AbcCdDeEFHKmoPQrtTuUwxXyYz",
        "--alt-svc --config --cookie-jar --create-dirs --data --dump-header --etag-save --form --hsts --json --libcurl --output --quote --remote-name --request --stderr --trace --upload-file",
    ),
    ("docker compose config", "o", "o", "--output"),
    ("docker-compose config", "o", "o", "--output"),
    (
        "gh api",
        "XfF",
        "FfHpqtX",
        "--method --field --raw-field --input",
    ),
];

fn codex_words_read_only(words: &[Vec<u8>]) -> bool {
    let program = words[0].as_slice();
    if program.contains(&b'/') {
        return false;
    }
    program_read_only(program, &words[1..])
}

fn program_read_only(program: &[u8], arguments: &[Vec<u8>]) -> bool {
    match program {
        b"du" | b"jq" | b"ls" | b"ps" => true,
        // `-o` names an output file, also inside a cluster such as `-ao`, and
        // `-R` writes an HTML file in each directory it descends into.
        b"tree" => !arguments.iter().any(|argument| {
            short_cluster_has_flag(argument, b'o', b"")
                || short_cluster_has_flag(argument, b'R', b"")
                || argument == b"--output"
                || argument.starts_with(b"--output=")
        }),
        b"rg" => !arguments.iter().any(|argument| {
            matches!(
                argument.as_slice(),
                b"--hostname-bin" | b"--pre" | b"--pre-glob" | b"--search-zip" | b"-z"
            ) || argument.starts_with(b"--hostname-bin=")
                || argument.starts_with(b"--pre=")
                || argument.starts_with(b"--pre-glob=")
                || short_cluster_has_flag(argument, b'z', RG_VALUE_SHORT_OPTIONS)
        }),
        b"find" => !arguments.iter().any(|argument| {
            argument == b"-delete"
                || argument.starts_with(b"-exec")
                || argument.starts_with(b"-fls")
                || argument.starts_with(b"-fprint")
                || argument.starts_with(b"-ok")
        }),
        b"git" => git_read_only(arguments),
        _ => false,
    }
}

/// ripgrep short options that consume the rest of their cluster (or the next
/// argument) as a value. A `z` after one of these is data, not the
/// `--search-zip` flag, so a cluster scan must stop at it.
const RG_VALUE_SHORT_OPTIONS: &[u8] = b"ABCMEdefgjmrtT";

fn short_cluster_has_flag(argument: &[u8], flag: u8, value_options: &[u8]) -> bool {
    if argument.len() < 2 || argument[0] != b'-' || argument[1] == b'-' {
        return false;
    }
    for byte in &argument[1..] {
        if *byte == flag {
            return true;
        }
        if value_options.contains(byte) {
            return false;
        }
    }
    false
}

fn resolve_trusted_program(program: &[u8], cwd: &[u8]) -> Option<PathBuf> {
    let cwd = fs::canonicalize(Path::new(OsStr::from_bytes(cwd))).ok()?;
    let workspace = cwd
        .ancestors()
        .find(|ancestor| ancestor.join(".git").exists())
        .unwrap_or(&cwd);
    let path = std::env::var_os("PATH")?;
    for directory in std::env::split_paths(&path) {
        if !directory.is_absolute() {
            continue;
        }
        let candidate = directory.join(OsStr::from_bytes(program));
        let Ok(metadata) = fs::metadata(&candidate) else {
            continue;
        };
        if !metadata.is_file() || metadata.permissions().mode() & 0o111 == 0 {
            continue;
        }
        let resolved = fs::canonicalize(candidate).ok()?;
        if resolved.starts_with(workspace) || path_is_writable_by_others(&resolved) {
            continue;
        }
        return Some(resolved);
    }
    None
}

fn path_is_writable_by_others(path: &Path) -> bool {
    path.ancestors()
        .any(|ancestor| match fs::metadata(ancestor) {
            Ok(metadata) => metadata.permissions().mode() & 0o022 != 0,
            Err(_) => true,
        })
}

fn shell_join(words: &[Vec<u8>]) -> Vec<u8> {
    let mut command = Vec::new();
    for (index, word) in words.iter().enumerate() {
        if index != 0 {
            command.push(b' ');
        }
        command.extend_from_slice(&shell_escape(OsStr::from_bytes(word)));
    }
    command
}

fn git_read_only(arguments: &[Vec<u8>]) -> bool {
    let (subcommand, rest) = match arguments {
        [option, subcommand, rest @ ..] if option == b"--no-pager" => (subcommand.as_slice(), rest),
        [subcommand, rest @ ..] if !subcommand.starts_with(b"-") => (subcommand.as_slice(), rest),
        _ => return false,
    };
    matches!(
        subcommand,
        b"blame" | b"diff" | b"log" | b"show" | b"status"
    ) && !rest.iter().any(|argument| {
        // `--help` opens a manual page, and recreating a merge runs the merge
        // drivers and writes objects. Git accepts `r` for `remerge` and the
        // value as a separate argument.
        matches!(
            argument.as_slice(),
            b"--ext-diff"
                | b"--textconv"
                | b"--show-signature"
                | b"--pretty"
                | b"--output"
                | b"--help"
                | b"--remerge-diff"
                | b"--diff-merges"
        ) || [
            b"--ext-diff=".as_slice(),
            b"--textconv=",
            b"--pretty=",
            b"--output=",
            b"--diff-merges=r",
        ]
        .iter()
        .any(|prefix| argument.starts_with(prefix))
            || has_signature_placeholder(argument)
    })
}

/// `%G?` and its relatives run gpg. Git allows `+`, `-` or a space after `%`.
fn has_signature_placeholder(argument: &[u8]) -> bool {
    argument
        .split(|byte| *byte == b'%')
        .skip(1)
        .any(|rest| matches!(rest, [b'G', ..] | [b'+' | b'-' | b' ', b'G', ..]))
}

/// Splits a command whose arguments are all known before the shell runs it.
pub(super) fn literal_words(command: &[u8]) -> Option<Vec<Vec<u8>>> {
    split_words(command, false)
}

/// Splits a command, keeping arguments such as `src/*.rs`, `~/src` and
/// `$DIR/a.rs` and `src/{a,b}.rs` as written. The shell expands those the same way behind the
/// launcher. A wildcard may not start an argument, so a file name cannot add an
/// option. `variable_width` has the rules for variables.
pub(super) fn shell_words(command: &[u8]) -> Option<Vec<Vec<u8>>> {
    split_words(command, true)
}

fn split_words(command: &[u8], expansions: bool) -> Option<Vec<Vec<u8>>> {
    #[derive(Clone, Copy, Eq, PartialEq)]
    enum Quote {
        Unquoted,
        Single,
        Double,
    }

    let mut words = Vec::new();
    let mut word = Vec::new();
    let mut quote = Quote::Unquoted;
    let mut started = false;
    let mut index = 0usize;
    while index < command.len() {
        let byte = command[index];
        if matches!(byte, b'\n' | b'\r') {
            return None;
        }
        match quote {
            Quote::Single => {
                if byte == b'\'' {
                    quote = Quote::Unquoted;
                } else {
                    push_word_byte(&words, &mut word, byte)?;
                }
            }
            Quote::Double => {
                if byte == b'"' {
                    quote = Quote::Unquoted;
                } else if byte == b'$' && expansions && !words.is_empty() {
                    let rest = &command[index + 1..];
                    // A regular expression such as `"^a$|b$"` has a plain `$`.
                    let width = match rest.first()? {
                        b'"' | b'|' | b')' | b' ' => 0,
                        _ => variable_width(rest, &word)?,
                    };
                    word.extend_from_slice(&command[index..=index + width]);
                    index += width;
                } else if matches!(byte, b'`' | b'$') {
                    return None;
                } else if byte == b'\\' {
                    // POSIX: inside double quotes a backslash escapes only
                    // `$`, `` ` ``, `"`, `\` and newline; before any other
                    // byte it is literal (`"foo\|bar"` keeps its backslash).
                    match command.get(index + 1).copied()? {
                        b'\n' | b'\r' => return None,
                        escaped @ (b'$' | b'`' | b'"' | b'\\') => {
                            index += 1;
                            push_word_byte(&words, &mut word, escaped)?;
                        }
                        _ => push_word_byte(&words, &mut word, byte)?,
                    }
                } else {
                    push_word_byte(&words, &mut word, byte)?;
                }
            }
            Quote::Unquoted => {
                if byte.is_ascii_whitespace() {
                    if started {
                        words.push(std::mem::take(&mut word));
                        started = false;
                    }
                } else if byte == b'$' && expansions && !words.is_empty() {
                    let width = variable_width(&command[index + 1..], &word)?;
                    started = true;
                    word.extend_from_slice(&command[index..=index + width]);
                    index += width;
                } else if byte == b'{'
                    && expansions
                    && !words.is_empty()
                    && word.first().is_some_and(|first| *first != b'-')
                {
                    // Every item becomes an argument that starts with `word`.
                    let width = brace_list_width(&command[index..])?;
                    word.extend_from_slice(&command[index..index + width]);
                    index += width - 1;
                } else if b";|&<>`(){}$#".contains(&byte)
                    || b"*?[]~".contains(&byte)
                        && !(expansions && !words.is_empty() && (!word.is_empty() || byte == b'~'))
                {
                    return None;
                } else if byte == b'\'' {
                    started = true;
                    quote = Quote::Single;
                } else if byte == b'"' {
                    started = true;
                    quote = Quote::Double;
                } else if byte == b'\\' {
                    index += 1;
                    let escaped = command.get(index).copied()?;
                    if matches!(escaped, b'\n' | b'\r') {
                        return None;
                    }
                    started = true;
                    push_word_byte(&words, &mut word, escaped)?;
                } else {
                    started = true;
                    push_word_byte(&words, &mut word, byte)?;
                }
            }
        }
        index += 1;
    }
    if quote != Quote::Unquoted {
        return None;
    }
    if started {
        words.push(word);
    }
    (!words.is_empty()).then_some(words)
}

/// Returns the length of the variable name at the start of `rest`, the text
/// after a `$`. The value is unknown, so only uses that look like part of a path
/// are accepted: a variable that starts an argument needs a `/` after it, and an
/// option may not contain one. The value can still turn out to be an option.
fn variable_width(rest: &[u8], word: &[u8]) -> Option<usize> {
    let width = if rest.starts_with(b"{") {
        braced_name_width(rest)?
    } else {
        rest.iter()
            .position(|byte| !byte.is_ascii_alphanumeric() && *byte != b'_')
            .unwrap_or(rest.len())
    };
    let named = width > 0 && !rest[0].is_ascii_digit();
    let inside_path = match word.first() {
        None => rest.get(width) == Some(&b'/'),
        Some(first) => *first != b'-',
    };
    (named && inside_path).then_some(width)
}

fn push_word_byte(words: &[Vec<u8>], word: &mut Vec<u8>, byte: u8) -> Option<()> {
    // `GIT=/usr/bin/git` sets a variable, although it ends like a path to git.
    if words.is_empty() && (word.len() == 256 || byte == b'=') {
        return None;
    }
    word.push(byte);
    Some(())
}

pub(super) fn hook_command(executable: &OsStr, target: Target) -> Vec<u8> {
    let mut command = shell_escape(executable);
    command.extend_from_slice(b" --hook-eval ");
    command.extend_from_slice(target.name().as_bytes());
    command
}

pub(super) fn shell_escape(value: &OsStr) -> Vec<u8> {
    let mut output = Vec::with_capacity(value.as_bytes().len() + 2);
    output.push(b'\'');
    for byte in value.as_bytes() {
        if *byte == b'\'' {
            output.extend_from_slice(b"'\\''");
        } else {
            output.push(*byte);
        }
    }
    output.push(b'\'');
    output
}

pub(super) fn validate_hook(executable: &Path, target: Target) -> io::Result<bool> {
    for attempt in 0..=5 {
        let result = Command::new(executable)
            .args(["--hook-eval", target.name(), "--self-check"])
            .stdin(Stdio::null())
            .output();
        match result {
            // The kernel can report ETXTBSY briefly for a freshly written
            // executable; retry it the same way the process boundary does.
            Err(error) if error.kind() == io::ErrorKind::ExecutableFileBusy && attempt < 5 => {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            result => {
                let output = result?;
                return Ok(output.status.success()
                    && output.stdout.is_empty()
                    && output.stderr.is_empty());
            }
        }
    }
    unreachable!("the bounded retry loop always returns")
}

pub(super) fn contains_conflicting_integration(input: &[u8]) -> bool {
    parse_with_comments(input).map_or_else(
        || toml_hook_conflict(input),
        |value| json_integration_conflict(&value),
    )
}

/// Droid and Gemini also read settings with comments, which are not valid JSON.
pub(super) fn parse_with_comments(input: &[u8]) -> Option<Value> {
    json::parse(input)
        .or_else(|_| json::parse(&without_comments(input)))
        .ok()
}

/// Removes `//` and `/* */` comments outside JSON strings.
fn without_comments(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let mut quoted = false;
    let mut index = 0;
    while let Some(&byte) = input.get(index) {
        let rest = &input[index..];
        let end: &[u8] = match rest {
            [b'/', b'/', ..] if !quoted => b"\n",
            [b'/', b'*', ..] if !quoted => b"*/",
            _ => {
                let width = if quoted && byte == b'\\' { 2 } else { 1 };
                quoted ^= byte == b'"';
                output.extend(rest.iter().take(width));
                index += width;
                continue;
            }
        };
        index += 2 + rest[2..]
            .windows(end.len())
            .position(|window| window == end)
            .map_or(rest.len(), |position| position + end.len());
    }
    output
}

fn json_integration_conflict(value: &Value) -> bool {
    let Value::Object(fields) = value else {
        return false;
    };
    fields.iter().any(|(key, value)| {
        if matches!(key.as_slice(), b"command" | b"plugin" | b"plugins") {
            return integration_value_conflict(value);
        }
        matches!(
            key.as_slice(),
            b"hooks" | b"PreToolUse" | b"preToolUse" | b"BeforeTool"
        ) && json_integration_conflict(value)
            || matches!(value, Value::Array(items) if items.iter().any(json_integration_conflict))
    })
}

fn integration_value_conflict(value: &Value) -> bool {
    match value {
        Value::String(text) => predecessor_command(text),
        Value::Array(items) => items.iter().any(integration_value_conflict),
        Value::Object(_) => json_integration_conflict(value),
        _ => false,
    }
}

fn predecessor_command(input: &[u8]) -> bool {
    [b"run-toolkit".as_slice(), b"smll", b"rtk"]
        .iter()
        .any(|name| {
            input
                .split(|byte| byte.is_ascii_whitespace() || b"/'\"=,:[]()".contains(byte))
                .any(|word| word.eq_ignore_ascii_case(name))
        })
}

fn toml_hook_conflict(input: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(input) else {
        return false;
    };
    let mut hooks = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            hooks = line.trim_matches(|character| matches!(character, '[' | ']' | ' ')) == "hooks";
            continue;
        }
        if hooks
            && line.split_once('=').is_some_and(|(key, value)| {
                key.trim() == "command" && predecessor_command(value.as_bytes())
            })
        {
            return true;
        }
    }
    false
}
use super::command_list::{brace_list_width, braced_name_width};
use super::{Target, Value, json};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[cfg(test)]
mod tests {
    use super::{claude_auto_read_only, codex_words_read_only, shell_join, shell_words};

    fn parsed(command: &str) -> Vec<String> {
        shell_words(command.as_bytes())
            .expect("command parses")
            .into_iter()
            .map(|word| String::from_utf8(word).unwrap())
            .collect()
    }

    #[test]
    fn double_quotes_keep_backslashes_that_do_not_escape() {
        assert_eq!(
            parsed(r#"grep "foo\|bar" src"#),
            ["grep", r"foo\|bar", "src"]
        );
        assert_eq!(parsed(r#"rg "\bfoo\b""#), ["rg", r"\bfoo\b"]);
        assert_eq!(parsed(r#"rg "a\.b""#), ["rg", r"a\.b"]);
        assert_eq!(parsed(r#"rg "\d+\s""#), ["rg", r"\d+\s"]);
    }

    #[test]
    fn double_quotes_consume_posix_escapes() {
        assert_eq!(parsed(r#"echo "a\"b""#), ["echo", r#"a"b"#]);
        assert_eq!(parsed(r#"echo "a\\b""#), ["echo", r"a\b"]);
        assert_eq!(parsed(r#"echo "a\\\|b""#), ["echo", r"a\\|b"]);
        assert_eq!(parsed(r#"echo "end\\""#), ["echo", r"end\"]);
    }

    #[test]
    fn unquoted_and_single_quoted_backslashes_are_unchanged() {
        assert_eq!(parsed(r"grep foo\|bar"), ["grep", "foo|bar"]);
        assert_eq!(parsed(r"grep 'foo\|bar'"), ["grep", r"foo\|bar"]);
    }

    #[test]
    fn rejoined_words_parse_back_to_the_same_words() {
        for command in [
            r#"grep "foo\|bar" src"#,
            r#"rg "\bfoo\b" -g "*.rs""#,
            r#"grep -E "a\.b|c\\d" ."#,
        ] {
            let words = shell_words(command.as_bytes()).unwrap();
            assert_eq!(
                shell_words(&shell_join(&words)).unwrap(),
                words,
                "{command}"
            );
        }
    }

    fn words(command: &str) -> Vec<Vec<u8>> {
        command
            .split_ascii_whitespace()
            .map(|word| word.as_bytes().to_vec())
            .collect()
    }

    #[test]
    fn codex_rejects_grouped_rg_decompression_flags() {
        for command in [
            "rg -z needle",
            "rg -iz needle sample.gz",
            "rg -nzi needle",
            "rg -az needle",
        ] {
            assert!(!codex_words_read_only(&words(command)), "{command}");
        }
    }

    #[test]
    fn codex_rejects_tree_options_that_write_files() {
        for command in ["tree -o out", "tree -ao out", "tree -oout", "tree -aR -L 2"] {
            assert!(!codex_words_read_only(&words(command)), "{command}");
        }
        assert!(codex_words_read_only(&words("tree -a -L 2 src")));
    }

    #[test]
    fn git_options_that_run_programs_are_not_read_only() {
        for option in [
            "--format=%G?",
            "--format=%h%+GS",
            "--format=%-GK",
            "'--format=%h% G?'",
            "--remerge-diff",
            "--diff-merges=remerge",
            "--diff-merges=r",
            "--diff-merges remerge",
            "--help",
        ] {
            let command = shell_words(format!("git log {option}").as_bytes()).unwrap();
            assert!(!codex_words_read_only(&command), "{option}");
        }
        for command in [
            "git log --format=%h%x09%an",
            "git log --diff-merges=first-parent -p",
            "git log --grep=100%",
        ] {
            assert!(codex_words_read_only(&words(command)), "{command}");
        }
    }

    #[test]
    fn auto_mode_refuses_diff_pagination() {
        for command in ["diff -l a b", "diff -ul a b", "diff --paginate a b"] {
            assert!(!claude_auto_read_only(command.as_bytes()), "{command}");
        }
        for command in ["diff -u a b", "diff -Llabel a b", "diff -U3 a b"] {
            assert!(claude_auto_read_only(command.as_bytes()), "{command}");
        }
    }

    #[test]
    fn codex_allows_rg_values_that_contain_z() {
        for command in [
            "rg -e z needle",
            "rg -ez needle",
            "rg -g *.zig needle",
            "rg -t zsh needle",
            "rg -n needle",
        ] {
            assert!(codex_words_read_only(&words(command)), "{command}");
        }
    }
}
