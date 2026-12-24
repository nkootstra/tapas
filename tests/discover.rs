//! `tapas --discover` over synthetic agent histories in temporary homes.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};

use tapas::json::{self, Value};

struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "tapas-discover-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn write(&self, relative: &str, lines: &[String]) -> PathBuf {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, lines.join("\n") + "\n").unwrap();
        path
    }

    fn run(&self, args: &[&str], env: &[(&str, &Path)]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_tapas"))
            .arg("--discover")
            .args(args)
            .env_clear()
            .env("HOME", &self.0)
            .env("PATH", "/usr/bin:/bin")
            .envs(env.iter().copied())
            .output()
            .unwrap()
    }

    fn json(&self, args: &[&str], env: &[(&str, &Path)]) -> Value {
        let args = [args, &["--json"]].concat();
        let output = self.run(&args, env);
        assert!(output.status.success(), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        json::parse(output.stdout.trim_ascii_end()).expect("JSON report")
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn quoted(text: &str) -> String {
    let mut out = Vec::new();
    json::write_string(text.as_bytes(), &mut out);
    String::from_utf8(out).unwrap()
}

/// A Claude Code shell call and its result, `bytes` of output long.
fn claude(id: &str, command: &str, bytes: usize) -> [String; 2] {
    claude_call(id, &format!("\"command\":{}", quoted(command)), bytes)
}

fn claude_call(id: &str, input: &str, bytes: usize) -> [String; 2] {
    let output = "x".repeat(bytes);
    [
        format!(
            r#"{{"type":"assistant","timestamp":"2026-03-02T10:00:00.000Z","cwd":"/nowhere/secret-project","message":{{"content":[{{"type":"tool_use","id":"{id}","name":"Bash","input":{{{input}}}}}]}}}}"#
        ),
        format!(
            r#"{{"type":"user","timestamp":"2026-03-02T10:00:01.000Z","message":{{"content":[{{"type":"tool_result","tool_use_id":"{id}","content":"{output}"}}]}}}}"#
        ),
    ]
}

/// A Codex shell call and its result.
fn codex(id: &str, command: &str, bytes: usize) -> [String; 2] {
    let arguments = quoted(&format!("{{\"cmd\":{}}}", quoted(command)));
    let output = "y".repeat(bytes);
    [
        format!(
            r#"{{"timestamp":"2026-03-05T10:00:00.000Z","type":"response_item","payload":{{"type":"function_call","name":"exec_command","arguments":{arguments},"call_id":"{id}"}}}}"#
        ),
        format!(
            r#"{{"timestamp":"2026-03-05T10:00:01.000Z","type":"response_item","payload":{{"type":"function_call_output","call_id":"{id}","output":"{output}"}}}}"#
        ),
    ]
}

fn number(value: &Value, key: &str) -> u64 {
    match &value[key] {
        Value::Number(digits) => std::str::from_utf8(digits).unwrap().parse().unwrap(),
        other => panic!("{key} is not a number: {other:?}"),
    }
}

/// (program, calls, bytes, hook calls, hook bytes, via tapas)
fn rows(report: &Value) -> Vec<(String, u64, u64, u64, u64, u64)> {
    report["programs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["program"].as_str().unwrap().to_owned(),
                number(row, "calls"),
                number(row, "output_bytes"),
                number(row, "hook_wraps_calls"),
                number(row, "hook_wraps_bytes"),
                number(row, "via_tapas_calls"),
            )
        })
        .collect()
}

fn row(name: &str, numbers: [u64; 5]) -> (String, u64, u64, u64, u64, u64) {
    let [calls, bytes, hook_calls, hook_bytes, via] = numbers;
    (name.to_owned(), calls, bytes, hook_calls, hook_bytes, via)
}

