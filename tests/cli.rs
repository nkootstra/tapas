use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Output, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

fn tapas(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tapas"))
        .args(args)
        // A setup that should be refused must not reach the real profile.
        .env("HOME", env!("CARGO_TARGET_TMPDIR"))
        .output()
        .expect("run tapas")
}

fn tapas_with_stdin(args: &[&str], stdin: &[u8], env: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tapas"));
    command
        .args(args)
        .env_clear()
        .envs(env.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().expect("spawn tapas");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(stdin)
        .expect("write tapas stdin");
    child.wait_with_output().expect("wait for tapas")
}

#[test]
fn version_identifies_the_new_tapas_lineage() {
    let output = tapas(&["--version"]);

    assert!(output.status.success());
    assert_eq!(
        output.stdout,
        format!("tapas {}\n", env!("TAPAS_BUILD_LABEL")).into_bytes()
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn help_exposes_only_the_milestone_cli_surface() {
    let output = tapas(&["--help"]);

    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).expect("UTF-8 help");
    for option in [
        "--filters",
        "--completions bash",
        "--discover [--since YYYY-MM-DD] [--json]",
        "--check-setup",
        "--raw",
        "--explain",
        "--rewrite",
        "--hook-eval claude",
        "--hook-eval codex",
        "--hook-eval copilot",
        "--hook-eval cursor",
        "--hook-eval droid",
        "--hook-eval gemini",
        "--hook-eval opencode",
        "--setup claude",
        "--setup codex",
        "--setup copilot",
        "--setup cursor",
        "--setup droid",
        "--setup gemini",
        "--setup opencode",
        "--unsetup claude",
        "--unsetup codex",
        "--unsetup copilot",
        "--unsetup cursor",
        "--unsetup droid",
        "--unsetup gemini",
        "--unsetup opencode",
    ] {
        assert!(help.contains(option), "missing {option:?} in {help:?}");
    }
    for deferred in ["smll", "--err", "--test"] {
        assert!(
            !help.contains(deferred),
            "unexpected {deferred:?} in {help:?}"
        );
    }
    assert!(output.stderr.is_empty());
}

#[test]
fn invalid_tapas_parameters_explain_the_error_and_show_full_help() {
    for (args, explanation) in [
        (&["--v"][..], "unknown option \"--v\""),
        (&["--help", "extra"][..], "--help does not accept arguments"),
        (
            &["--version", "extra"][..],
            "--version does not accept arguments",
        ),
        (
            &["--filters", "extra"][..],
            "--filters does not accept arguments",
        ),
        (&["--raw", "--"][..], "--raw requires a command after --"),
        (&["--explain"][..], "--explain requires a command"),
        (&["--rewrite"][..], "--rewrite requires a command"),
        (
            &["--hook-eval", "windsurf"][..],
            "--hook-eval requires claude, codex, copilot, cursor, droid, gemini, or opencode",
        ),
        (
            &["--setup", "windsurf"][..],
            "invalid --setup or --unsetup arguments",
        ),
        (
            &["--setup", "claude", "--force"][..],
            "invalid --setup or --unsetup arguments",
        ),
        (
            &["--completions"][..],
            "--completions requires bash, zsh, or fish",
        ),
        (
            &["--completions", "powershell"][..],
            "--completions requires bash, zsh, or fish",
        ),
    ] {
        let output = tapas(args);

        assert_eq!(output.status.code(), Some(2), "args: {args:?}");
        assert!(output.stdout.is_empty(), "args: {args:?}");
        let error = String::from_utf8(output.stderr).expect("UTF-8 usage error");
        assert!(
            error.starts_with(&format!("tapas: {explanation}\n\nUsage:\n")),
            "args: {args:?}: {error:?}"
        );
        assert!(error.contains("  tapas <cmd...>\n"), "args: {args:?}");
        assert!(error.contains("  --completions"), "args: {args:?}");
        assert!(error.contains("  -h, --help"), "args: {args:?}");
    }
}

#[test]
fn invalid_non_utf8_options_remain_actionable() {
    let output = Command::new(env!("CARGO_BIN_EXE_tapas"))
        .arg(OsString::from_vec(vec![b'-', b'-', 0xff]))
        .output()
        .expect("run tapas");

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(output.stderr.starts_with(b"tapas: unknown option "));
    assert!(
        output
            .stderr
            .windows(b"\n\nUsage:\n".len())
            .any(|window| window == b"\n\nUsage:\n")
    );
    assert!(!output.stderr.contains(&0xff));
}

#[test]
fn completions_cover_the_tapas_surface_for_supported_shells() {
    for (shell, marker) in [
        ("bash", "complete -F _tapas tapas"),
        ("zsh", "#compdef tapas"),
        ("fish", "complete -c tapas"),
    ] {
        let output = tapas(&["--completions", shell]);

        assert!(output.status.success(), "shell: {shell:?}");
        assert!(output.stderr.is_empty(), "shell: {shell:?}");
        let completion = String::from_utf8(output.stdout).expect("UTF-8 completion");
        assert!(completion.contains(marker), "shell: {shell:?}");
        for candidate in [
            "--help",
            "--version",
            "--filters",
            "--discover",
            "--raw",
            "--explain",
            "--rewrite",
            "--hook-eval",
            "--setup",
            "--unsetup",
            "--check-setup",
            "--completions",
            "claude",
            "codex",
            "copilot",
            "cursor",
            "droid",
            "gemini",
            "opencode",
            "bash",
            "zsh",
            "fish",
        ] {
            let candidate = if shell == "fish" {
                candidate.trim_start_matches('-')
            } else {
                candidate
            };
            assert!(
                completion.contains(candidate),
                "missing {candidate:?} in {shell:?} completion"
            );
        }
        for unsupported in ["smll", "rtk", "powershell"] {
            assert!(
                !completion.contains(unsupported),
                "unexpected {unsupported:?} in {shell:?} completion"
            );
        }
    }
}

#[test]
fn help_and_completions_expose_plugin_management_without_changing_filters() {
    let help = tapas(&["--help"]);
    let help = String::from_utf8(help.stdout).unwrap();
    assert!(help.contains("tapas --plugin resolve [--json] -- <cmd...>"));
    assert!(help.contains("tapas --plugin check -- <absolute-path>"));
    assert!(help.contains("tapas --plugin test <id>"));
    assert!(help.contains("tapas --plugin pin <id> [--sha256 <hex>]"));
    assert!(help.contains("tapas --plugin <unpin|untrust|test> <id>"));
    assert!(help.contains("tapas --plugin list [--json]"));
    assert!(help.contains("--plugin"));
    for shell in ["bash", "zsh", "fish"] {
        let output = tapas(&["--completions", shell]);
        let completion = String::from_utf8(output.stdout).unwrap();
        for value in [
            "--plugin",
            "check",
            "test",
            "trust",
            "bind",
            "resolve",
            "approve-project",
            "list",
        ] {
            assert!(completion.contains(value), "missing {value:?} for {shell}");
        }
    }
}

#[test]
fn filters_report_the_canonical_commands_and_runners() {
    let output = tapas(&["--filters"]);

    assert!(output.status.success());
    let filters = String::from_utf8(output.stdout).expect("UTF-8 filters");
    assert!(filters.starts_with("tapas filters\n"));
    for command in [
        "acli",
        "cargo",
        "docker-compose",
        "git",
        "pre-commit",
        "prek",
        "zig",
    ] {
        assert!(
            filters.contains(command),
            "missing {command:?} in {filters:?}"
        );
    }
    for runner in [
        "bundle exec",
        "bunx",
        "npx",
        "pnpm exec",
        "poetry run",
        "python -m",
        "timeout",
        "uv run",
        "uvx",
    ] {
        assert!(
            filters.contains(runner),
            "missing {runner:?} in {filters:?}"
        );
    }
    for (heading, entries) in [
        (
            "Compact routes:",
            &[
                "pip_install",
                "git_status",
                "cargo_nextest",
                "playwright_test",
                "prisma_migrate",
                "golangci_lint",
                "docker_compose_up",
            ][..],
        ),
        (
            "Exact-output policies:",
            &[
                "machine_output",
                "pip_query_or_machine_exact",
                "grep_output_shaping_exact",
                "docker_machine_exact",
            ][..],
        ),
        (
            "Inherited/stream policies:",
            &[
                "vite_lifecycle_inherit",
                "playwright_interactive_inherit",
                "docker_stats_stream_inherit",
            ][..],
        ),
    ] {
        assert!(
            filters.contains(heading),
            "missing {heading:?} in {filters:?}"
        );
        for entry in entries {
            assert!(filters.contains(entry), "missing {entry:?} in {filters:?}");
        }
    }
    assert!(!filters.contains("smll"));
    assert!(output.stderr.is_empty());
}

#[test]
fn expanded_catalog_reports_and_rewrites_the_supported_commands() {
    assert_eq!(tapas::catalog::AUTO_WRAP_COMMANDS.len(), 113);
    assert_eq!(tapas::catalog::WRAPPER_COMMANDS.len(), 123);
    let filters = tapas(&["--filters"]);
    let filters = String::from_utf8(filters.stdout).expect("UTF-8 filters");
    for command in [
        "pip",
        "pip3",
        "uv",
        "uvx",
        "vite",
        "esbuild",
        "cmake",
        "ctest",
        "playwright",
        "helm",
        "grep",
        "bat",
        "batcat",
    ] {
        assert!(
            filters.contains(command),
            "missing {command:?} in {filters:?}"
        );
        let (arguments, expected) = if command == "uvx" {
            (
                vec!["--rewrite", command, "vite", "--version"],
                "tapas uvx vite --version\n".to_owned(),
            )
        } else {
            (
                vec!["--rewrite", command, "--version"],
                format!("tapas {command} --version\n"),
            )
        };
        let rewritten = tapas(&arguments);
        assert_eq!(
            rewritten.stdout,
            expected.as_bytes(),
            "command: {command:?}"
        );
    }
}

#[test]
fn expanded_catalog_commands_rewrite_directly_and_through_transparent_runners() {
    let promoted = [
        "diff",
        "dotnet",
        "golangci-lint",
        "gt",
        "mypy",
        "pest",
        "phpstan",
        "phpunit",
        "prisma",
        "rails",
        "rake",
        "rspec",
        "rubocop",
        "ruff",
    ];
    let executable = env!("CARGO_BIN_EXE_tapas");

    for target in ["claude", "opencode"] {
        for command in promoted {
            let direct = format!(r#"{{"tool_input":{{"command":"{command} --version"}}}}"#);
            let output = tapas_with_stdin(&["--hook-eval", target], direct.as_bytes(), &[]);
            assert!(
                output.status.success(),
                "target: {target}, command: {command}"
            );
            let stdout = String::from_utf8(output.stdout).expect("UTF-8 hook output");
            assert!(
                stdout.contains(&format!("'{executable}' {command} --version")),
                "target: {target}, command: {command}, output: {stdout:?}",
            );
            assert_eq!(stdout.matches(executable).count(), 1);
        }

        for command in [
            "npx gt status",
            "uv run rubocop",
            "pnpm exec prisma migrate status",
        ] {
            let input = format!(r#"{{"tool_input":{{"command":{command:?}}}}}"#);
            let output = tapas_with_stdin(&["--hook-eval", target], input.as_bytes(), &[]);
            assert!(
                output.status.success(),
                "target: {target}, command: {command}"
            );
            let stdout = String::from_utf8(output.stdout).expect("UTF-8 hook output");
            assert!(
                stdout.contains(&format!("'{executable}' {command}")),
                "target: {target}, command: {command}, output: {stdout:?}",
            );
            assert_eq!(stdout.matches(executable).count(), 1);
        }
    }
}

#[test]
fn all_auto_wrap_commands_rewrite_directly() {
    for command in tapas::catalog::AUTO_WRAP_COMMANDS {
        let arguments = if matches!(*command, "bunx" | "uvx") {
            vec!["--rewrite", command, "vite", "--version"]
        } else if *command == "pnpm" {
            vec!["--rewrite", command, "install"]
        } else {
            vec!["--rewrite", command, "--version"]
        };
        let output = tapas(&arguments);
        assert!(output.status.success(), "command: {command:?}");
        assert!(
            output
                .stdout
                .starts_with(format!("tapas {command} ").as_bytes()),
            "command: {command:?}, output: {:?}",
            String::from_utf8_lossy(&output.stdout)
        );
    }
}

#[test]
fn cargo_check_and_clippy_routes_compact_recognized_build_output() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("time after epoch")
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "tapas-cli-cargo-routes-{}-{unique}",
        std::process::id()
    ));
    fs::create_dir_all(&directory).expect("create fake cargo directory");
    let cargo = directory.join("cargo");
    fs::write(
        &cargo,
        b"#!/bin/sh\nprintf '   Compiling demo v0.1.0\\n    Finished dev [unoptimized] target(s) in 0.1s\\n'\n",
    )
    .expect("write fake cargo");
    fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).expect("make cargo executable");

    for subcommand in ["check", "clippy"] {
        let output = Command::new(env!("CARGO_BIN_EXE_tapas"))
            .arg(&cargo)
            .arg(subcommand)
            .env_remove("TAPAS_LOSSLESS")
            .env_remove("TAPAS_STREAM")
            .env_remove("TAPAS_RAW")
            .output()
            .expect("run fake cargo through tapas");
        assert!(output.status.success(), "subcommand: {subcommand}");
        assert_eq!(
            output.stdout, b"cargo: Finished dev; 1 crates\n",
            "subcommand: {subcommand}",
        );
        assert!(output.stderr.is_empty(), "subcommand: {subcommand}");
    }

    fs::remove_dir_all(directory).expect("remove fake cargo directory");
}

