//! `--check-setup`: whether each agent that was set up still runs its hook.
//!
//! Read-only. It reads the files that setup writes and the agent settings that
//! can turn hooks off, and starts the program that the hook starts.

use std::ffi::OsStr;
use std::fs;
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::context::nonempty_env;
use super::hooks::{hook_exists, parse_with_comments, validate_hook};
use super::json::Value;
use super::opencode::{owned_executable, owned_matches};
use super::ownership::{Ownership, hook_ownership, read_ownership, recorded_path};
use super::{MAX_CONFIG_BYTES, Target, lossless, read_optional};

enum State {
    NotSetUp,
    /// The configuration file, and the program that the hook runs.
    Working(PathBuf, PathBuf),
}

pub(crate) fn check(stdout: &mut dyn Write, stderr: &mut dyn Write) -> io::Result<i32> {
    let Some(home) = nonempty_env("HOME") else {
        stderr.write_all(b"tapas agent setup: HOME is not set\n")?;
        return Ok(1);
    };
    let executable = std::env::current_exe()?;
    let label = env!("TAPAS_BUILD_LABEL");
    writeln!(stdout, "tapas {label} ({})", executable.display())?;
    let mut code = 0;
    for target in Target::ALL {
        write!(stdout, "{:<9}", target.name())?;
        match inspect(target, &home) {
            Ok(State::NotSetUp) => writeln!(stdout, "not set up")?,
            Ok(State::Working(config, program)) => {
                write!(stdout, "ok: {}", config.display())?;
                if !same_file(&program, &executable) {
                    let program = fs::canonicalize(&program).unwrap_or(program);
                    let version = version(&program);
                    write!(stdout, " (runs {version} at {})", program.display())?;
                }
                writeln!(stdout)?;
            }
            Err(problem) => {
                code = 1;
                writeln!(stdout, "problem: {problem}")?;
            }
        }
    }
    Ok(code)
}

fn inspect(target: Target, home: &Path) -> Result<State, String> {
    let name = target.name();
    let record_path = home.join(format!(".tapas/setup/{name}.owned"));
    let moved = target.home_variable().and_then(nonempty_env);
    let config_path = target.install_path(home, moved.as_deref());
    let config = read(&config_path);
    let shown = config_path.display();
    let linked = fs::symlink_metadata(&config_path).is_ok_and(|metadata| metadata.is_symlink());
    let run_setup = if linked {
        // Setup refuses to write through a link.
        format!("replace the link {shown} with a regular file and run tapas --setup {name}")
    } else {
        format!("run tapas --setup {name}")
    };
    // For the states that setup refuses to touch.
    let leftover = if target == Target::OpenCode {
        format!("{shown} if it exists")
    } else {
        format!("any Tapas hook in {shown}")
    };
    let start_over = format!(
        "delete {} and {leftover}, then {run_setup}",
        record_path.display()
    );

    let record = match read_ownership(&record_path)
        .map_err(|error| format!("cannot read {}: {error}", record_path.display()))?
    {
        Ownership::Valid(record) => record,
        Ownership::Modified => {
            return Err(format!(
                "{} was changed; {start_over}",
                record_path.display()
            ));
        }
        Ownership::Missing => {
            let found = config?.is_some_and(|input| {
                target == Target::OpenCode
                    || lossless::tapas_hook_count(&input, target).is_ok_and(|count| count > 0)
            });
            return if found {
                Err(format!(
                    "{shown} has a Tapas hook that setup did not add; delete it, then {run_setup}"
                ))
            } else {
                Ok(State::NotSetUp)
            };
        }
    };
    if let Some(recorded) = recorded_path(&record)
        && recorded != config_path
        && !same_file(&recorded, &config_path)
    {
        let advice = if !recorded.exists() {
            start_over
        } else if target == Target::OpenCode {
            // Its setup does not move the plugin.
            format!("run tapas --unsetup {name}, then {run_setup}")
        } else {
            run_setup
        };
        return Err(format!(
            "set up in {}, but the hook belongs in {shown} here; {advice}",
            recorded.display()
        ));
    }
    let changed = || format!("the Tapas hook in {shown} was changed or removed; {start_over}");
    let config = config?.ok_or_else(changed)?;

    let program = if target == Target::OpenCode {
        let path = recorded_path(&record).unwrap_or_else(|| config_path.clone());
        owned_executable(&record)
            .filter(|_| owned_matches(&record, &path, &config))
            .ok_or_else(changed)?
    } else {
        // Records of old versions are the hook entry itself.
        let entry = hook_ownership(&record, target).map_or(record, |hook| hook.entry);
        let root =
            parse_with_comments(&config).ok_or_else(|| format!("{shown} is not valid JSON"))?;
        if hook_exists(&root, target, &entry) != Ok(true) {
            return Err(changed());
        }
        if target.needs_version() && root.get(b"version").is_none() {
            return Err(format!(
                "{shown} has no \"version\": 1, so the agent does not load it; {run_setup}"
            ));
        }
        if let Some(problem) = turned_off(target, home, &config_path, &root, &entry)? {
            return Err(problem);
        }
        entry_program(&entry, target).ok_or_else(changed)?
    };
    match validate_hook(&program, target) {
        Ok(true) => Ok(State::Working(config_path, program)),
        Ok(false) => Err(format!(
            "{} does not answer as a Tapas hook; {run_setup}",
            program.display()
        )),
        Err(error) => Err(format!(
            "cannot run {}: {error}; {run_setup}",
            program.display()
        )),
    }
}

