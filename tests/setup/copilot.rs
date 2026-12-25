use std::fs;
use std::path::Path;

use super::support::{TestHome, tapas, tapas_with_env};

const STATUS: &str = "On branch main\\nYour branch is up to date with 'origin/main'.\\n\\nChanges not staged for commit:\\n  (use \\\"git add <file>...\\\" to update what will be committed)\\n  (use \\\"git restore <file>...\\\" to discard changes in working directory)\\n\\tmodified:   src/a.rs\\n\\nno changes added to commit (use \\\"git add\\\" and/or \\\"git commit -a\\\")";

fn hook(home: &TestHome, tool: &str, command: &str, output: &str) -> String {
    let event = format!(
        r#"{{"cwd":"/tmp","toolName":"{tool}","toolArgs":{{"command":"{command}"}},"toolResult":{{"resultType":"success","textResultForLlm":"{output}"}}}}"#
    );
    let metrics = home.path("metrics.jsonl");
    let result = tapas_with_env(
        home,
        &["--hook-eval", "copilot"],
        event.as_bytes(),
        &[("TAPAS_COMPACTION_METRICS_PATH", metrics.as_path())],
    );
    assert!(result.status.success());
    assert!(result.stderr.is_empty(), "{:?}", result.stderr);
    String::from_utf8(result.stdout).unwrap()
}

#[test]
fn copilot_hook_shortens_the_result_of_a_finished_command() {
    let home = TestHome::new();
    let done = "\\n<shellId: 0 completed with exit code 0>";

    for command in ["git status", "cd web && A=1; git status 2>&1"] {
        assert_eq!(
            hook(&home, "bash", command, &format!("{STATUS}{done}")),
            format!(
                "{{\"modifiedResult\":{{\"resultType\":\"success\",\"textResultForLlm\":\"# main =origin/main\\nM src/a.rs{done}\"}}}}\n"
            ),
            "{command}"
        );
    }
    let metrics = fs::read_to_string(home.path("metrics.jsonl")).unwrap();
    assert_eq!(metrics.matches(r#""command":"git""#).count(), 2);

    let hits = "src/a.rs:1:one\\nsrc/a.rs:2:two";
    assert!(
        hook(
            &home,
            "bash",
            "grep -rn o src | head -2",
            &format!("{hits}{done}")
        )
        .contains("src/a.rs:1:one\\n:2:two")
    );
}

#[test]
fn copilot_hook_leaves_results_it_cannot_attribute() {
    let home = TestHome::new();
    let done = "\\n<shellId: 0 completed with exit code 0>";
    for (tool, command, output) in [
        ("view", "git status", format!("{STATUS}{done}")),
        // The output or the exit code belongs to more than one command.
        (
            "bash",
            "echo hi; git status",
            format!("hi\\n{STATUS}{done}"),
        ),
        ("bash", "git status || true", format!("{STATUS}{done}")),
        ("bash", "git status | cat", format!("{STATUS}{done}")),
        ("bash", "git status --porcelain", format!("{STATUS}{done}")),
        // Still running, or already moved to a file by Copilot.
        ("bash", "git status", STATUS.to_owned()),
        (
            "bash",
            "git status",
            "<command started in background with shellId: 0>".to_owned(),
        ),
        (
            "bash",
            "git status",
            format!("Output too large to read at once (60 KB). Saved to: /tmp/x\\n{STATUS}{done}"),
        ),
        ("bash", "git status", done.to_owned()),
    ] {
        assert_eq!(
            hook(&home, tool, command, &output),
            "",
            "{command}: {output}"
        );
    }
}

/// Copilot reports stdout and stderr as one text, so a filter that expects
/// stderr apart could drop a message.
#[test]
fn copilot_hook_never_drops_a_message_from_stderr() {
    let home = TestHome::new();
    for (command, output, code) in [
        ("git status", format!("warning: unreadable index\\n{STATUS}"), 0),
        ("gh pr list", "Warning: results were truncated\\nShowing 1 of 1 open pull request in a/b\\n\\n#1  Title  branch  about 1 day ago".into(), 0),
        ("git checkout v1", "Note: switching to 'v1'.\\nHEAD is now at abc1234 x".into(), 0),
        ("git switch -c a", "warning: X\\nSwitched to a new branch 'a'".into(), 0),
        ("go test ./...", "ERROR database leaked\\nok  \\texample.com/a\\t0.1s".into(), 0),
        ("go test ./...", "connection refused; using sqlite\\nok  \\texample.com/a\\t0.1s".into(), 0),
        (
            "go test ./...",
            "DATABASE_URL absent\\n--- FAIL: TestA (0.00s)\\n    a_test.go:1: bad\\nFAIL\\nFAIL\\texample.com/a\\t0.1s".into(),
            1,
        ),
        (
            "cd /none; go test ./...",
            "bash: line 1: cd: /none: No such file or directory\\nok  \\texample.com/a\\t0.1s".into(),
            0,
        ),
    ] {
        let event = format!("{output}\\n<shellId: 0 completed with exit code {code}>");
        let result = hook(&home, "bash", command, &event);
        // Nothing back means that Copilot shows the original text.
        assert!(
            result.is_empty()
                || result.contains("warning: unreadable index")
                || result.contains("Warning: results were truncated"),
            "{command}: {result}"
        );
    }

    let passed = hook(
        &home,
        "bash",
        "go test ./...",
        "ok  \\texample.com/a\\t0.1s\\nok  \\texample.com/b\\t0.1s\\nok  \\texample.com/c\\t0.1s\\n<shellId: 0 completed with exit code 0>",
    );
    assert!(passed.contains("3 packages"), "{passed}");

    let failed = hook(
        &home,
        "bash",
        "cargo test",
        "DATABASE_URL absent\\n\\nrunning 2 tests\\ntest a ... ok\\ntest b ... FAILED\\n\\ntest result: FAILED. 1 passed; 1 failed; finished in 0.1s\\n<shellId: 0 completed with exit code 101>",
    );
    assert!(
        failed.contains("DATABASE_URL absent\\ntest b ... FAILED\\nres 1p 1f 0.1s"),
        "{failed}"
    );
}

#[test]
fn copilot_setup_uses_its_own_file_and_unsetup_removes_the_hook() {
    let home = TestHome::new();
    let config = home.path(".copilot/hooks/tapas.json");

    let setup = tapas(&home, &["--setup", "copilot"], b"");

    assert!(setup.status.success(), "{:?}", setup.stderr);
    assert_eq!(
        fs::read_to_string(&config).unwrap(),
        format!(
            "{{\"version\":1,\"hooks\":{{\"postToolUse\":[{{\"matcher\":\"bash\",\"hooks\":[{{\"type\":\"command\",\"command\":\"'{}' --hook-eval copilot\",\"timeout\":10}}]}}]}}}}\n",
            Path::new(env!("CARGO_BIN_EXE_tapas")).display()
        )
    );

    let unsetup = tapas(&home, &["--unsetup", "copilot"], b"");
    assert!(unsetup.status.success(), "{:?}", unsetup.stderr);
    assert!(!config.exists());
}