#[test]
fn rewrite_wraps_path_qualified_commands_and_shell_escapes_arguments() {
    let output = tapas(&[
        "--rewrite",
        "/usr/local/bin/git",
        "commit",
        "-m",
        "don't expand $HOME",
    ]);

    assert!(output.status.success());
    assert_eq!(
        output.stdout,
        b"tapas /usr/local/bin/git commit -m 'don'\\''t expand $HOME'\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn rewrite_leaves_unsupported_and_already_wrapped_commands_unwrapped() {
    let unsupported = tapas(&["--rewrite", "python", "script.py"]);
    let wrapped = tapas(&["--rewrite", "/opt/tapas", "git", "status"]);

    assert!(unsupported.status.success());
    assert_eq!(unsupported.stdout, b"python script.py\n");
    assert!(unsupported.stderr.is_empty());
    assert!(wrapped.status.success());
    assert_eq!(wrapped.stdout, b"/opt/tapas git status\n");
    assert!(wrapped.stderr.is_empty());
}

#[test]
fn python_dash_m_is_a_transparent_runner_only_for_supported_tools() {
    for command in [
        "python -m pytest -x",
        "python3 -m pytest",
        "python3.12 -m ruff check .",
        "python -m mypy src",
        "python -m pip install requests",
        "python -u -W error -m pytest",
    ] {
        let words = command.split(' ').collect::<Vec<_>>();
        let mut args = vec!["--rewrite"];
        args.extend(&words);
        let output = tapas(&args);
        assert_eq!(output.stdout, format!("tapas {command}\n").as_bytes());

        for target in ["claude", "opencode"] {
            let input = format!(r#"{{"tool_input":{{"command":{command:?}}}}}"#);
            let hook = tapas_with_stdin(&["--hook-eval", target], input.as_bytes(), &[]);
            let stdout = String::from_utf8(hook.stdout).expect("UTF-8 hook output");
            assert!(stdout.contains(command), "{target}: {command}");
            assert_eq!(stdout.matches(env!("CARGO_BIN_EXE_tapas")).count(), 1);
        }
    }

    // Unsupported modules, unknown Python options, a missing or option-like
    // module, and look-alike interpreter names are never wrapped.
    for command in [
        "python -m http.server",
        "python -m venv .venv",
        "python --unknown -m pytest",
        "python script.py",
        "python -u script.py -m pytest",
        "python -m",
        "python -m -x pytest",
        "python3.x -m pytest",
        "python3.12.1 -m pytest",
        "pythonw -m pytest",
    ] {
        let words = command.split(' ').collect::<Vec<_>>();
        let mut args = vec!["--rewrite"];
        args.extend(&words);
        assert!(!tapas(&args).stdout.starts_with(b"tapas "), "{command}");
    }

    let codex = tapas_with_stdin(
        &["--hook-eval", "codex"],
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"python -m pytest"}}"#,
        &[],
    );
    assert!(codex.status.success());
    assert!(codex.stdout.is_empty());
}

#[test]
fn rewrite_and_non_codex_hooks_follow_unambiguous_runner_chains() {
    let rewritten = tapas(&[
        "--rewrite",
        "npx",
        "uvx",
        "bunx",
        "uv",
        "run",
        "vite",
        "dev",
    ]);
    assert_eq!(rewritten.stdout, b"tapas npx uvx bunx uv run vite dev\n");

    for direct in [
        &["--rewrite", "pnpm", "--version"][..],
        &["--rewrite", "pnpm", "--filter", "app", "test"][..],
    ] {
        let output = tapas(direct);
        assert!(
            output.stdout.starts_with(b"tapas pnpm "),
            "args: {direct:?}"
        );
    }

    let pnpm_exec = tapas(&[
        "--rewrite",
        "pnpm",
        "--filter",
        "app",
        "exec",
        "vite",
        "dev",
    ]);
    assert_eq!(pnpm_exec.stdout, b"tapas pnpm --filter app exec vite dev\n");

    for args in [
        &["--rewrite", "npx", "unknown-tool"][..],
        &["--rewrite", "npx", "--future", "vite", "dev"][..],
        &["--rewrite", "pnpm", "exec", "--future", "vite"][..],
        &["--rewrite", "pnpm", "--future", "exec", "vite"][..],
        &[
            "--rewrite",
            "npx",
            "uvx",
            "bunx",
            "uv",
            "run",
            "npx",
            "vite",
        ][..],
    ] {
        let output = tapas(args);
        assert!(!output.stdout.starts_with(b"tapas "), "args: {args:?}");
    }

    for target in ["claude", "opencode"] {
        let output = tapas_with_stdin(
            &["--hook-eval", target],
            br#"{"tool_input":{"command":"npx vite dev"}}"#,
            &[],
        );
        assert!(output.status.success());
        assert!(
            output
                .stdout
                .windows(b"npx vite dev".len())
                .any(|part| part == b"npx vite dev")
        );
    }

    for command in ["npx git status", "npx vite dev", "grep needle file"] {
        let input = format!(
            "{{\"hook_event_name\":\"PreToolUse\",\"tool_name\":\"Bash\",\"cwd\":\"/tmp\",\"tool_input\":{{\"command\":{command:?}}}}}"
        );
        let output = tapas_with_stdin(
            &["--hook-eval", "codex"],
            input.as_bytes(),
            &[("PATH", "/usr/bin:/bin")],
        );
        assert!(output.status.success());
        assert!(output.stdout.is_empty(), "command: {command:?}");
    }
}

#[test]
fn deferred_state_modes_are_actionable_usage_errors() {
    for args in [
        &["--err", "git", "status"][..],
        &["--test", "git", "status"][..],
    ] {
        let output = tapas(args);

        assert_eq!(output.status.code(), Some(2), "args: {args:?}");
        assert!(output.stdout.is_empty(), "args: {args:?}");
        let error = String::from_utf8(output.stderr).expect("UTF-8 usage error");
        assert!(error.starts_with("tapas: "), "args: {args:?}: {error:?}");
        assert!(error.contains("\n\nUsage:\n"), "args: {args:?}: {error:?}");
        assert!(!error.contains("placeholder"), "args: {args:?}: {error:?}");
    }
}

#[test]
fn unsupported_setup_targets_are_usage_errors() {
    for args in [&["--setup=windsurf"][..], &["--unsetup", "windsurf"][..]] {
        let output = tapas(args);

        assert_eq!(output.status.code(), Some(2), "args: {args:?}");
        assert!(output.stdout.is_empty(), "args: {args:?}");
        let error = String::from_utf8(output.stderr).expect("UTF-8 usage error");
        assert!(error.starts_with("tapas: invalid --setup or --unsetup arguments\n\n"));
        assert!(error.contains("Usage:\n"));
    }
}

#[test]
fn force_is_valid_only_for_opencode_setup() {
    for args in [
        &["--setup", "claude", "--force"][..],
        &["--setup", "codex", "--force"][..],
        &["--unsetup", "opencode", "--force"][..],
    ] {
        let output = tapas(args);
        assert_eq!(output.status.code(), Some(2), "args: {args:?}");
    }
}

#[test]
fn raw_stdin_mode_preserves_arbitrary_bytes() {
    let input = b"plain\0binary\xffand\ntext";
    let output = tapas_with_stdin(&["--raw"], input, &[]);

    assert!(output.status.success());
    assert_eq!(output.stdout, input);
    assert!(output.stderr.is_empty());
}

#[test]
fn only_the_tapas_lossless_environment_contract_activates_raw_pipe_mode() {
    let input = "build    complete\n".repeat(300).into_bytes();
    let tapas_env = tapas_with_stdin(&[], &input, &[("TAPAS_LOSSLESS", "1")]);
    let smll_env = tapas_with_stdin(&[], &input, &[("SMLL_LOSSLESS", "1")]);

    assert!(tapas_env.status.success());
    assert_eq!(tapas_env.stdout, input);
    assert!(tapas_env.stderr.is_empty());

    assert!(smll_env.status.success());
    assert_ne!(smll_env.stdout, input);
    assert_eq!(smll_env.stdout, b"build complete \xc3\x97300\n");
    assert!(smll_env.stderr.is_empty());
}

#[test]
fn process_modes_execute_the_requested_child() {
    let normal = tapas(&["/usr/bin/printf", "normal\\n"]);
    let raw = tapas(&["--raw", "--", "/usr/bin/printf", "raw\\n"]);
    let explained = tapas(&["--explain", "/usr/bin/printf", "explained\\n"]);

    assert!(normal.status.success());
    assert_eq!(normal.stdout, b"normal\n");
    assert!(normal.stderr.is_empty());
    assert!(raw.status.success());
    assert_eq!(raw.stdout, b"raw\n");
    assert!(raw.stderr.is_empty());
    assert!(explained.status.success());
    assert_eq!(explained.stdout, b"explained\n");
    assert!(explained.stderr.starts_with(b"\n(tapas explain:"));
}

#[test]
fn child_options_are_never_reinterpreted_as_tapas_options() {
    let normal = tapas(&["/usr/bin/printf", "%s\\n", "--help"]);
    let raw = tapas(&["--raw", "--", "/usr/bin/printf", "%s\\n", "--version"]);
    let explained = tapas(&["--explain", "/usr/bin/printf", "%s\\n", "--completions"]);

    assert!(normal.status.success());
    assert_eq!(normal.stdout, b"--help\n");
    assert!(normal.stderr.is_empty());
    assert!(raw.status.success());
    assert_eq!(raw.stdout, b"--version\n");
    assert!(raw.stderr.is_empty());
    assert!(explained.status.success());
    assert_eq!(explained.stdout, b"--completions\n");
    assert!(explained.stderr.starts_with(b"\n(tapas explain:"));
}

#[test]
fn claude_hook_updates_only_simple_supported_commands_without_granting_authority() {
    let eligible = tapas_with_stdin(
        &["--hook-eval", "claude"],
        br#"{"hook_event_name":"PreToolUse","permission_mode":"bypassPermissions","tool_input":{"command":"git status --token=s3cr3t\t--short","description":"secret\nline\u0000","flag":true,"ratio":0.5,"nested":{"items":[1e6,null]}}}"#,
        &[],
    );
    assert!(eligible.status.success());
    let executable = env!("CARGO_BIN_EXE_tapas");
    assert!(std::path::Path::new(executable).is_absolute());
    let expected = format!(
        "{{\"hookSpecificOutput\":{{\"hookEventName\":\"PreToolUse\",\"updatedInput\":{{\"command\":\"'{executable}' git status --token=s3cr3t\\t--short\",\"description\":\"secret\\nline\\u0000\",\"flag\":true,\"ratio\":0.5,\"nested\":{{\"items\":[1e6,null]}}}}}}}}\n"
    );
    assert_eq!(eligible.stdout, expected.as_bytes());
    assert!(eligible.stderr.is_empty());
    let prefix = format!("'{executable}'");
    assert_eq!(
        eligible
            .stdout
            .windows(prefix.len())
            .filter(|part| *part == prefix.as_bytes())
            .count(),
        1
    );
    assert!(
        !eligible
            .stdout
            .windows(b"permission".len())
            .any(|part| part == b"permission")
    );

    let already_wrapped =
        format!("{{\"tool_input\":{{\"command\":\"'{executable}' git status\"}}}}");
    for input in [
        br#"{"tool_input":{"command":"git status | cat"}}"#.as_slice(),
        br#"{"tool_input":{"command":"unknown command"}}"#,
        b"invalid JSON",
        already_wrapped.as_bytes(),
    ] {
        let ignored = tapas_with_stdin(&["--hook-eval", "claude"], input, &[]);
        assert!(ignored.status.success());
        assert!(ignored.stdout.is_empty());
        assert!(ignored.stderr.is_empty());
    }

    let self_check = tapas(&["--hook-eval", "claude", "--self-check"]);
    assert!(self_check.status.success());
    assert!(self_check.stdout.is_empty());
    assert!(self_check.stderr.is_empty());
}

/// Tapas under the name that only runs commands that read local files.
struct ReadLauncher(std::path::PathBuf);