/// Why the agent skips a hook that is in its configuration.
fn turned_off(
    target: Target,
    home: &Path,
    config_path: &Path,
    config: &Value,
    entry: &Value,
) -> Result<Option<String>, String> {
    let project = std::env::current_dir().unwrap_or_default();
    // The files that can have the switch, strongest first.
    let (switch, off, files): (&[&[u8]], bool, Vec<PathBuf>) = match target {
        Target::Claude => (
            &[b"disableAllHooks"],
            true,
            vec![
                project.join(".claude/settings.local.json"),
                project.join(".claude/settings.json"),
                config_path.to_path_buf(),
            ],
        ),
        Target::Copilot => (
            &[b"disableAllHooks"],
            true,
            vec![
                config_path.to_path_buf(),
                config_path
                    .with_file_name("")
                    .with_file_name("settings.json"),
            ],
        ),
        Target::Droid => (
            &[b"hooks", b"hooksDisabled"],
            true,
            [project.join(".factory"), home.join(".factory")]
                .iter()
                .flat_map(|folder| {
                    ["settings.local.json", "hooks.json", "settings.json"]
                        .map(|name| folder.join(name))
                })
                .collect(),
        ),
        Target::Gemini => (
            &[b"hooksConfig", b"enabled"],
            false,
            // Gemini skips project settings in folders that the user does not
            // trust, so those cannot decide this.
            vec![config_path.to_path_buf()],
        ),
        Target::Codex => return codex_turned_off(config_path, config, entry),
        Target::Cursor | Target::OpenCode => return Ok(None),
    };
    let mut decided = false;
    for path in files {
        let Some(settings) = read(&path)?.as_deref().and_then(parse_with_comments) else {
            continue;
        };
        // Droid's hooks.json has at the top level what the others have in `hooks`.
        let keys = if target == Target::Droid && path.ends_with("hooks.json") {
            &switch[1..]
        } else {
            switch
        };
        let value = keys.iter().try_fold(&settings, |value, key| value.get(key));
        if let Some(Value::Bool(value)) = value
            && !decided
        {
            if *value == off {
                return Ok(Some(format!(
                    "{} in {} turns all hooks off",
                    String::from_utf8_lossy(&keys.join(&b'.')),
                    path.display()
                )));
            }
            // Either Copilot file turns the hook off by itself.
            decided = target != Target::Copilot;
        }
        if target == Target::Gemini
            && let Some(Value::Array(names)) = settings
                .get(b"hooksConfig")
                .and_then(|hooks| hooks.get(b"disabled"))
            && entry_command(entry).is_some_and(|command| names.contains(command))
        {
            return Ok(Some(format!(
                "hooksConfig.disabled in {} turns the Tapas hook off",
                path.display()
            )));
        }
    }
    Ok(None)
}

