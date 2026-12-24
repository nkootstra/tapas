use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use super::support::{TestHome, replace_once, tapas, tapas_with_env};

/// The line for `target`, and the exit code.
fn check(home: &TestHome, target: &str, environment: &[(&str, &Path)]) -> (String, i32) {
    let output = tapas_with_env(home, &["--check-setup"], b"", environment);
    assert!(output.stderr.is_empty(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    let line = text
        .lines()
        .find(|line| line.split(' ').next() == Some(target))
        .unwrap_or_else(|| panic!("no line for {target}: {text}"));
    let state = line[target.len()..].trim_start().to_owned();
    (state, output.status.code().unwrap())
}

fn set_up(target: &str) -> TestHome {
    let home = TestHome::new();
    let output = tapas(&home, &["--setup", target], b"");
    assert!(output.status.success(), "{output:?}");
    home
}

fn assert_problem(home: &TestHome, target: &str, expected: &str) {
    let (state, code) = check(home, target, &[]);
    assert!(
        state.starts_with("problem: ") && state.contains(expected),
        "{target}: expected {expected:?} in {state:?}"
    );
    assert_eq!(code, 1);
}

#[test]
fn reports_each_agent_and_changes_nothing() {
    let home = TestHome::new();
    let (state, code) = check(&home, "claude", &[]);
    assert_eq!((state.as_str(), code), ("not set up", 0));
    assert_eq!(fs::read_dir(&home.0).unwrap().count(), 0);

    for (target, config) in [
        ("claude", ".claude/settings.json"),
        ("copilot", ".copilot/hooks/tapas.json"),
        ("cursor", ".cursor/hooks.json"),
        ("droid", ".factory/hooks.json"),
        ("gemini", ".gemini/settings.json"),
        ("opencode", ".config/opencode/plugins/tapas.js"),
    ] {
        assert!(tapas(&home, &["--setup", target], b"").status.success());
        let (state, code) = check(&home, target, &[]);
        assert_eq!(state, format!("ok: {}", home.path(config).display()));
        assert_eq!(code, 0);
    }
}

#[test]
fn finds_a_changed_hook_and_its_advice_repairs_it() {
    for (target, config) in [
        ("claude", ".claude/settings.json"),
        ("opencode", ".config/opencode/plugins/tapas.js"),
    ] {
        let home = set_up(target);
        let config = home.path(config);
        let record = home.path(&format!(".tapas/setup/{target}.owned"));
        fs::write(&config, "{}").unwrap();
        assert_problem(&home, target, "was changed or removed");
        assert_problem(&home, target, &format!("delete {} and", record.display()));

        fs::remove_file(&record).unwrap();
        fs::remove_file(&config).unwrap();
        assert!(tapas(&home, &["--setup", target], b"").status.success());
        assert_eq!(check(&home, target, &[]).1, 0);
    }

    let home = set_up("claude");
    fs::remove_file(home.path(".tapas/setup/claude.owned")).unwrap();
    assert_problem(&home, "claude", "that setup did not add");
}

#[test]
fn finds_a_program_that_is_gone() {
    // The read-only launcher is a link, which an update can leave behind.
    let home = set_up("gemini");
    fs::remove_file(home.path(".tapas/bin/tapas-read")).unwrap();
    assert_problem(&home, "gemini", "cannot run");
    assert!(tapas(&home, &["--setup", "gemini"], b"").status.success());
    assert_eq!(check(&home, "gemini", &[]).1, 0);
}

#[test]
fn names_the_version_that_a_hook_of_another_build_runs() {
    let home = set_up("gemini");
    let link = home.path(".tapas/bin/tapas-read");
    let other = home.path("other");
    fs::write(
        &other,
        "#!/bin/sh\n[ \"$1\" = --version ] && echo tapas 0.1.0\nexit 0\n",
    )
    .unwrap();
    fs::set_permissions(&other, fs::Permissions::from_mode(0o755)).unwrap();
    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&other, &link).unwrap();

    let (state, code) = check(&home, "gemini", &[]);
    assert!(state.contains("(runs tapas 0.1.0 at "), "{state}");
    assert_eq!(code, 0);
}

#[test]
fn finds_an_agent_folder_that_moved_and_its_advice_repairs_it() {
    for (target, variable, steps) in [
        ("claude", "CLAUDE_CONFIG_DIR", &["--setup"][..]),
        ("opencode", "XDG_CONFIG_HOME", &["--unsetup", "--setup"]),
    ] {
        let home = set_up(target);
        let moved = home.path("moved");
        let environment = [(variable, moved.as_path())];
        let (state, code) = check(&home, target, &environment);
        assert_eq!(code, 1);
        for step in steps {
            assert!(
                state.contains(&format!("run tapas {step} {target}")),
                "{state}"
            );
            let output = tapas_with_env(&home, &[step, target], b"", &environment);
            assert!(output.status.success(), "{output:?}");
        }
        assert_eq!(check(&home, target, &environment).1, 0);
    }

    // Setup cannot move a hook whose old file is gone.
    let home = set_up("claude");
    let moved = home.path("moved");
    fs::rename(home.path(".claude"), &moved).unwrap();
    let (state, _) = check(&home, "claude", &[("CLAUDE_CONFIG_DIR", &moved)]);
    assert!(
        state.contains("claude.owned and any Tapas hook in"),
        "{state}"
    );
}

#[test]
fn finds_settings_that_turn_hooks_off() {
    for (target, path, settings) in [
        (
            "copilot",
            ".copilot/settings.json",
            r#"{"disableAllHooks":true}"#,
        ),
        (
            "droid",
            ".factory/settings.json",
            "{// comment\n\"hooks\":{\"hooksDisabled\":true}}",
        ),
    ] {
        let home = set_up(target);
        fs::write(home.path(path), settings).unwrap();
        assert_problem(&home, target, "turns all hooks off");
    }
    for (target, path, setting) in [
        (
            "claude",
            ".claude/settings.json",
            r#"{"disableAllHooks":true,"#,
        ),
        (
            "gemini",
            ".gemini/settings.json",
            r#"{"hooksConfig":{"enabled":false},"#,
        ),
        ("droid", ".factory/hooks.json", r#"{"hooksDisabled":true,"#),
    ] {
        let home = set_up(target);
        let path = home.path(path);
        let edited = replace_once(&fs::read(&path).unwrap(), b"{", setting.as_bytes());
        fs::write(&path, edited).unwrap();
        assert_problem(&home, target, "turns all hooks off");
    }

    // Without a version the agent rejects the file.
    let home = set_up("cursor");
    let path = home.path(".cursor/hooks.json");
    let edited = replace_once(&fs::read(&path).unwrap(), br#""version":1"#, br#""note":1"#);
    fs::write(&path, edited).unwrap();
    assert_problem(&home, "cursor", "no \"version\": 1");
}

#[test]
fn codex_needs_the_hook_to_be_trusted_and_on() {
    let home = set_up("codex");
    assert_problem(&home, "codex", "open /hooks");

    let hooks = home.path(".codex/hooks.json");
    let config = home.path(".codex/config.toml");
    let trust = |group: u8, extra: &str| {
        format!(
            "[hooks.state.\"{}:pre_tool_use:{group}:0\"]\n{extra}trusted_hash = \"sha256:0\"\n",
            hooks.display()
        )
    };
    fs::write(&config, trust(0, "")).unwrap();
    let (state, code) = check(&home, "codex", &[]);
    assert_eq!(state, format!("ok: {}", hooks.display()));
    assert_eq!(code, 0);

    // The trust of another hook in the same file does not count.
    fs::write(&config, trust(1, "")).unwrap();
    assert_problem(&home, "codex", "until you trust it");
    fs::write(&config, trust(0, "enabled = false\n")).unwrap();
    assert_problem(&home, "codex", "turned off in Codex");
    fs::write(
        &config,
        format!("[features]\nhooks = false # no\n{}", trust(0, "")),
    )
    .unwrap();
    assert_problem(&home, "codex", "features.hooks");
    fs::write(
        &config,
        format!("features = {{ hooks = false }}\n{}", trust(0, "")),
    )
    .unwrap();
    assert_problem(&home, "codex", "features.hooks");
    // Text that only looks like a setting.
    let text = "developer_instructions = \"\"\"\n[features]\nhooks = false\n\"\"\"\n";
    fs::write(&config, format!("{text}{}", trust(0, ""))).unwrap();
    assert_eq!(check(&home, "codex", &[]).1, 0);
}