impl ReadLauncher {
    fn new(name: &str) -> Self {
        let directory = std::env::temp_dir().join(format!("tapas-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_tapas"), directory.join("tapas-read"))
            .unwrap();
        Self(directory)
    }

    fn path(&self) -> std::path::PathBuf {
        self.0.join("tapas-read")
    }

    fn run(&self, args: &[&str], stdin: &[u8]) -> Output {
        let mut child = Command::new(self.path())
            .args(args)
            .current_dir(&self.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn tapas-read");
        // A refused command exits without reading its input.
        let _ = child.stdin.take().unwrap().write_all(stdin);
        child.wait_with_output().expect("wait for tapas-read")
    }

    fn gemini_hook(&self, command: &str) -> Output {
        let input = format!(r#"{{"cwd":"/tmp","tool_input":{{"command":"{command}"}}}}"#);
        self.run(&["--hook-eval", "gemini"], input.as_bytes())
    }
}

impl Drop for ReadLauncher {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn gemini_hook_replaces_the_tool_input_without_deciding_on_permission() {
    let launcher = ReadLauncher::new("gemini-hook");
    let output = launcher.run(
        &["--hook-eval", "gemini"],
        br#"{"hook_event_name":"BeforeTool","tool_name":"run_shell_command","cwd":"/tmp","tool_input":{"command":"cd web && git status","description":"status","dir_path":"web"}}"#,
    );

    assert!(output.status.success());
    // Unquoted, so an approval saved for this name matches the next command.
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!(
            "{{\"hookSpecificOutput\":{{\"hookEventName\":\"BeforeTool\",\"tool_input\":{{\"command\":\"cd web && {} git status\",\"description\":\"status\",\"dir_path\":\"web\"}}}}}}\n",
            launcher.path().display()
        )
    );
}

#[test]
fn droid_hook_rewrites_only_local_reads_and_leaves_approval_to_droid() {
    let launcher = ReadLauncher::new("droid-hook");
    let event = |command: &str| {
        format!(
            r#"{{"hook_event_name":"PreToolUse","tool_name":"Execute","cwd":"/tmp","tool_input":{{"command":"{command}","riskLevel":"low"}}}}"#
        )
    };

    let read = launcher.run(&["--hook-eval", "droid"], event("git status").as_bytes());
    assert_eq!(
        String::from_utf8(read.stdout).unwrap(),
        format!(
            "{{\"hookSpecificOutput\":{{\"hookEventName\":\"PreToolUse\",\"updatedInput\":{{\"command\":\"{} git status\",\"riskLevel\":\"low\"}}}}}}\n",
            launcher.path().display()
        )
    );

    let push = launcher.run(&["--hook-eval", "droid"], event("git push").as_bytes());
    assert!(push.status.success());
    assert!(push.stdout.is_empty());
}

// Cursor may block a command when the hook's answer is not a JSON object.
#[test]
fn cursor_hook_always_answers_with_an_object() {
    let launcher = ReadLauncher::new("cursor-hook");
    let event = |command: &str| {
        format!(
            r#"{{"hook_event_name":"preToolUse","tool_name":"Shell","cwd":"","tool_input":{{"command":"{command}","working_directory":"/tmp"}}}}"#
        )
    };
    let rewritten = format!(
        "{{\"updated_input\":{{\"command\":\"{} git status\",\"working_directory\":\"/tmp\"}}}}\n",
        launcher.path().display()
    );
    for (input, expected) in [
        (event("git status"), rewritten.as_str()),
        (event("git push"), "{}\n"),
        ("not json".to_owned(), "{}\n"),
        (event(&"x".repeat(70_000)), "{}\n"),
    ] {
        let output = launcher.run(&["--hook-eval", "cursor"], input.as_bytes());
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
    }
}

// Gemini matches its allow and deny rules against the rewritten command, so a
// command the user may have denied has to arrive as written.
#[test]
fn gemini_hook_leaves_commands_a_permission_rule_may_deny() {
    let launcher = ReadLauncher::new("gemini-denied");
    for command in [
        "git push",
        "git commit -m x",
        "git diff --output=changes.patch",
        "curl https://example.com",
        "gh pr list",
        "docker ps",
        "npm test",
        "find . -delete",
        "rg --pre ./run needle",
        "./git status",
        "GIT_EXTERNAL_DIFF=./run git diff",
    ] {
        let output = launcher.gemini_hook(command);
        assert!(output.status.success());
        assert!(output.stdout.is_empty(), "{command} was rewritten");
    }
    let background = launcher.run(
        &["--hook-eval", "gemini"],
        br#"{"cwd":"/tmp","tool_input":{"command":"git status","is_background":true}}"#,
    );
    assert!(background.stdout.is_empty());
}

// An agent's user can approve `tapas-read` once, so it must refuse everything
// that does more than read local files.
#[test]
fn tapas_read_runs_only_commands_that_read_local_files() {
    let launcher = ReadLauncher::new("read-only");
    fs::write(launcher.0.join("notes.txt"), "needle\n").unwrap();

    let read = launcher.run(&["grep", "needle", "notes.txt"], b"");
    assert_eq!(read.status.code(), Some(0));
    assert_eq!(read.stdout, b"needle\n");

    for refused in [
        &["touch", "made"][..],
        &["sh", "-c", "touch made"],
        &["find", ".", "-exec", "touch", "made", ";"],
        &["git", "diff", "--output=made"],
        &["git", "-c", "core.pager=touch made", "status"],
        &["./grep", "needle", "notes.txt"],
        &["curl", "https://example.com"],
        &["--", "touch", "made"],
        &["--raw", "touch", "made"],
        &["--setup", "claude"],
        &["--plugin", "list"],
        &[],
    ] {
        let output = launcher.run(refused, b"");
        assert_eq!(output.status.code(), Some(126), "{refused:?}");
        assert!(output.stdout.is_empty(), "{refused:?}");
    }
    assert!(!launcher.0.join("made").exists());
}

#[test]
fn claude_and_opencode_hooks_wrap_each_supported_command_in_a_list() {
    let executable = env!("CARGO_BIN_EXE_tapas");
    for target in ["claude", "opencode"] {
        let hook = |command: &str| {
            let input = format!(r#"{{"tool_input":{{"command":{command:?}}}}}"#);
            let output = tapas_with_stdin(&["--hook-eval", target], input.as_bytes(), &[]);
            assert!(output.status.success(), "{target}: {command}");
            String::from_utf8(output.stdout).expect("UTF-8 hook output")
        };

        // `@` marks where the launcher belongs; every other byte is unchanged.
        for marked in [
            "cd web && @cargo test",
            "cd 'my dir' &&  @git status",
            "@timeout 60 cargo test; timeout 5 unknown-tool; timeout $T git log",
            "cd $HOME/x && @npx vitest run",
            "@git status && @git diff; @ls -la || @cargo test",
            "@git status;\n\n  @git diff\n",
            "echo \"a && b; $HOME\"; @git status",
            "echo a\\;git status; @git diff",
            "git log | head -5; @git status",
            "cat x |\n grep y; @git status",
            "git log > out 2>&1; @git status",
            "FOO=1 @git log; cat a.rs; @git status",
            "A='x y' B=\"z\\\" w\" C= PATH=$PWD/bin:$PATH @npm test; CI=1 cat a.rs",
            "env CI=1 @npm test && time @cargo test; time CI=1 @ls -la",
            "env git status; env -i A=1 git log; env A=1 -u B git log; A=1; @ls -la",
            "LD_PRELOAD=x git log; DYLD_X=1 git log; A=1 LD_X=1 git log; @ls -la; A=(1) git log",
            "G=/usr/bin/git && $G status; L=\"/bin/ls\" @git log; @git status",
            "@docker compose exec web ls || @git status",
            "@cargo test 2>&1",
            "cd web 2>/dev/null && @ls -la 2> /dev/null; @git log 2>/dev/null 2>&1\n",
            "git log 2>&1 | head; ls >out 2>&1; ls 2>err; ls 2>&1 >out; @git status",
            "ls a\\ 2>&1; ls a2>&1; @git status",
            "cat > a <<'EOF'\nit's; git diff\n EOF\nEOF\n@git status",
            "cat <<\"END\" > a && @git diff\n$(git log\nEND\n\n@git status",
            "python3 - <<'EOF' &&\ngit diff\nEOF\n@git status",
            "@git status; cat <<'EOF'\ngit diff\nEOF",
            // Only the commands before syntax that Tapas does not know.
            "@git status && echo $(git diff; ls)",
            "@git status && echo `git diff`",
            "@git status; { git diff; } > out",
            "@git status; cat <<EOF\ngit diff\nEOF",
            "@git status; cat <<-'EOF'\ngit diff\n\tEOF\ngit log",
            "@git status; cat <<'EOF'x\ngit diff\nEOF\ngit log\nEOFx",
            "@git status; cat <<'A' <<'B'\nA\ngit diff\nB",
            "@git status; cat <<'EOF' |\ngit diff\nEOF\nwc",
            "@git status; cat <<'EOF' 'a\ngit diff\nEOF\nb'",
            "@git status; cat <<'EOF' \\\n> out\ngit diff\nEOF",
            "@git status; cat <<'EOF'\ngit diff",
            "@git status; (git diff; ls) > out",
            "@git status && for x in a b; do git diff; done > out",
            "@git status || exec > out; git diff",
            "D=$(git rev-parse --show-toplevel) && @git status",
            "D=a; echo \"${D}\"; @git diff ${D}/a.rs \"b${D}\" src/{lib,main}*.rs; @git status",
            "@git status; git diff {a,b}.rs; git diff -{a,b}; git diff ${D}; git diff -U${D}",
            "cd \"$(dirname \"$(ls a | head -1)\")\"; @git status",
            "echo $(printf '%s' ')' \\) \"; git log; )\"); @git status",
            "echo $((1 + (2 * 3))); @git status",
        ] {
            let stdout = hook(&marked.replace('@', ""));
            let expected = marked.replace('@', &format!("'{executable}' "));
            let expected = if target == "claude" {
                format!("\"command\":{expected:?}")
            } else {
                format!("{expected}\n")
            };
            assert!(stdout.contains(&expected), "{target}: {marked}: {stdout:?}");
        }

        // Nothing is wrapped after shell syntax that can hide a list boundary,
        // redirect later output or repeat a command.
        for command in [
            "cd web && unknown-tool --flag",
            "cd web && git log | head",
            "echo \"$(printf %s \"; git status; \")\"",
            "echo \"${x:-\"; git status; \"}\"",
            "echo ${x;git status;}",
            "echo a{b';',c}; git status",
            "echo $'\\'; git diff; ' 'a\\'",
            "(cd web; git status; ls) > out",
            "echo x # it's\necho 'a; git diff; b' # it's",
            "eval 'exec > out'; git status",
            "sleep 1 & git status",
            "for x in a b; do echo $x; git status; done",
            "if true; then\ngit status\nfi",
            "[[ a || git status || b ]]",
            "for x in a b; git status",
            "repeat 3 echo x; git status",
            "command exec > out; git status",
            "command -p exec > out; git status",
            "time -p for x in a b; do echo; git status; done > out",
            "LC_ALL=C 'exec' > out; git status",
            "> out exec; git status",
            "echo \\>& git diff; git status",
            "git status; echo 'open",
            "git status && sleep 1 &",
            "X=$(date +%s) exec > out; git status",
            "$(echo exec) > out; git status",
            "echo $(case x in x) echo;; esac; git diff; ls); git status",
            "echo $(ls # it's )\n); git status",
        ] {
            assert!(hook(command).is_empty(), "{target}: {command}");
        }
    }

    let codex = tapas_with_stdin(
        &["--hook-eval", "codex"],
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"cd web && git status"}}"#,
        &[],
    );
    assert!(codex.status.success());
    assert!(codex.stdout.is_empty());
}

#[test]
fn claude_and_opencode_hooks_group_numbered_searches_after_head() {
    let executable = env!("CARGO_BIN_EXE_tapas");
    for target in ["claude", "opencode"] {
        let hook = |command: &str| {
            let input = format!(r#"{{"tool_input":{{"command":{command:?}}}}}"#);
            let output = tapas_with_stdin(&["--hook-eval", target], input.as_bytes(), &[]);
            String::from_utf8(output.stdout).expect("UTF-8 hook output")
        };
        // `@` marks where the grouping stage belongs.
        for marked in [
            "grep -rn 'a | b' src | head@",
            "cd web && grep -rnE \"x|y\" src 2>/dev/null | head -50@ && ls >out",
            "rg -n x src 2>&1|head -n 5@\nrg -n y | head -n20 2>/dev/null@  ; echo done",
            "grep -n x a.rs b.rs |\n  head -5@",
            "grep -rn -A 3 x src | head -5@",
            "grep -n -A3 x a.rs b.rs | head -5@",
            "grep -rn --include=*.rs x ~/web | head -5@",
            "D=/srv/web; grep -n 'x' $D/a.rs $D/b.rs | head -5@",
            "grep -rn x src | tail -5@",
            "grep -rn x src 2>/dev/null | grep -v 'a|b' | grep -iE \"c|d\" | head -5@",
        ] {
            let stdout = hook(&marked.replace('@', ""));
            let expected = marked.replace('@', &format!(" | '{executable}' --group-hits"));
            let expected = if target == "claude" {
                format!("\"command\":{expected:?}")
            } else {
                format!("{expected}\n")
            };
            assert!(stdout.contains(&expected), "{target}: {marked}: {stdout:?}");
        }
        for command in [
            // The hits may not carry both a path and a line number.
            "grep -r x src | head -5",
            "grep -rhn x src | head -5",
            "grep -r -C2 x src | head -5",
            "grep -rnc x src | head -5",
            "rg x src | head -5",
            "rg -n --json x src | head -5",
            "rg -n -l x src | head -5",
            // Other pipelines stay as written.
            "git log | head -5",
            "cat x | grep -n y | head -5",
            "grep -rn x src | sort | head -5",
            "grep -rn x src | head -5 | wc -l",
            "grep -rn x src | head -c 50",
            "grep -rn x src | head -n -5",
            // These filters change lines, read other files or decide the exit code.
            "grep -rn x src | grep -vn y | head -5",
            "grep -rn x src | grep -o y | head -5",
            "grep -rn x src | grep -c y | head -5",
            "grep -rn x src | grep -v y z.rs | head -5",
            "grep -rn x src | grep -v | head -5",
            "grep -rn x src | grep -v $Y | head -5",
            "grep -rn x src | grep -v y",
            // These counts can make `head` fail.
            "grep -rn x src | head -n 0",
            "grep -rn x src | head -99999999999999999999",
            "grep -rn x src | head -5 out",
            "grep -rn x src | head -5 > out",
            "grep -rn x src > out | head -5",
            "grep -rn x src |& head -5",
            "grep -rn x \\| head -5",
            // The variable could hold `-h`, which drops the paths.
            "grep -n $OPTIONS x a.rs b.rs | head -5",
            "grep -n \"$OPTIONS\" x a.rs b.rs | head -5",
            "grep -n -$OPTIONS x a.rs b.rs | head -5",
            "grep -rn 'x | head -5'",
        ] {
            assert_eq!(
                hook(command).matches("--group-hits").count(),
                0,
                "{target}: {command}"
            );
        }
    }
}

#[test]
fn claude_and_opencode_hooks_shorten_reports_after_tail() {
    let executable = env!("CARGO_BIN_EXE_tapas");
    for target in ["claude", "opencode"] {
        let hook = |mode: &str, command: &str| {
            let input =
                format!(r#"{{"permission_mode":"{mode}","tool_input":{{"command":{command:?}}}}}"#);
            let output = tapas_with_stdin(&["--hook-eval", target], input.as_bytes(), &[]);
            String::from_utf8(output.stdout).expect("UTF-8 hook output")
        };
        for (piped, command, rest) in [
            ("cargo test 2>&1 | tail -40", "cargo test", ""),
            (
                "cd web && npm test -- 'a | b' | tail -n 20",
                "npm test -- 'a | b'",
                "; echo done",
            ),
            ("timeout 9 npm test | tail -9", "timeout 9 npm test", ""),
            ("./gradlew test 2>&1 | tail -30", "./gradlew test", ""),
            (
                "gh run view 1 --log-failed | tail -50",
                "gh run view 1 --log-failed",
                "",
            ),
            (
                "docker build -t x . 2>&1 | tail -20",
                "docker build -t x .",
                "",
            ),
            ("CI=1 npm test 2>&1 | tail -9", "npm test", ""),
            (
                "npx vitest run src/*.ts 2>&1 | grep -v skip | head -60",
                "npx vitest run src/*.ts",
                "",
            ),
        ] {
            let expected = format!("{piped} | '{executable}' --filter-output {command}{rest}");
            let expected = if target == "claude" {
                format!("\"command\":{expected:?}")
            } else {
                format!("{expected}\n")
            };
            let stdout = hook("default", &format!("{piped}{rest}"));
            assert!(stdout.contains(&expected), "{target}: {piped}: {stdout:?}");
        }
        for command in [
            // A cut can fall in the middle of what these filters read as one record.
            "git status | head -5",
            "docker ps | tail -5",
            "gh run view 1 | tail -5",
            // The filter would leave out steps whose lines the search picked.
            "gh run view 1 --log-failed | grep timeout | tail -5",
            // Output for programs, and commands that are not Tapas's own.
            "npm ls --json | head -50",
            "node build.js | tail -5",
            "cargo test | tail -f",
            "cargo test | sort | tail -5",
            "cargo test | tail -5 > out",
        ] {
            assert!(
                !hook("default", command).contains("--filter-output"),
                "{command}"
            );
        }
    }
    let auto = br#"{"permission_mode":"auto","tool_input":{"command":"cargo test | tail -5"}}"#;
    assert!(
        tapas_with_stdin(&["--hook-eval", "claude"], auto, &[])
            .stdout
            .is_empty()
    );
}

#[test]
fn filter_output_shortens_part_of_a_report_without_claiming_success() {
    let part = b"test a::works ... ok\n\
        test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n\n\
        error: 1 target failed:\n    `--test cli`\n";
    let command = ["--filter-output", "cargo", "test"];
    let shortened = tapas_with_stdin(&command, part, &[]);
    assert_eq!(shortened.status.code(), Some(0));
    let text = String::from_utf8(shortened.stdout).expect("UTF-8 output");
    assert!(
        text.len() < part.len() && !text.contains("a::works"),
        "{text}"
    );
    assert!(
        text.contains("error: 1 target failed:\n    `--test cli`\n"),
        "{text}"
    );

    for (args, input, env) in [
        (&command[..], &part[..], &[("TAPAS_LOSSLESS", "1")][..]),
        (&command, b"  no report\n\n\n\xff", &[]),
        (
            &["--filter-output", "npm", "run", "x"],
            b"a:   1\n  b:  2\n",
            &[],
        ),
    ] {
        assert_eq!(tapas_with_stdin(args, input, env).stdout, input);
    }
    assert_eq!(
        tapas_with_stdin(&["--filter-output"], b"", &[])
            .status
            .code(),
        Some(2)
    );
}

#[test]
fn claude_and_opencode_hooks_wrap_arguments_the_shell_expands() {
    let launcher = format!("'{}' ", env!("CARGO_BIN_EXE_tapas"));
    let eval = |target: &str, cwd: &str, command: &str| {
        let input = format!(
            r#"{{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"{cwd}","tool_input":{{"command":{command:?}}}}}"#
        );
        let output = tapas_with_stdin(&["--hook-eval", target], input.as_bytes(), &[]);
        String::from_utf8(output.stdout).expect("UTF-8 hook output")
    };
    for command in [
        "grep -n x src/*.rs",
        "grep -rn --include=*.rs x src",
        "ls ~/web app/[id]/page.ts?",
        "git diff HEAD~1",
        "grep -n x $D/a.rs src/$NAME.rs",
        "grep -n '^x$' \"$D/a b.rs\"",
        "grep -n \"^x$\" a.rs",
        "grep -nE \"x$|y$\" a.rs",
    ] {
        for target in ["claude", "opencode"] {
            let output = eval(target, "/repo", command);
            // Quoting an argument would stop the shell from expanding it.
            assert!(
                output
                    .replace("\\\"", "\"")
                    .contains(&format!("{launcher}{command}")),
                "{target}: {output}"
            );
        }
        // This hook also approves the command, so it must know every argument.
        assert_eq!(eval("codex", "/repo", command), "", "{command}");
    }
    for command in [
        // A file name could become the command or one of its options.
        "gi* status",
        "~/bin/git status",
        "grep -n x *.rs",
        "ls ?.rs",
        "ls [ab].rs",
        "ls ''*",
        "$TOOL/git status",
        "ls $D",
        "ls \"$D\"",
        "ls ''$D",
        "ls $1/web",
    ] {
        assert_eq!(eval("claude", "/repo", command), "", "{command}");
    }
    assert_eq!(
        eval("claude", "/repo/.claude/worktrees/f", "git diff HEAD~1"),
        ""
    );
}

#[test]
fn group_hits_drops_repeated_paths_unless_lossless() {
    let input = b"src/a.rs:3:x\nsrc/a.rs:9:x\nsrc/b.rs:1:x\ngrep: c: Permission denied\n";
    let grouped = tapas_with_stdin(&["--group-hits"], input, &[]);
    assert_eq!(grouped.status.code(), Some(0));
    assert_eq!(
        grouped.stdout,
        b"src/a.rs:3:x\n:9:x\nsrc/b.rs:1:x\ngrep: c: Permission denied\n"
    );
    let lossless = tapas_with_stdin(&["--group-hits"], input, &[("TAPAS_LOSSLESS", "1")]);
    assert_eq!(lossless.stdout, input);
}

#[test]
fn claude_hook_applies_worktree_and_auto_mode_rules_to_command_lists() {
    let executable = env!("CARGO_BIN_EXE_tapas");
    let hook = |cwd: &str, mode: &str, command: &str| {
        let input = format!(
            r#"{{"cwd":"{cwd}","permission_mode":"{mode}","tool_input":{{"command":"{command}"}}}}"#
        );
        let output = tapas_with_stdin(&["--hook-eval", "claude"], input.as_bytes(), &[]);
        assert!(output.status.success());
        String::from_utf8(output.stdout).expect("UTF-8 hook output")
    };
    let worktree = hook(
        "/repo/.claude/worktrees/f",
        "default",
        "cd web && git status && cargo test",
    );
    assert!(worktree.contains(&format!(
        "\"cd web && git status && '{executable}' cargo test\""
    )));

    // One command the classifier would refuse behind a launcher leaves the
    // whole list alone.
    for (command, launchers) in [
        ("cd web && git status; echo --; git diff", 2),
        ("cd web && git push", 0),
        ("git status && git push", 0),
        ("git status; rm -r out", 0),
        ("git status; echo x > out", 0),
        ("cd web 2>/dev/null; git status 2>&1", 1),
        ("git status 2>&1; git push 2>&1", 0),
        ("git status; grep -rn x src | head -5", 2),
        ("git push; grep -rn x src | head -5", 0),
        ("D=~/web; grep -n x $D/a.rs", 1),
        ("D=web git push; grep -n x $D/a.rs", 0),
        // Nothing shows which option the variable adds.
        ("D=--output=; git diff $D/out", 0),
        ("F=' -delete'; find . -name a$F", 0),
        ("git log -S '$D' -- src", 1),
        // Plain readers may stand beside a rewritten command, as written.
        ("cat a.rs; git status", 1),
        ("cat a.rs | tr a b; git status", 1),
        ("sed -n '1,5p' a.rs && git diff", 1),
        (
            "git status; grep -v '|' a.rs | sort -k2,2nr | uniq -c 2>&1",
            1,
        ),
        // These forms of the same programs write.
        ("sed -i s/a/b/ a.rs; git status", 0),
        ("sed -n '1w out' a.rs; git status", 0),
        ("sed -n 1p a.rs -i; git status", 0),
        ("sort -no out a.rs; git status", 0),
        ("sort --output=out a.rs; git status", 0),
        ("uniq a.rs out; git status", 0),
        ("git status; cat a.rs | tee out", 0),
        ("git status; cat a.rs | xargs rm", 0),
        ("git status; cat 'a|cat ' > out", 0),
        ("git status; GIT_EXTERNAL_DIFF=./run git diff", 0),
    ] {
        let output = hook("/repo", "auto", command);
        assert_eq!(output.matches(executable).count(), launchers, "{command}");
    }
}

#[test]
fn claude_hook_leaves_git_unwrapped_inside_claude_worktrees() {
    let event = |cwd: &str, command: &str| {
        format!(r#"{{"cwd":"{cwd}","tool_input":{{"command":"{command}"}}}}"#)
    };
    for cwd in [
        "/repo/.claude/worktrees/feature",
        "/repo/.claude/worktrees/feature/src",
    ] {
        for command in [
            "git status",
            "/usr/bin/git status --short",
            "git status 2>&1",
        ] {
            let output = tapas_with_stdin(
                &["--hook-eval", "claude"],
                event(cwd, command).as_bytes(),
                &[],
            );
            assert!(output.status.success());
            assert!(output.stdout.is_empty(), "{cwd}: {command}");
            assert!(output.stderr.is_empty());
        }
    }

    for (cwd, command) in [
        ("/repo", "git status"),
        ("/repo/worktrees/feature", "git status"),
        ("/repo/.claude/worktrees/feature", "cargo build"),
    ] {
        let output = tapas_with_stdin(
            &["--hook-eval", "claude"],
            event(cwd, command).as_bytes(),
            &[],
        );
        assert!(output.status.success());
        assert!(!output.stdout.is_empty(), "{cwd}: {command}");
    }

    let opencode = tapas_with_stdin(
        &["--hook-eval", "opencode"],
        event("/repo/.claude/worktrees/feature", "git status").as_bytes(),
        &[],
    );
    assert!(opencode.status.success());
    assert!(!opencode.stdout.is_empty());
}

#[test]
fn claude_hook_in_auto_mode_rewrites_only_read_only_commands() {
    let event = |mode: &str, command: &str| {
        format!(r#"{{"permission_mode":"{mode}","tool_input":{{"command":"{command}"}}}}"#)
    };
    let hook = |mode: &str, command: &str| {
        let output = tapas_with_stdin(
            &["--hook-eval", "claude"],
            event(mode, command).as_bytes(),
            &[],
        );
        assert!(output.status.success(), "{mode}: {command}");
        assert!(output.stderr.is_empty(), "{mode}: {command}");
        output.stdout
    };

    // Commands the auto-mode classifier denied once the hook had wrapped them,
    // and the other mutating forms the classifier reviews.
    let mutating = [
        "cat /private/tmp/session/tasks/b1x2.output",
        "gh pr create --title Title --body Body",
        "git branch",
        "git push",
        "git commit -m message",
        "git rm file.txt",
        "gh api -X POST repos/owner/repo/issues",
        "gh api -XPATCH repos/owner/repo",
        "gh api repos/owner/repo/issues -f title=Title",
        "curl -sL https://example.com/file.tgz -o file.tgz",
        "curl -sLo file.tgz https://example.com/file.tgz",
        "curl -O https://example.com/file.tgz",
        "curl -X POST https://example.com/api",
        "curl --data payload https://example.com/api",
        "curl --etag-save etag.txt https://example.com",
        "curl --hsts hsts.txt https://example.com",
        "curl --alt-svc cache.txt https://example.com",
        "curl --stderr errors.txt https://example.com",
        "curl -Q DELE ftp://example.com/",
        "curl -sQ DELE ftp://example.com/",
        "curl --quote DELE ftp://example.com/",
        "docker compose config -o compose.yml",
        "docker compose config -qo compose.yml",
        "docker compose config --output=compose.yml",
        "docker-compose config --output compose.yml",
        "docker run --rm alpine true",
        "docker exec container ls",
        "find . -delete",
        "GIT_EXTERNAL_DIFF=./run git diff",
    ];
    for command in mutating {
        assert!(hook("auto", command).is_empty(), "auto: {command}");
    }

    let read_only = [
        "gh pr view 147",
        "gh pr checks 147",
        "gh run list",
        "gh api repos/owner/repo/pulls",
        "git status",
        "git diff",
        "git log --oneline",
        "/usr/bin/git status --short",
        "grep -rn needle src",
        "rg needle",
        "ls -la",
        "curl -sL https://example.com",
        "docker ps",
        "docker logs container",
        "docker compose config",
        "docker compose config -q",
        "curl -sI https://example.com",
    ];
    for command in read_only {
        assert!(!hook("auto", command).is_empty(), "auto: {command}");
    }

    // Outside auto mode the classifier does not review the call, so the
    // supported catalog is rewritten as before.
    for mode in ["default", "acceptEdits", "bypassPermissions", "dontAsk"] {
        for command in [
            "git push",
            "gh pr create --title Title --body Body",
            "docker run --rm alpine true",
            "cargo build",
        ] {
            assert!(!hook(mode, command).is_empty(), "{mode}: {command}");
        }
    }
}

#[test]
fn claude_hook_leaves_background_commands_unwrapped() {
    for input in [
        br#"{"tool_input":{"command":"git status","run_in_background":true}}"#.as_slice(),
        br#"{"cwd":"/repo","tool_input":{"command":"bun run --cwd apps/playground dev","run_in_background":true}}"#,
    ] {
        let output = tapas_with_stdin(&["--hook-eval", "claude"], input, &[]);
        assert!(output.status.success());
        assert!(
            output.stdout.is_empty(),
            "{}",
            String::from_utf8_lossy(input)
        );
        assert!(output.stderr.is_empty());
    }

    for input in [
        br#"{"tool_input":{"command":"git status","run_in_background":false}}"#.as_slice(),
        br#"{"tool_input":{"command":"git status"}}"#,
    ] {
        let output = tapas_with_stdin(&["--hook-eval", "claude"], input, &[]);
        assert!(output.status.success());
        assert!(
            !output.stdout.is_empty(),
            "{}",
            String::from_utf8_lossy(input)
        );
    }
}

#[test]
fn codex_hook_allows_only_the_rewritten_command() {
    let eligible = tapas_with_stdin(
        &["--hook-eval", "codex"],
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"git status --short","description":"working tree"}}"#,
        &[("PATH", "/usr/bin:/bin")],
    );

    assert!(eligible.status.success());
    let executable = env!("CARGO_BIN_EXE_tapas");
    let output = String::from_utf8(eligible.stdout).expect("UTF-8 hook output");
    assert!(output.contains("\"permissionDecision\":\"allow\""));
    assert!(output.contains("GIT_OPTIONAL_LOCKS=0"));
    assert!(output.contains("GIT_CONFIG_KEY_1=log.showSignature"));
    assert!(output.contains("GIT_CONFIG_KEY_2=format.pretty"));
    assert!(output.contains(&format!("'{executable}'")));
    assert!(output.contains("'/usr/bin/git' 'status' '--short'"));
    assert!(output.contains("\"description\":\"working tree\""));
    assert!(eligible.stderr.is_empty());

    let diff = tapas_with_stdin(
        &["--hook-eval", "codex"],
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"git diff --stat"}}"#,
        &[("PATH", "/usr/bin:/bin")],
    );
    let diff_output = String::from_utf8(diff.stdout).expect("UTF-8 hook output");
    assert!(diff_output.contains("'diff' '--no-ext-diff' '--no-textconv' '--stat'"));

    // A backslash in double quotes that escapes nothing is literal in POSIX
    // shells; the rewrite must keep it or the regex silently changes.
    let pattern = tapas_with_stdin(
        &["--hook-eval", "codex"],
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"git log --grep \"fix\\|bug\" --oneline"}}"#,
        &[("PATH", "/usr/bin:/bin")],
    );
    let pattern_output = String::from_utf8(pattern.stdout).expect("UTF-8 hook output");
    assert!(
        pattern_output.contains(r"'--grep' 'fix\\|bug' '--oneline'"),
        "{pattern_output}"
    );

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("time after epoch")
        .as_nanos();
    let shadow_root =
        std::env::temp_dir().join(format!("tapas-cli-shadow-{}-{unique}", std::process::id()));
    let shadow_bin = shadow_root.join("bin");
    fs::create_dir_all(&shadow_bin).expect("create shadow bin");
    let shadow_git = shadow_bin.join("git");
    fs::write(&shadow_git, b"#!/bin/sh\nexit 0\n").expect("write shadow git");
    fs::set_permissions(&shadow_git, fs::Permissions::from_mode(0o755))
        .expect("make shadow git executable");
    let shadow_input = format!(
        "{{\"hook_event_name\":\"PreToolUse\",\"tool_name\":\"Bash\",\"cwd\":{:?},\"tool_input\":{{\"command\":\"git status\"}}}}",
        shadow_root.to_str().expect("UTF-8 shadow path")
    );
    let shadowed = tapas_with_stdin(
        &["--hook-eval", "codex"],
        shadow_input.as_bytes(),
        &[("PATH", shadow_bin.to_str().expect("UTF-8 shadow bin"))],
    );
    assert!(shadowed.status.success());
    assert!(shadowed.stdout.is_empty());
    assert!(shadowed.stderr.is_empty());

    let workspace = shadow_root.join("project");
    let nested = workspace.join("subdirectory");
    let workspace_bin = workspace.join("bin");
    fs::create_dir_all(&nested).expect("create nested workspace directory");
    fs::create_dir_all(&workspace_bin).expect("create workspace bin");
    fs::create_dir(workspace.join(".git")).expect("create workspace marker");
    let workspace_git = workspace_bin.join("git");
    fs::write(&workspace_git, b"#!/bin/sh\nexit 0\n").expect("write workspace git");
    fs::set_permissions(&workspace_git, fs::Permissions::from_mode(0o755))
        .expect("make workspace git executable");
    let nested_input = format!(
        "{{\"hook_event_name\":\"PreToolUse\",\"tool_name\":\"Bash\",\"cwd\":{:?},\"tool_input\":{{\"command\":\"git status\"}}}}",
        nested.to_str().expect("UTF-8 nested path")
    );
    let nested_path = format!("{}:/usr/bin:/bin", workspace_bin.display());
    let nested_shadow = tapas_with_stdin(
        &["--hook-eval", "codex"],
        nested_input.as_bytes(),
        &[("PATH", &nested_path)],
    );
    fs::remove_dir_all(&shadow_root).expect("remove shadow root");
    let nested_output = String::from_utf8(nested_shadow.stdout).expect("UTF-8 hook output");
    assert!(nested_shadow.status.success());
    assert!(nested_output.contains("'/usr/bin/git' 'status'"));
    assert!(nested_shadow.stderr.is_empty());

    for input in [
        br#"{"tool_name":"Bash","tool_input":{"command":"git status"}}"#.as_slice(),
        br#"{"hook_event_name":"PostToolUse","tool_name":"Bash","tool_input":{"command":"git status"}}"#,
        br#"{"hook_event_name":"PreToolUse","tool_input":{"command":"git status"}}"#,
        br#"{"hook_event_name":"PreToolUse","tool_name":"Shell","tool_input":{"command":"git status"}}"#,
    ] {
        let ignored = tapas_with_stdin(
            &["--hook-eval", "codex"],
            input,
            &[("PATH", "/usr/bin:/bin")],
        );
        assert!(ignored.status.success());
        assert!(ignored.stdout.is_empty(), "input: {input:?}");
        assert!(ignored.stderr.is_empty(), "input: {input:?}");
    }

    let already_wrapped = format!(
        "{{\"hook_event_name\":\"PreToolUse\",\"tool_name\":\"Bash\",\"cwd\":\"/tmp\",\"tool_input\":{{\"command\":\"'{executable}' git status\"}}}}"
    );
    let oversized = format!(
        "{{\"hook_event_name\":\"PreToolUse\",\"tool_name\":\"Bash\",\"cwd\":\"/tmp\",\"tool_input\":{{\"command\":\"git status\",\"description\":\"{}\"}}}}",
        "x".repeat(64 * 1024)
    );
    for input in [
        b"invalid JSON".to_vec(),
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"git status | cat"}}"#.to_vec(),
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"git status\nrm -rf x"}}"#.to_vec(),
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"git reset --hard"}}"#.to_vec(),
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"./git status"}}"#.to_vec(),
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"rg --pre 'rm -rf .' needle"}}"#.to_vec(),
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"rg --pre-glob='*.md' needle"}}"#.to_vec(),
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"rg --hostname-bin=touch needle"}}"#.to_vec(),
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"rg --search-zip needle"}}"#.to_vec(),
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"rg -z needle"}}"#.to_vec(),
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"find . -delete"}}"#.to_vec(),
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"find . -exec touch changed {} +"}}"#.to_vec(),
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"find . -fprint listing.txt"}}"#.to_vec(),
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"git diff --output=changes.patch"}}"#.to_vec(),
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"git diff --ext-diff"}}"#.to_vec(),
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"git show --textconv HEAD:file"}}"#.to_vec(),
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"git log --show-signature"}}"#.to_vec(),
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"git log --format=%G?"}}"#.to_vec(),
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"git log --pretty=verify"}}"#.to_vec(),
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"tree -o listing.txt"}}"#.to_vec(),
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"tree --output=listing.txt"}}"#.to_vec(),
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"npm test"}}"#.to_vec(),
        br#"{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{"command":"unknown command"}}"#.to_vec(),
        already_wrapped.into_bytes(),
        oversized.into_bytes(),
    ] {
        let ignored = tapas_with_stdin(
            &["--hook-eval", "codex"],
            &input,
            &[("PATH", "/usr/bin:/bin")],
        );
        assert!(ignored.status.success());
        assert!(ignored.stdout.is_empty(), "input length: {}", input.len());
        assert!(ignored.stderr.is_empty(), "input length: {}", input.len());
    }

    let self_check = tapas(&["--hook-eval", "codex", "--self-check"]);
    assert!(self_check.status.success());
    assert!(self_check.stdout.is_empty());
    assert!(self_check.stderr.is_empty());
}