/// Codex runs a hook only after the user trusts it, and keeps that in
/// `config.toml` under the hook's file and position.
fn codex_turned_off(
    config_path: &Path,
    config: &Value,
    entry: &Value,
) -> Result<Option<String>, String> {
    let toml_path = config_path.with_file_name("config.toml");
    let toml = read(&toml_path)?.unwrap_or_default();
    let toml = String::from_utf8_lossy(&toml);
    let group = config
        .get(b"hooks")
        .and_then(|hooks| hooks.get(Target::Codex.hook_event()))
        .and_then(Value::as_array)
        .and_then(|groups| groups.iter().position(|group| group == entry))
        .unwrap_or_default();
    let real = fs::canonicalize(config_path).unwrap_or_else(|_| config_path.to_path_buf());
    let states = [config_path, &real].map(|path| {
        let path = path.display().to_string();
        let path = path.replace('\\', "\\\\").replace('"', "\\\"");
        format!("{path}:pre_tool_use:{group}:0")
    });

    let mut trusted = false;
    for (section, key, value) in toml_values(&toml) {
        let ours = states.iter().any(|state| section.contains(state.as_str()));
        let name = format!("{section}.{key}");
        let name = name.trim_start_matches('.');
        if value == "false" && ["features.hooks", "features.codex_hooks"].contains(&name) {
            return Ok(Some(format!(
                "{name} in {} turns all hooks off",
                toml_path.display()
            )));
        }
        if ours && key == "enabled" && value == "false" {
            return Ok(Some(
                "the Tapas hook is turned off in Codex; open /hooks to turn it on".to_owned(),
            ));
        }
        trusted |= ours && key == "trusted_hash";
    }
    Ok((!trusted)
        .then(|| "Codex skips the Tapas hook until you trust it; open /hooks in Codex".to_owned()))
}

/// The section, key and value of each one-line setting, also those inside a
/// one-line table. Enough for the switches above, not a TOML parser.
fn toml_values(toml: &str) -> Vec<(String, String, String)> {
    let mut values = Vec::new();
    let mut section = "";
    let mut in_text = false;
    for line in toml.lines().map(str::trim) {
        let quotes = line.matches("\"\"\"").count() + line.matches("'''").count();
        let skip = in_text || line.starts_with('#');
        in_text ^= !quotes.is_multiple_of(2) && !line.starts_with('#');
        if skip {
            continue;
        }
        if let Some(header) = line.strip_prefix('[') {
            section = header.rsplit_once(']').unwrap_or_default().0.trim();
            continue;
        }
        let Some((key, value)) = setting(line) else {
            continue;
        };
        if let Some(table) = value.strip_prefix('{') {
            let table = table.split('}').next().unwrap_or_default();
            let section = format!("{section}.{key}");
            let section = section.trim_start_matches('.');
            values.extend(
                table
                    .split(',')
                    .filter_map(setting)
                    .map(|(key, value)| (section.to_owned(), key, value)),
            );
        } else {
            values.push((section.to_owned(), key, value));
        }
    }
    values
}

fn setting(text: &str) -> Option<(String, String)> {
    let (key, value) = text.split_once('=')?;
    let key = key.trim().trim_matches(['"', '\'']).to_owned();
    // A comment can follow the value.
    let value = if value.trim_start().starts_with(['"', '\'', '{']) {
        value
    } else {
        value.split('#').next().unwrap_or_default()
    };
    Some((key, value.trim().to_owned()))
}

fn entry_command(entry: &Value) -> Option<&Value> {
    // Cursor has the command in the entry itself.
    entry
        .get(b"hooks")
        .and_then(Value::as_array)
        .map_or(Some(entry), |handlers| handlers.first())?
        .get(b"command")
}

/// The program in a command that `hook_command` made.
fn entry_program(entry: &Value, target: Target) -> Option<PathBuf> {
    let Value::String(command) = entry_command(entry)? else {
        return None;
    };
    let suffix = format!(" --hook-eval {}", target.name());
    let quoted = command.strip_suffix(suffix.as_bytes())?;
    // Undo `shell_escape`.
    let quoted = quoted.strip_prefix(b"'")?.strip_suffix(b"'")?;
    let mut program = Vec::with_capacity(quoted.len());
    let mut rest = quoted;
    while let Some(byte) = rest.first() {
        program.push(*byte);
        rest = rest.strip_prefix(b"'\\''").unwrap_or(&rest[1..]);
    }
    Some(PathBuf::from(OsStr::from_bytes(&program)))
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, String> {
    read_optional(path, MAX_CONFIG_BYTES)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))
}

fn same_file(left: &Path, right: &Path) -> bool {
    matches!((fs::canonicalize(left), fs::canonicalize(right)), (Ok(left), Ok(right)) if left == right)
}

fn version(program: &Path) -> String {
    Command::new(program)
        .arg("--version")
        .output()
        .ok()
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|output| output.trim().to_owned())
        .filter(|output| !output.is_empty())
        .unwrap_or_else(|| "another version".to_owned())
}