#[test]
fn ranks_programs_by_measured_output_from_both_histories_without_leaking() {
    let home = Home::new();
    let lines = [
        claude("a", "cargo test --features hush", 500),
        claude("b", "cd /nowhere/secret-project && cargo build", 300),
        claude("c", "git status && ls /nowhere/secret-dir", 40),
        claude("d", "/opt/me/deploy-acme.sh --token hush", 900),
        claude("e", "tapas git diff", 70),
        // A heredoc cannot be split, which must not leave the call under `cd`.
        claude(
            "f",
            "# hush\ncd /nowhere && sed -n 1,5p <<EOF\nsecret\nEOF",
            20,
        ),
    ]
    .concat();
    home.write(".claude/projects/secret-project/one.jsonl", &lines);
    home.write(
        ".codex/sessions/2026/03/05/rollout.jsonl",
        &[codex("g", "git log", 100), codex("h", "cargo test", 60)].concat(),
    );

    let report = home.json(&[], &[]);
    assert_eq!(
        rows(&report),
        [
            row("other", [1, 900, 0, 0, 0]),
            // Codex leaves commands that run project code unwrapped.
            row("cargo", [3, 860, 2, 800, 0]),
            // A list counts under its first program, `cd` and the like aside.
            row("git", [3, 210, 2, 140, 1]),
            row("sed", [1, 20, 0, 0, 0]),
        ]
    );
    assert_eq!(number(&report, "calls"), 8);
    assert_eq!(number(&report, "output_bytes"), 1990);
    let programs = report["programs"].as_array().unwrap();
    assert!(programs[1]["supported"] == true && programs[3]["supported"] == false);

    let text = home.run(&[], &[]);
    assert!(text.status.success() && text.stderr.is_empty(), "{text:?}");
    let text = String::from_utf8(text.stdout).unwrap();
    let order: Vec<_> = text
        .lines()
        .filter_map(|line| line.split(':').next())
        .filter(|name| ["other", "cargo", "git", "sed"].contains(name))
        .collect();
    assert_eq!(order, ["other", "cargo", "git", "sed"]);
    assert!(text.contains("OpenCode"), "{text}");
    for private in ["hush", "secret", "acme", "/nowhere", "xxx", "yyy"] {
        assert!(!text.contains(private), "{private} in {text}");
        assert!(!format!("{report:?}").contains(private), "{private}");
    }
}

#[test]
fn names_a_list_or_pipeline_after_its_first_program_that_prints() {
    for (command, name) in [
        ("cd /x 2>&1 && git status", "git"),
        ("source env &>/dev/null; cargo test", "cargo"),
        ("echo hi | grep h", "grep"),
        ("echo 'one; two | three' \"four\\\"; five\"", "echo"),
        ("# don't; stop\ngit log", "git"),
        ("sleep 1 & git status", "sleep"),
        ("cd /x && ./private.sh | git apply", "other"),
    ] {
        let home = Home::new();
        home.write(".claude/projects/p/one.jsonl", &claude("a", command, 1));
        assert_eq!(rows(&home.json(&[], &[]))[0].0, name, "{command}");
    }
}