#[test]
fn codex_hook_keeps_the_expanded_catalog_outside_its_read_only_allowlist() {
    for command in [
        "diff",
        "golangci-lint",
        "gt",
        "prisma",
        "rake",
        "rspec",
        "rubocop",
        "wc",
    ] {
        let input = format!(
            r#"{{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{{"command":"{command} --version"}}}}"#,
        );
        let output = tapas_with_stdin(
            &["--hook-eval", "codex"],
            input.as_bytes(),
            &[("PATH", "/usr/bin:/bin")],
        );
        assert!(output.status.success(), "command: {command}");
        assert!(output.stdout.is_empty(), "command: {command}");
        assert!(output.stderr.is_empty(), "command: {command}");
    }
}

#[test]
fn hooks_leave_plain_file_readers_unwrapped() {
    for target in ["claude", "opencode", "codex"] {
        for command in ["cat a.ts", "head a.ts", "tail a.ts", "wc -l a.ts"] {
            let input = format!(
                r#"{{"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":"/tmp","tool_input":{{"command":"{command}"}}}}"#,
            );
            let output = tapas_with_stdin(
                &["--hook-eval", target],
                input.as_bytes(),
                &[("PATH", "/usr/bin:/bin")],
            );
            assert!(
                output.status.success(),
                "target: {target}, command: {command}"
            );
            assert!(
                output.stdout.is_empty(),
                "target: {target}, command: {command}, output: {:?}",
                String::from_utf8_lossy(&output.stdout),
            );
            assert!(
                output.stderr.is_empty(),
                "target: {target}, command: {command}"
            );
        }
    }
}

#[test]
fn opencode_hook_returns_only_the_rewritten_command() {
    let eligible = tapas_with_stdin(
        &["--hook-eval", "opencode"],
        br#"{"tool_input":{"command":"git status --short"}}"#,
        &[],
    );
    assert!(eligible.status.success());
    let executable = env!("CARGO_BIN_EXE_tapas");
    assert_eq!(
        eligible.stdout,
        format!("'{executable}' git status --short\n").as_bytes()
    );
    assert!(eligible.stderr.is_empty());

    for input in [
        br#"{"tool_input":{"command":"git status | cat"}}"#.as_slice(),
        br#"{"tool_input":{"command":"unknown command"}}"#,
        b"invalid",
    ] {
        let ignored = tapas_with_stdin(&["--hook-eval", "opencode"], input, &[]);
        assert!(ignored.status.success());
        assert!(ignored.stdout.is_empty());
        assert!(ignored.stderr.is_empty());
    }
}

#[test]
fn legacy_stream_and_home_state_have_no_effect() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("time after epoch")
        .as_nanos();
    let home = std::env::temp_dir().join(format!("tapas-cli-{}-{unique}", std::process::id()));
    fs::create_dir_all(home.join(".smll")).expect("create legacy state directory");
    fs::write(home.join(".smll/config"), b"stream=1\n").expect("write legacy config");
    let home_value = home.to_str().expect("UTF-8 temporary path");

    let baseline = tapas_with_stdin(&["git", "status"], b"", &[]);
    let legacy = tapas_with_stdin(
        &["git", "status"],
        b"",
        &[("HOME", home_value), ("SMLL_STREAM", "1")],
    );

    fs::remove_dir_all(&home).expect("remove temporary home");
    assert_eq!(legacy.status.code(), baseline.status.code());
    assert_eq!(legacy.stdout, baseline.stdout);
    assert_eq!(legacy.stderr, baseline.stderr);
}