#[test]
fn asks_the_hook_about_permission_mode_and_background_calls() {
    let home = Home::new();
    let auto = r#"{"type":"permission-mode","permissionMode":"auto"}"#.to_owned();
    let mut lines = claude_call("a", r#""command":"ls","run_in_background":true"#, 10).to_vec();
    lines.push(auto);
    lines.extend(claude("b", "git push", 20));
    lines.extend(claude("c", "git status", 30));
    // The hook ignores events this long.
    let long = format!("git status; echo {}", "z".repeat(70_000));
    lines.extend(claude("d", &long, 40));
    home.write(".claude/projects/p/one.jsonl", &lines);

    assert_eq!(
        rows(&home.json(&[], &[])),
        [row("git", [3, 90, 1, 30, 0]), row("ls", [1, 10, 0, 0, 0])]
    );
}

#[test]
fn counts_resumed_history_once_and_honours_since_and_codex_home() {
    let home = Home::new();
    let early = claude("a", "git status", 10);
    home.write(".claude/projects/p/one.jsonl", &early);
    // A resumed session copies its earlier records into the new file.
    home.write(".claude/projects/p/two.jsonl", &early);
    // This copy ends before the result, which is in the other files.
    home.write(".claude/projects/p/three.jsonl", &early[..1]);
    let custom = home.0.join("elsewhere");
    let mut records = codex("b", "git log", 100).to_vec();
    records.push(r#"{"timestamp":"2026-03-01T10:00:00.000Z","type":"response_item","payload":{"type":"custom_tool_call","name":"exec","call_id":"s","input":"x"}}"#.to_owned());
    home.write("elsewhere/sessions/r.jsonl", &records);
    home.write("elsewhere/sessions/resumed.jsonl", &records);
    home.write(".codex/sessions/r.jsonl", &codex("c", "ls", 1000));
    let env = [("CODEX_HOME", custom.as_path())];

    let all = home.json(&[], &env);
    assert_eq!(rows(&all)[0].1, 2);
    assert_eq!(number(&all, "calls_without_output"), 0);
    assert_eq!(number(&all, "codex_scripts"), 1);
    let since = home.json(&["--since", "2026-03-03"], &env);
    assert_eq!(rows(&since), [row("git", [1, 100, 1, 100, 0])]);
    assert_eq!(number(&since, "codex_scripts"), 0);
    let moved = home.json(&[], &[("CLAUDE_CONFIG_DIR", custom.as_path())]);
    assert_eq!(rows(&moved), [row("ls", [1, 1000, 1, 1000, 0])]);
    assert_eq!(since["since"].as_str(), Some("2026-03-03"));
}

#[test]
fn survives_damaged_history_reports_what_it_skipped_and_writes_nothing() {
    let home = Home::new();
    let mut lines = claude("a", "git status", 10).to_vec();
    lines.push("{\"tool_use\" broken".to_owned());
    // Longer than the line limit: dropped, and reading carries on after it.
    lines.extend(claude("big", "git diff", 9 << 20));
    lines.extend(claude("b", "git log", 5));
    lines.push(claude("unanswered", "ls", 0)[0].clone());
    let path = home.write(".claude/projects/p/one.jsonl", &lines);
    // Truncated in the middle of a record.
    let mut bytes = fs::read(&path).unwrap();
    bytes.extend_from_slice(b"{\"type\":\"user\",\"message\":{\"content\":[{\"type\":\"tool_res");
    fs::write(&path, bytes).unwrap();
    let locked = home.write(".claude/projects/p/locked.jsonl", &claude("c", "ls", 7));
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    symlink(&path, home.0.join(".claude/projects/p/link.jsonl")).unwrap();
    symlink("..", home.0.join(".claude/projects/p/loop")).unwrap();
    let script = r#"{"type":"response_item","payload":{"type":"custom_tool_call","name":"exec","call_id":"s","input":"const c = 'ls';"}}"#;
    let script_output = r#"{"type":"response_item","payload":{"type":"custom_tool_call_output","call_id":"s","output":"z"}}"#;
    home.write(
        ".codex/sessions/r.jsonl",
        &[script.to_owned(), script_output.to_owned()],
    );
    let listing = || {
        let output = Command::new("/usr/bin/find").arg(&home.0).output().unwrap();
        output.stdout
    };
    let before = listing();

    let report = home.json(&[], &[]);
    assert_eq!(rows(&report), [row("git", [2, 15, 2, 15, 0])]);
    // The broken, truncated and oversized lines.
    assert_eq!(number(&report, "bad_lines"), 3);
    // The locked file and both links.
    assert_eq!(number(&report, "skipped_files"), 3);
    assert_eq!(number(&report, "codex_scripts"), 1);
    assert_eq!(number(&report, "calls_without_output"), 2);
    assert_eq!(listing(), before);
}

#[test]
fn bad_options_fail_without_echoing_them() {
    let home = Home::new();
    for args in [
        &["--since"][..],
        &["--since", "2026-02-30"],
        &["--hush"],
        &["--json", "--json"],
    ] {
        let output = home.run(args, &[]);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty());
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(
            !error.contains("hush") && error.contains("--discover"),
            "{error}"
        );
    }
    // No history at all is a normal, empty report.
    assert!(rows(&home.json(&[], &[])).is_empty());
}