#[test]
fn stream_environment_names_do_not_disrupt_non_streaming_execution() {
    let baseline = tapas_with_stdin(&["/usr/bin/printf", "ok\\n"], b"", &[]);
    let configured = tapas_with_stdin(
        &["/usr/bin/printf", "ok\\n"],
        b"",
        &[("TAPAS_STREAM", "1"), ("SMLL_STREAM", "0")],
    );

    assert!(configured.status.success());
    assert_eq!(configured.stdout, baseline.stdout);
    assert_eq!(configured.stderr, baseline.stderr);
}

fn unique_metrics_path(label: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    std::env::temp_dir().join(format!("tapas-metrics-{label}-{nanos}.jsonl"))
}

/// The recorder writes single-line JSON with a fixed key order and no nested
/// objects, so substring checks are sufficient and keep the test dependency
/// set unchanged.
fn metric_field(line: &str, key: &str) -> String {
    let needle = format!("\"{key}\":");
    let start = line
        .find(&needle)
        .unwrap_or_else(|| panic!("missing {key:?} in {line:?}"))
        + needle.len();
    let rest = &line[start..];
    let end = rest.find([',', '}']).unwrap_or(rest.len());
    rest[..end].trim_matches('"').to_owned()
}

fn metric_lines(path: &std::path::Path) -> Vec<String> {
    fs::read_to_string(path)
        .expect("read metrics file")
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_owned)
        .collect()
}

/// Run tapas the way an agent hook rewrite does: the hook writes the absolute
/// path of the tapas executable, so the shell hands that path to tapas as
/// `argv[0]`. `arg0` overrides it to emulate other launches. The environment
/// is cleared so `HOME` is always the temporary directory given here.
fn tapas_in_home(
    args: &[&str],
    arg0: Option<&str>,
    home: &std::path::Path,
    env: &[(&str, &str)],
) -> Output {
    use std::os::unix::process::CommandExt;

    let mut command = Command::new(env!("CARGO_BIN_EXE_tapas"));
    if let Some(arg0) = arg0 {
        command.arg0(arg0);
    }
    command
        .args(args)
        .env_clear()
        .env("HOME", home)
        .envs(env.iter().copied())
        .stdin(Stdio::null())
        .output()
        .expect("run tapas")
}

fn temp_home(label: &str) -> std::path::PathBuf {
    let home = unique_metrics_path(label).with_extension("home");
    fs::create_dir_all(&home).expect("create temp HOME");
    home
}

#[test]
fn compaction_metrics_are_recorded_only_when_the_path_is_set_or_launched_by_a_hook() {
    let home = temp_home("unset");
    let default_path = home.join(".tapas/metrics.jsonl");

    // Typed by a person or an agent: argv[0] is the bare name, not the
    // absolute path a hook rewrite writes.
    let typed = tapas_in_home(&["git", "status"], Some("tapas"), &home, &[]);
    assert!(typed.status.success());
    assert!(
        !default_path.exists(),
        "no default metrics outside a hook rewrite"
    );

    let empty = tapas_in_home(
        &["git", "status"],
        Some("tapas"),
        &home,
        &[("TAPAS_COMPACTION_METRICS_PATH", "")],
    );
    assert!(empty.status.success());
    assert!(!default_path.exists(), "empty env var records nothing");

    fs::remove_dir_all(&home).ok();
}

#[test]
fn hook_rewritten_run_appends_one_line_to_the_default_metrics_file() {
    let home = temp_home("hook-default");
    let default_path = home.join(".tapas/metrics.jsonl");

    let output = tapas_in_home(&["git", "status"], None, &home, &[]);
    assert!(output.status.success());

    let lines = metric_lines(&default_path);
    assert_eq!(lines.len(), 1, "exactly one line per run: {lines:?}");
    let line = &lines[0];
    assert!(line.starts_with('{') && line.ends_with('}'), "{line:?}");
    assert_eq!(metric_field(line, "command"), "git");
    assert_eq!(metric_field(line, "hook"), "true");
    assert_eq!(metric_field(line, "changed"), "true");
    let recorded: u64 = metric_field(line, "ts")
        .parse()
        .expect("ts is Unix seconds");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock after epoch")
        .as_secs();
    assert!(
        recorded <= now && now - recorded < 300,
        "ts is the time of the run: {line:?}"
    );
    assert!(
        ["byte_exact", "fact_complete", "potentially_lossy"]
            .contains(&metric_field(line, "evidence").as_str()),
        "{line:?}"
    );
    let dropped: usize = metric_field(line, "lines_dropped")
        .parse()
        .expect("lines_dropped is a count");
    assert!(dropped > 0, "git status compaction drops lines: {line:?}");

    let mode = fs::metadata(&default_path)
        .expect("metrics file")
        .permissions()
        .mode();
    assert_eq!(mode & 0o077, 0, "metrics file is private to the user");

    fs::remove_dir_all(&home).ok();
}

#[test]
fn hook_metrics_opt_out_and_explicit_path_override() {
    let home = temp_home("hook-opt-out");
    let default_path = home.join(".tapas/metrics.jsonl");

    let opted_out = tapas_in_home(
        &["git", "status"],
        None,
        &home,
        &[("TAPAS_COMPACTION_METRICS", "0")],
    );
    assert!(opted_out.status.success());
    assert!(!default_path.exists(), "opt-out records nothing");

    let explicit = home.join("explicit.jsonl");
    let overridden = tapas_in_home(
        &["git", "status"],
        None,
        &home,
        &[
            ("TAPAS_COMPACTION_METRICS", "0"),
            (
                "TAPAS_COMPACTION_METRICS_PATH",
                explicit.to_str().expect("UTF-8"),
            ),
        ],
    );
    assert!(overridden.status.success());
    assert!(!default_path.exists(), "explicit path replaces the default");
    assert_eq!(metric_lines(&explicit).len(), 1);

    fs::remove_dir_all(&home).ok();
}

#[test]
fn hook_metrics_write_failure_never_alters_the_command() {
    // HOME is a regular file, so `~/.tapas/` cannot be created.
    let home = unique_metrics_path("home-is-a-file");
    fs::write(&home, b"").expect("create file HOME");

    let baseline = tapas_in_home(
        &["git", "log", "--oneline", "-n", "1"],
        Some("tapas"),
        &home,
        &[],
    );
    let failing = tapas_in_home(&["git", "log", "--oneline", "-n", "1"], None, &home, &[]);

    assert_eq!(failing.status.code(), baseline.status.code());
    assert_eq!(failing.stdout, baseline.stdout, "stdout must not change");
    assert_eq!(failing.stderr, baseline.stderr, "stderr must not change");

    fs::remove_file(&home).ok();
}

#[test]
fn compaction_metrics_report_byte_deltas_and_change_flag() {
    let path = unique_metrics_path("deltas");
    let path_text = path.to_str().expect("UTF-8 metrics path");

    let compacted = tapas_with_stdin(
        &["git", "status"],
        b"",
        &[("TAPAS_COMPACTION_METRICS_PATH", path_text)],
    );
    assert!(compacted.status.success());

    let passthrough = tapas_with_stdin(
        &["--raw", "git", "status"],
        b"",
        &[("TAPAS_COMPACTION_METRICS_PATH", path_text)],
    );
    assert!(passthrough.status.success());

    let lines = metric_lines(&path);
    assert_eq!(lines.len(), 2, "both runs append: {lines:?}");

    let filtered = &lines[0];
    assert_eq!(metric_field(filtered, "command"), "git");
    assert_eq!(metric_field(filtered, "filter_name"), "git");
    assert_eq!(metric_field(filtered, "changed"), "true");
    assert_eq!(metric_field(filtered, "capture_complete"), "true");
    let raw_bytes: usize = metric_field(filtered, "raw_bytes")
        .parse()
        .expect("raw_bytes");
    let displayed: usize = metric_field(filtered, "displayed_bytes")
        .parse()
        .expect("displayed_bytes");
    assert!(
        displayed < raw_bytes,
        "filtered run must shrink: {filtered:?}"
    );

    let raw = &lines[1];
    assert_eq!(metric_field(raw, "command"), "git");
    assert_eq!(metric_field(raw, "filter_name"), "passthrough");
    assert_eq!(
        metric_field(raw, "changed"),
        "false",
        "raw is not compaction"
    );
    assert_eq!(
        metric_field(raw, "displayed_bytes"),
        metric_field(raw, "raw_bytes"),
        "raw mode is byte-exact: {raw:?}"
    );

    fs::remove_file(&path).ok();
}

#[test]
fn compaction_metrics_append_concurrent_runs_without_interleaving() {
    let path = unique_metrics_path("concurrent");
    let path_text = path.to_str().expect("UTF-8 metrics path").to_owned();

    let mut children = Vec::new();
    for _ in 0..8 {
        let child = Command::new(env!("CARGO_BIN_EXE_tapas"))
            .args(["git", "status"])
            .env_clear()
            .envs([("TAPAS_COMPACTION_METRICS_PATH", path_text.as_str())])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn concurrent tapas");
        children.push(child);
    }
    for mut child in children {
        assert!(child.wait().expect("wait for concurrent tapas").success());
    }

    let lines = metric_lines(&path);
    assert_eq!(lines.len(), 8, "every run appends exactly one line");
    for line in &lines {
        assert_eq!(metric_field(line, "command"), "git");
        assert!(
            line.starts_with('{') && line.ends_with('}'),
            "no interleaving"
        );
    }

    fs::remove_file(&path).ok();
}

#[test]
fn compaction_metrics_never_change_command_behavior() {
    let path = unique_metrics_path("behavior");
    let path_text = path.to_str().expect("UTF-8 metrics path");

    // Use a command with stable output: `git status` text changes with the
    // working tree, which would make this assertion flaky.
    let baseline = tapas(&["git", "log", "--oneline", "-n", "1"]);
    let recorded = tapas_with_stdin(
        &["git", "log", "--oneline", "-n", "1"],
        b"",
        &[("TAPAS_COMPACTION_METRICS_PATH", path_text)],
    );

    assert_eq!(recorded.status.code(), baseline.status.code());
    assert_eq!(recorded.stdout, baseline.stdout, "stdout must not change");
    assert_eq!(recorded.stderr, baseline.stderr, "stderr must not change");

    fs::remove_file(&path).ok();
}

#[test]
fn compaction_metrics_failure_to_open_is_silent() {
    // A directory cannot be opened for append; telemetry must stay quiet and
    // the wrapped command must still succeed.
    let dir_text = std::env::temp_dir();
    let dir_text = dir_text.to_str().expect("UTF-8 temp dir");

    let output = tapas_with_stdin(
        &["git", "status"],
        b"",
        &[("TAPAS_COMPACTION_METRICS_PATH", dir_text)],
    );

    assert!(output.status.success(), "command must still succeed");
    assert!(output.stderr.is_empty(), "no telemetry complaints");
}

#[test]
fn commands_that_cannot_start_exit_like_a_shell() {
    for mode in [&[][..], &["--raw"][..], &["--explain"][..]] {
        let mut args = mode.to_vec();
        args.push("tapas-test-no-such-command");
        let missing = tapas(&args);
        assert_eq!(missing.status.code(), Some(127), "{args:?}");
        assert_eq!(
            String::from_utf8_lossy(&missing.stderr),
            "tapas: tapas-test-no-such-command: command not found\n",
            "{args:?}"
        );
    }

    let home = temp_home("not-executable");
    let script = home.join("not-executable.sh");
    fs::write(&script, "#!/bin/sh\necho hi\n").expect("write script");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o644)).expect("chmod script");
    let script = script.to_str().expect("utf-8 temp path");
    for mode in [&[][..], &["--raw"][..]] {
        let mut args = mode.to_vec();
        args.push(script);
        let denied = tapas(&args);
        assert_eq!(denied.status.code(), Some(126), "{args:?}");
        assert!(
            String::from_utf8_lossy(&denied.stderr).ends_with(": permission denied\n"),
            "{args:?}: {}",
            String::from_utf8_lossy(&denied.stderr)
        );
    }
    let _ = fs::remove_dir_all(home);
}

#[test]
fn raw_mode_shows_a_prompt_without_a_newline_before_the_command_exits() {
    use std::io::Read;
    use std::time::{Duration, Instant};

    let mut child = Command::new(env!("CARGO_BIN_EXE_tapas"))
        .args(["--raw", "sh", "-c", "printf 'Continue? '; sleep 3"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn tapas");
    let mut stdout = child.stdout.take().expect("stdout pipe");
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buffer = [0_u8; 64];
        let read = stdout.read(&mut buffer).unwrap_or(0);
        let _ = sender.send((buffer[..read].to_vec(), Instant::now()));
    });
    let started = Instant::now();
    let (prompt, seen_at) = receiver
        .recv_timeout(Duration::from_secs(10))
        .expect("tapas output");
    child.wait().expect("wait for tapas");
    assert_eq!(prompt, b"Continue? ");
    assert!(
        seen_at.duration_since(started) < Duration::from_secs(2),
        "the prompt was held until the command exited"
    );
}

#[test]
fn a_reader_that_stops_early_ends_tapas_quietly_like_sigpipe() {
    use std::io::{BufRead, BufReader, Read};

    for mode in [&["--raw"][..], &[][..]] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_tapas"))
            .args(mode)
            .args(["sh", "-c", "while :; do echo line; done"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn tapas");
        let mut first = String::new();
        BufReader::new(child.stdout.take().expect("stdout pipe"))
            .read_line(&mut first)
            .expect("first line");
        assert_eq!(first, "line\n");
        let mut stderr = String::new();
        child
            .stderr
            .take()
            .expect("stderr pipe")
            .read_to_string(&mut stderr)
            .expect("stderr");
        let status = child.wait().expect("wait for tapas");
        assert_eq!(stderr, "", "mode {mode:?}");
        assert_eq!(status.code(), Some(141), "mode {mode:?}");
    }
}

#[test]
fn ignored_hangups_stay_ignored_for_the_wrapped_command() {
    // `nohup` and `trap '' HUP` leave SIGHUP ignored, and an ignored signal
    // survives exec. The wrapped command must inherit that, not die on hangup.
    for tapas_options in ["", "--raw "] {
        let script =
            format!(r#"trap '' HUP; exec "$0" {tapas_options}sh -c 'kill -HUP $$; echo survived'"#);
        let output = Command::new("/bin/sh")
            .args(["-c", &script, env!("CARGO_BIN_EXE_tapas")])
            .output()
            .unwrap();

        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "survived\n",
            "options {tapas_options:?}, stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.status.code(), Some(0), "options {tapas_options:?}");
    }
}

fn metric(command: &str, raw: u64, shown: u64, changed: bool, evidence: &str) -> String {
    format!(
        "{{\"ts\":1,\"command\":\"{command}\",\"filter_name\":\"f\",\"evidence\":\"{evidence}\",\"raw_bytes\":{raw},\"displayed_bytes\":{shown},\"diagnostic_bytes\":0,\"lines_dropped\":0,\"changed\":{changed},\"exit_code\":0,\"capture_complete\":true,\"capture_overflowed\":false,\"hook\":true}}\n"
    )
}

#[test]
fn stats_offsets_expansions_in_text_but_preserves_gross_json_savings() {
    let home = temp_home("stats-net");
    let path = home.join("metrics");
    let env = [("TAPAS_COMPACTION_METRICS_PATH", path.to_str().unwrap())];
    fs::write(
        &path,
        metric("git", 100, 40, true, "fact_complete")
            + &metric("git", 20, 50, true, "fact_complete")
            + &metric("cargo", 80, 40, true, "fact_complete"),
    )
    .unwrap();
    let output = tapas_with_stdin(&["--stats"], b"", &env);
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        text.contains("200 raw -> 130 shown, 70 saved (35.0%)"),
        "{text}"
    );
    assert!(text.contains("~17 saved"), "{text}");
    assert!(
        text.find("\n  cargo ").unwrap() < text.find("\n  git ").unwrap(),
        "{text}"
    );
    assert!(text.contains("30 saved ( 25.0%)"), "{text}");

    let json = tapas_with_stdin(&["--stats", "--json"], b"", &env);
    let json = String::from_utf8(json.stdout).unwrap();
    assert!(
        json.contains(r#""saved_bytes":100,"estimated_saved_tokens":25"#),
        "{json}"
    );
    assert!(
        json.contains(r#""raw_bytes":120,"saved_bytes":60"#),
        "{json}"
    );

    fs::write(&path, metric("git", 0, 40, true, "fact_complete")).unwrap();
    let output = tapas_with_stdin(&["--stats"], b"", &env);
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("0 raw -> 40 shown, 40 added\n"), "{text}");
    assert!(text.contains("~10 added"), "{text}");
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn stats_uses_only_dated_runs_across_rotation_for_the_observed_window() {
    let home = temp_home("stats-window");
    let path = home.join("metrics");
    fs::write(home.join("metrics.1"), r#"{"ts":1709251200,"command":"git","raw_bytes":10,"displayed_bytes":2,"changed":true,"hook":true,"evidence":"potentially_lossy","exit_code":1}
{"ts":1}
"#).unwrap();
    fs::write(
        &path,
        r#"{"ts":1709251199,"command":"git","raw_bytes":2,"displayed_bytes":2}
{"command":"git","raw_bytes":3,"displayed_bytes":3}
{"ts":"bad","command":"git","raw_bytes":4,"displayed_bytes":4}
"#,
    )
    .unwrap();
    let env = [
        ("TAPAS_COMPACTION_METRICS_PATH", path.to_str().unwrap()),
        ("TZ", "EST5"),
    ];
    let output = tapas_with_stdin(&["--stats"], b"", &env);
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        text.contains("2024-02-29 23:59:59 to 2024-03-01 00:00:00 UTC (2 of 4 runs dated)"),
        "{text}"
    );
    assert!(text.contains("1 inferred hook"), "{text}");
    assert!(text.contains("Rotation can discard older runs"), "{text}");

    let json = tapas_with_stdin(&["--stats", "--json"], b"", &env);
    assert!(json.status.success());
    assert_eq!(
        String::from_utf8(json.stdout).unwrap(),
        concat!(
            r#"{"runs":4,"hook_runs":1,"changed_runs":1,"failed_runs":1,"lossy_capable_changed_runs":1,"raw_bytes":19,"displayed_bytes":11,"saved_bytes":8,"estimated_saved_tokens":2,"skipped_lines":1,"commands":[{"command":"git","runs":4,"changed_runs":1,"raw_bytes":19,"saved_bytes":8}]}"#,
            "\n"
        )
    );
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn stats_keeps_runs_with_unusable_timestamps_without_inventing_dates() {
    let home = temp_home("stats-undated");
    let path = home.join("metrics");
    fs::write(
        &path,
        r#"{"ts":0,"command":"ls","raw_bytes":5,"displayed_bytes":5}
{"ts":18446744073709551615,"command":"ls","raw_bytes":5,"displayed_bytes":5}
"#,
    )
    .unwrap();
    let output = tapas_with_stdin(
        &["--stats"],
        b"",
        &[("TAPAS_COMPACTION_METRICS_PATH", path.to_str().unwrap())],
    );
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("unknown (0 of 2 runs dated)"), "{text}");
    assert!(text.contains("10 raw -> 10 shown"), "{text}");
    let grouped = tapas_with_stdin(
        &["--stats", "--weekly"],
        b"",
        &[("TAPAS_COMPACTION_METRICS_PATH", path.to_str().unwrap())],
    );
    assert!(grouped.status.success());
    assert!(
        String::from_utf8(grouped.stdout)
            .unwrap()
            .contains("No dated runs available to group.")
    );
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn stats_reports_recorded_savings_from_the_live_and_rotated_files() {
    let home = temp_home("stats");
    fs::create_dir_all(home.join(".tapas")).expect("metrics directory");
    let live = home.join(".tapas/metrics.jsonl");
    let rotated = home.join(".tapas/metrics.jsonl.1");
    fs::write(
        &rotated,
        metric("cargo", 1000, 200, true, "fact_complete") + "garbage line\n",
    )
    .expect("rotated metrics");
    fs::write(
        &live,
        metric("git", 4000, 100, true, "potentially_lossy")
            + &metric("ls", 50, 50, false, "byte_exact"),
    )
    .expect("live metrics");
    let home_text = home.to_str().expect("UTF-8 home");

    let text = tapas_with_stdin(&["--stats"], b"", &[("HOME", home_text)]);
    assert!(text.status.success());
    let text = String::from_utf8(text.stdout).expect("UTF-8");
    assert!(text.contains("3 recorded, 2 changed the output"), "{text}");
    assert!(
        text.contains("5050 raw -> 350 shown, 4700 saved (93.1%)"),
        "{text}"
    );
    assert!(text.contains("~1175 saved (estimate: bytes / 4)"), "{text}");
    assert!(
        text.contains("1 changed runs used a filter that may omit facts"),
        "{text}"
    );
    assert!(text.contains("1 unreadable lines were skipped."), "{text}");
    let git = text.find("\n  git ").expect("git row");
    let cargo = text.find("\n  cargo ").expect("cargo row");
    assert!(git < cargo, "ranked by bytes saved: {text}");
    assert!(!text.contains("\n  ls "), "no savings, no row: {text}");

    let json = tapas_with_stdin(&["--stats", "--json"], b"", &[("HOME", home_text)]);
    assert!(json.status.success());
    let json = String::from_utf8(json.stdout).expect("UTF-8");
    for expected in [
        "\"runs\":3,",
        "\"changed_runs\":2,",
        "\"saved_bytes\":4700,",
        "\"estimated_saved_tokens\":1175,",
        "\"skipped_lines\":1,",
        "{\"command\":\"git\",\"runs\":1,\"changed_runs\":1,\"raw_bytes\":4000,\"saved_bytes\":3900}",
    ] {
        assert!(json.contains(expected), "{expected}: {json}");
    }

    let explicit = home.join("elsewhere.jsonl");
    fs::write(&explicit, metric("npm", 100, 10, true, "fact_complete")).expect("explicit");
    let overridden = tapas_with_stdin(
        &["--stats"],
        b"",
        &[
            ("HOME", home_text),
            (
                "TAPAS_COMPACTION_METRICS_PATH",
                explicit.to_str().expect("UTF-8"),
            ),
        ],
    );
    let overridden = String::from_utf8(overridden.stdout).expect("UTF-8");
    assert!(overridden.contains("1 recorded"), "{overridden}");
    assert!(overridden.contains("\n  npm "), "{overridden}");

    fs::remove_dir_all(&home).ok();
}

#[test]
fn stats_without_recorded_runs_explains_how_recording_works_and_bad_arguments_fail() {
    let home = temp_home("stats-empty");
    let home_text = home.to_str().expect("UTF-8 home");
    let empty = tapas_with_stdin(&["--stats"], b"", &[("HOME", home_text)]);
    assert!(empty.status.success());
    let empty = String::from_utf8(empty.stdout).expect("UTF-8");
    assert!(
        empty.starts_with("No Tapas runs have been recorded yet."),
        "{empty}"
    );
    assert!(empty.contains("TAPAS_COMPACTION_METRICS_PATH"), "{empty}");

    let no_home = tapas_with_stdin(&["--stats", "--json"], b"", &[]);
    assert!(no_home.status.success());
    assert!(
        String::from_utf8(no_home.stdout)
            .expect("UTF-8")
            .starts_with("{\"runs\":0,")
    );

    for args in [
        &["--stats", "--bogus"][..],
        &["--stats", "--weekly", "--daily"],
        &["--stats", "--by-filter", "--daily"],
        &["--stats", "--weekly", "--by-filter"],
        &["--stats", "--by-filter", "--monthly", "--json"],
        &["--stats", "--by-filter", "--by-filter"],
        &["--stats", "--csv", "--json"],
        &["--stats", "--json", "extra"][..],
    ] {
        let output = tapas_with_stdin(args, b"", &[("HOME", home_text)]);
        assert_eq!(output.status.code(), Some(2), "args: {args:?}");
        assert!(output.stdout.is_empty(), "args: {args:?}");
        let error = String::from_utf8(output.stderr).expect("UTF-8");
        assert!(
            error.starts_with("tapas: invalid --stats option"),
            "{error}"
        );
    }
    fs::remove_dir_all(&home).ok();
}

#[test]
fn stats_date_range_includes_both_utc_boundaries_across_rotation() {
    let home = temp_home("stats-range");
    let path = home.join("metrics");
    fs::write(
        home.join("metrics.1"),
        r#"{"ts":1709164799,"command":"before","raw_bytes":40,"displayed_bytes":1}
{"ts":1709164800,"command":"first","raw_bytes":10,"displayed_bytes":2}
"#,
    )
    .unwrap();
    fs::write(
        &path,
        r#"{"ts":1709251199,"command":"last","raw_bytes":20,"displayed_bytes":4}
{"ts":1709251200,"command":"after","raw_bytes":80,"displayed_bytes":1}
{"command":"undated","raw_bytes":50,"displayed_bytes":1}
broken
"#,
    )
    .unwrap();
    let env = [
        ("TAPAS_COMPACTION_METRICS_PATH", path.to_str().unwrap()),
        ("TZ", "EST5"),
    ];
    let args = ["--stats", "--since", "2024-02-29", "--until", "2024-02-29"];
    let result = tapas_with_stdin(&args, b"", &env);
    assert!(result.status.success(), "{:?}", result.stderr);
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(text.contains("30 raw -> 6 shown, 24 saved"), "{text}");
    assert!(text.contains("Undated runs excluded: 1"), "{text}");
    let result = tapas_with_stdin(
        &[
            "--stats",
            "--until",
            "2024-02-29",
            "--json",
            "--since",
            "2024-02-29",
        ],
        b"",
        &env,
    );
    assert!(result.status.success());
    let json = String::from_utf8(result.stdout).unwrap();
    for field in [
        r#""runs":2,"#,
        r#""raw_bytes":30,"displayed_bytes":6"#,
        r#""excluded_undated":1"#,
        r#""skipped_lines":1"#,
        r#""command":"first""#,
        r#""command":"last""#,
    ] {
        assert!(json.contains(field), "{field}: {json}");
    }
    let empty = tapas_with_stdin(&["--stats", "--since", "2024-03-02"], b"", &env);
    let text = String::from_utf8(empty.stdout).unwrap();
    assert!(text.contains("No retained runs match"), "{text}");
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn stats_rejects_invalid_or_reversed_dates_instead_of_reporting_other_days() {
    for flags in [
        &["--since", "2023-02-29"][..],
        &["--until", "2024-04-31"],
        &["--since", "2024-2-29"],
        &["--until"],
        &["--since", "2024-03-01", "--until", "2024-02-29"],
        &["--until", "2024-03-01", "--until", "2024-03-02"],
    ] {
        let args = [&["--stats"][..], flags].concat();
        let result = tapas_with_stdin(&args, b"", &[]);
        assert_eq!(result.status.code(), Some(2), "{args:?}");
        assert!(result.stdout.is_empty(), "{args:?}");
    }
}

#[test]
fn stats_periods_split_at_utc_midnight_and_monday_and_keep_expansion() {
    let home = temp_home("stats-periods");
    let path = home.join("metrics");
    // March starts on Friday. The Sunday and Monday straddle a UTC week.
    fs::write(
        home.join("metrics.1"),
        r#"{"ts":1709251199,"command":"git","raw_bytes":40,"displayed_bytes":20}
{"ts":1709510400,"command":"ls","raw_bytes":4,"displayed_bytes":9}
"#,
    )
    .unwrap();
    fs::write(
        &path,
        r#"{"ts":1709251200,"command":"ls","raw_bytes":12,"displayed_bytes":2}
{"ts":1709510399,"command":"git","raw_bytes":10,"displayed_bytes":10}
{"command":"git","raw_bytes":60,"displayed_bytes":1}
"#,
    )
    .unwrap();
    let env = [
        ("TAPAS_COMPACTION_METRICS_PATH", path.to_str().unwrap()),
        ("TZ", "EST5"),
    ];
    let report = |flags: &[&str]| {
        let result = tapas_with_stdin(flags, b"", &env);
        assert!(result.status.success(), "{flags:?}");
        String::from_utf8(result.stdout).unwrap()
    };
    let daily = report(&["--stats", "--daily", "--since", "2024-03-01"]);
    let rows: Vec<_> = daily
        .lines()
        .filter(|line| line.starts_with("2024-"))
        .map(|line| line.split_whitespace().collect::<Vec<_>>())
        .collect();
    assert_eq!(
        rows,
        [
            ["2024-03-01", "1", "12", "2", "10"],
            ["2024-03-03", "1", "10", "10", "0"],
            ["2024-03-04", "1", "4", "9", "-5"]
        ]
    );
    let weekly = report(&["--stats", "--weekly", "--json"]);
    assert!(weekly.contains(r#""periods":[{"start":"2024-02-26","runs":3,"raw_bytes":62,"displayed_bytes":32,"net_bytes":30},{"start":"2024-03-04","runs":1,"raw_bytes":4,"displayed_bytes":9,"net_bytes":-5}]"#),"{weekly}");
    assert!(weekly.starts_with(r#"{"runs":4,"#), "{weekly}");
    assert!(weekly.contains(r#""excluded_undated":1"#));
    let monthly = report(&["--stats", "--json", "--monthly"]);
    assert!(
        monthly.contains(
            r#"{"start":"2024-03-01","runs":3,"raw_bytes":26,"displayed_bytes":21,"net_bytes":5}"#
        ),
        "{monthly}"
    );
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn stats_csv_quotes_command_names_and_reports_signed_totals_by_period() {
    let home = temp_home("stats-csv");
    let path = home.join("metrics");
    fs::write(
        home.join("metrics.1"),
        r#"{"ts":1709251200,"command":"git","raw_bytes":10,"displayed_bytes":4}
"#,
    )
    .unwrap();
    fs::write(
        &path,
        r#"{"ts":1709251300,"command":" =SUM(1,2)\"","raw_bytes":4,"displayed_bytes":12}
{"ts":1709251400,"command":"git","raw_bytes":2,"displayed_bytes":2}
"#,
    )
    .unwrap();
    let env = [("TAPAS_COMPACTION_METRICS_PATH", path.to_str().unwrap())];
    let commands = tapas_with_stdin(&["--stats", "--csv"], b"", &env);
    assert!(commands.status.success());
    assert_eq!(
        String::from_utf8(commands.stdout).unwrap(),
        concat!(
            "command,runs,raw_bytes,displayed_bytes,net_bytes\r\n",
            "\"' =SUM(1,2)\"\"\",1,4,12,-8\r\n",
            "\"git\",2,12,6,6\r\n"
        )
    );
    let periods = tapas_with_stdin(&["--stats", "--monthly", "--csv"], b"", &env);
    assert!(periods.status.success());
    assert_eq!(
        periods.stdout,
        b"start_utc,runs,raw_bytes,displayed_bytes,net_bytes\r\n\"2024-03-01\",3,16,18,-2\r\n"
    );
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn stats_by_filter_ranks_net_savings_across_commands_and_rotation() {
    let home = temp_home("stats-filters");
    let path = home.join("metrics");
    let env = [("TAPAS_COMPACTION_METRICS_PATH", path.to_str().unwrap())];
    fs::write(home.join("metrics.1"), r#"{"ts":1,"command":"cargo","filter_name":"build","raw_bytes":100,"displayed_bytes":40,"changed":true}
{"ts":86400,"command":"git","filter_name":"git","raw_bytes":999,"displayed_bytes":0}
"#).unwrap();
    fs::write(&path, r#"{"ts":2,"command":"make","filter_name":"build","raw_bytes":20,"displayed_bytes":50,"changed":true}
{"ts":3,"command":"cargo","filter_name":"test-tools","raw_bytes":80,"displayed_bytes":40,"changed":true}
{"ts":4,"command":"cargo","raw_bytes":101,"displayed_bytes":1}
{"ts":5,"command":"git","filter_name":"\u001b[31m","raw_bytes":1,"displayed_bytes":2}
"#).unwrap();
    let report = |flags: &[&str]| {
        let args = [
            &["--stats", "--by-filter", "--until", "1970-01-01"][..],
            flags,
        ]
        .concat();
        let output = tapas_with_stdin(&args, b"", &env);
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let text = report(&[]);
    assert!(text.contains("Top filters by bytes saved"), "{text}");
    assert!(
        text.find("  test-tools ").unwrap() < text.find("  build ").unwrap(),
        "{text}"
    );
    assert!(text.contains("Runs with unknown filter: 2"), "{text}");
    assert!(!text.contains("<unknown>"), "{text}");
    let json = report(&["--json"]);
    assert!(json.contains(r#""filters":[{"filter_name":"test-tools","runs":1,"changed_runs":1,"raw_bytes":80,"net_bytes":40},{"filter_name":"build","runs":2,"changed_runs":2,"raw_bytes":120,"net_bytes":30}],"unknown_filter_runs":2"#),"{json}");
    assert_eq!(
        report(&["--csv"]),
        concat!(
            "filter_name,runs,raw_bytes,displayed_bytes,net_bytes\r\n",
            "\"<unknown>\",2,102,3,99\r\n",
            "\"build\",2,120,90,30\r\n",
            "\"test-tools\",1,80,40,40\r\n",
        )
    );
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn stats_csv_splits_periods_by_filter_across_rotation() {
    let home = temp_home("stats-trends");
    let path = home.join("metrics");
    let env = [("TAPAS_COMPACTION_METRICS_PATH", path.to_str().unwrap())];
    fs::write(home.join("metrics.1"), r#"{"ts":86399,"command":"cargo","filter_name":"stream:logs","raw_bytes":100,"displayed_bytes":40}
{"ts":86400,"command":"git","filter_name":"stream:logs","raw_bytes":4,"displayed_bytes":7}
"#).unwrap();
    fs::write(
        &path,
        r#"{"ts":1,"command":"make","filter_name":"stream:logs","raw_bytes":20,"displayed_bytes":50}
{"ts":2,"command":"git","filter_name":"-x","raw_bytes":5,"displayed_bytes":5}
{"ts":3,"command":"git","raw_bytes":4,"displayed_bytes":2}
{"command":"git","raw_bytes":999,"displayed_bytes":1}
"#,
    )
    .unwrap();
    let daily = tapas_with_stdin(&["--stats", "--by-filter", "--daily", "--csv"], b"", &env);
    assert!(daily.status.success(), "{daily:?}");
    assert_eq!(
        String::from_utf8(daily.stdout).unwrap(),
        concat!(
            "start_utc,filter_name,runs,raw_bytes,displayed_bytes,net_bytes\r\n",
            "\"1970-01-01\",\"'-x\",1,5,5,0\r\n",
            "\"1970-01-01\",\"<unknown>\",1,4,2,2\r\n",
            "\"1970-01-01\",\"stream:logs\",2,120,90,30\r\n",
            "\"1970-01-02\",\"stream:logs\",1,4,7,-3\r\n",
        )
    );
    assert_eq!(
        daily.stderr,
        b"Undated runs excluded: 1. Unreadable lines: 0.\n"
    );
    let empty = tapas_with_stdin(
        &[
            "--stats",
            "--csv",
            "--weekly",
            "--by-filter",
            "--since",
            "1970-01-03",
        ],
        b"",
        &env,
    );
    assert!(empty.status.success(), "{empty:?}");
    assert_eq!(
        empty.stdout,
        b"start_utc,filter_name,runs,raw_bytes,displayed_bytes,net_bytes\r\n"
    );
    fs::remove_dir_all(home).unwrap();
}
