#![cfg(unix)]

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TEMP_DIRECTORY: AtomicU64 = AtomicU64::new(0);

/// An isolated home, a fake `acme` command and a place for its rule file.
struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn new() -> Self {
        let sequence = NEXT_TEMP_DIRECTORY.fetch_add(1, Ordering::Relaxed);
        let tmp = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/rule-test-tmp");
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o700)).unwrap();
        let root = tmp.join(format!("{}-{sequence}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("home")).unwrap();
        std::fs::create_dir_all(root.join("project/.git")).unwrap();
        // `acme build` prints the files `out` and `err`, then exits with `code`.
        let command = root.join("acme");
        std::fs::write(
            &command,
            "#!/bin/sh\nd=${0%/*}\ncat \"$d/out\"\ncat \"$d/err\" >&2\nexit $(cat \"$d/code\")\n",
        )
        .unwrap();
        std::fs::set_permissions(&command, std::fs::Permissions::from_mode(0o700)).unwrap();
        Self { root }
    }

    fn produces(&self, stdout: &[u8], stderr: &[u8], code: i32) {
        std::fs::write(self.root.join("out"), stdout).unwrap();
        std::fs::write(self.root.join("err"), stderr).unwrap();
        std::fs::write(self.root.join("code"), code.to_string()).unwrap();
    }

    fn rules(&self, text: &str) -> String {
        let path = self.root.join("project/acme.rules");
        std::fs::write(&path, text).unwrap();
        path.to_str().unwrap().to_owned()
    }

    fn tapas(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_tapas"))
            .args(args)
            .env("HOME", self.root.join("home"))
            .current_dir(self.root.join("project"))
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let output = self.tapas(args);
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    }

    fn fails(&self, args: &[&str]) -> String {
        let output = self.tapas(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        String::from_utf8(output.stderr).unwrap()
    }

    fn trust_and_bind(&self, text: &str) {
        let path = self.rules(text);
        self.ok(&["--plugin", "trust", "acme", "--", &path]);
        self.ok(&["--plugin", "bind", "--user", "acme", "--", "acme"]);
    }

    fn run(&self) -> Output {
        let command = self.root.join("acme");
        self.tapas(&[command.to_str().unwrap(), "build"])
    }

    #[track_caller]
    fn assert_shows(&self, stdout: &[u8], stderr: &[u8], code: i32) {
        let output = self.run();
        assert_eq!(output.status.code(), Some(code));
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(stdout)
        );
        assert_eq!(output.stdout, stdout);
        assert_eq!(output.stderr, stderr);
    }

    fn hook(&self) -> String {
        let event = format!(
            r#"{{"tool_name":"Bash","cwd":"{}","tool_input":{{"command":"acme build"}}}}"#,
            self.root.join("project").display()
        );
        let mut child = Command::new(env!("CARGO_BIN_EXE_tapas"))
            .args(["--hook-eval", "claude"])
            .env("HOME", self.root.join("home"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(event.as_bytes())
            .unwrap();
        String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

const DROP_NOISE: &str = "version 1\ncommand acme build\ndrop noise*\n";

#[test]
fn check_runs_the_inline_tests_and_reports_the_one_that_fails() {
    let sandbox = Sandbox::new();
    // Each rule file proves one behaviour through its own inline test.
    let cases = [
        // keep, then drop, with literal, prefix, suffix and inner wildcards.
        "keep error*\nkeep *warning\nkeep a*b*c\nkeep done\ndrop *ignored*\ntest\n\
         < error: x\n< an error\n< late warning\n< a-b-c\n< a-c\n< done\n< done!\n< error: ignored here\n\
         > error: x\n> late warning\n> a-b-c\n> done\n> (tapas: omitted lines: 4)\n",
        "collapse\ntest\n< a\n< a\n< a\n< b\n< a\n> a\n> b\n> a\n> (tapas: omitted lines: 2)\n",
        "head 1\ntail 2\ntest\n< 1\n< 2\n< 3\n< 4\n< 5\n> 1\n> (tapas: omitted lines: 2)\n> 4\n> 5\n\
         test\n< 1\n< 2\n< 3\n> 1\n> 2\n> 3\n",
        // Progress that redraws one line goes, but not with an error after it.
        "drop get*\ntest\n< get 1%\rget 2%\n< \rget 1% \rget 2%\n< get 1%\rerror: x\n\
         > get 1%\rerror: x\n> (tapas: omitted lines: 2)\n",
        "tail 1\ntest\n< 1\n< 2\n> (tapas: omitted lines: 1)\n> 2\n",
        "head 1\ntest\n< 1\n<\n> 1\n> (tapas: omitted lines: 1)\n",
        "drop ok*\nempty all good\ntest\n< ok 1\n< ok 2\n> all good\n> (tapas: omitted lines: 2)\ntest\n> all good\n",
    ];
    for case in cases {
        let path = sandbox.rules(&format!("version 1\n# note\n\ncommand acme build\n{case}"));
        let report = sandbox.ok(&["--plugin", "check", "--", &path]);
        assert!(report.contains("tests passed"), "{report}");
    }

    let path = sandbox.rules("version 1\ncommand acme build\ndrop b\ntest\n< a\n< b\n> a\n");
    let error = sandbox.fails(&["--plugin", "check", "--", &path]);
    assert!(error.contains("line 4: test failed"), "{error}");
    assert!(error.contains("(tapas: omitted lines: 1)"), "{error}");
}

#[test]
fn invalid_rule_files_are_rejected_with_a_line_number_and_never_trusted() {
    let sandbox = Sandbox::new();
    for (text, line) in [
        ("command acme\n", 1),
        ("version 2\ncommand acme\n", 1),
        ("version 1\ncommand acme\nstrip x\n", 3),
        ("version 1\ncommand acme\nhead many\n", 3),
        ("version 1\ncommand acme\nhead 1\nhead 2\n", 4),
        ("version 1\ncommand acme\nkeep\n", 3),
        ("version 1\ncommand acme\ncollapse all\n", 3),
        ("version 1\ncommand acme\n< stray\n", 3),
        ("version 1\ndrop x\n", 2),
        ("version 1\ncommand /bin/acme\n", 2),
        ("", 1),
    ] {
        let path = sandbox.rules(text);
        let error = sandbox.fails(&["--plugin", "trust", "acme", "--", &path]);
        assert!(
            error.contains(&format!("line {line}:")),
            "{text:?}: {error}"
        );
    }
    let path = sandbox.rules("version 1\ncommand acme\ndrop a\ntest\n< a\n> a\n");
    sandbox.fails(&["--plugin", "trust", "acme", "--", &path]);
    assert_eq!(sandbox.ok(&["--plugin", "list"]), "");
}

#[test]
fn a_rule_applies_only_while_the_trusted_bytes_are_unchanged() {
    let sandbox = Sandbox::new();
    sandbox.produces(b"noise 1\nresult\nnoise 2\n", b"noise 3\nwarning\n", 0);
    let path = sandbox.rules(DROP_NOISE);
    let raw = (
        &b"noise 1\nresult\nnoise 2\n"[..],
        &b"noise 3\nwarning\n"[..],
    );

    sandbox.assert_shows(raw.0, raw.1, 0);
    sandbox.ok(&["--plugin", "trust", "acme", "--", &path]);
    sandbox.assert_shows(raw.0, raw.1, 0);
    assert_eq!(sandbox.hook(), "");
    sandbox.ok(&["--plugin", "bind", "--user", "acme", "--", "acme"]);

    let filtered = (
        &b"result\n(tapas: omitted lines: 2)\n"[..],
        &b"warning\n(tapas: omitted lines: 1)\n"[..],
    );
    sandbox.assert_shows(filtered.0, filtered.1, 0);
    assert!(sandbox.hook().contains("acme build"));

    sandbox.rules(&format!("{DROP_NOISE}drop result\n"));
    sandbox.assert_shows(raw.0, raw.1, 0);
    assert_eq!(sandbox.hook(), "");
    let report = sandbox.ok(&["--plugin", "resolve", "--", "acme", "build"]);
    assert_eq!(report, "integrity-mismatch\n");
    sandbox.fails(&["--plugin", "test", "acme"]);
    // Rule files cannot be switched to path trust.
    sandbox.fails(&["--plugin", "unpin", "acme"]);
    // Pinning the edited file runs its tests, as trusting it does.
    sandbox.rules(&format!("{DROP_NOISE}test\n< noise\n> noise\n"));
    sandbox.fails(&["--plugin", "pin", "acme"]);
    sandbox.assert_shows(raw.0, raw.1, 0);
    sandbox.rules(&format!("{DROP_NOISE}drop result\n"));

    sandbox.ok(&["--plugin", "trust", "acme", "--replace", "--", &path]);
    sandbox.assert_shows(b"(tapas: omitted lines: 3)\n", filtered.1, 0);
}

#[test]
fn failed_commands_pass_through_unless_the_rule_opts_in() {
    let sandbox = Sandbox::new();
    sandbox.trust_and_bind(&format!("{DROP_NOISE}empty nothing to report\n"));
    sandbox.produces(b"noise\nboom\n", b"noise\n", 3);
    sandbox.assert_shows(b"noise\nboom\n", b"noise\n", 3);

    let opted_in = sandbox.rules(&format!("{DROP_NOISE}empty all good\nfilter-failures\n"));
    sandbox.ok(&["--plugin", "trust", "acme", "--replace", "--", &opted_in]);
    sandbox.assert_shows(
        b"boom\n(tapas: omitted lines: 1)\n",
        b"(tapas: omitted lines: 1)\n",
        3,
    );
    // Filtering everything away would hide the failure, so it shows all of it.
    sandbox.produces(b"noise only\n\n", b"", 3);
    sandbox.assert_shows(b"noise only\n\n", b"", 3);
}

#[test]
fn output_that_is_not_utf8_passes_through_exactly() {
    let sandbox = Sandbox::new();
    sandbox.trust_and_bind(DROP_NOISE);
    sandbox.produces(b"noise\nbyte \xff\n", b"noise\n", 0);
    sandbox.assert_shows(b"noise\nbyte \xff\n", b"noise\n", 0);
}

#[test]
fn a_binding_wider_than_the_rule_command_filters_only_that_command() {
    let sandbox = Sandbox::new();
    sandbox.trust_and_bind("version 1\ncommand acme test\ndrop noise\n");
    sandbox.produces(b"noise\nresult\n", b"", 0);
    sandbox.assert_shows(b"noise\nresult\n", b"", 0);
    for (command, disposition) in [("build", "no-match\n"), ("test", "active\n")] {
        let report = sandbox.ok(&["--plugin", "resolve", "--", "acme", command]);
        assert_eq!(report, disposition);
    }
}

#[test]
fn a_project_rule_needs_the_project_to_be_approved() {
    let sandbox = Sandbox::new();
    sandbox.produces(b"noise\nresult\n", b"", 0);
    let path = sandbox.rules(DROP_NOISE);
    sandbox.ok(&["--plugin", "trust", "acme", "--", &path]);
    sandbox.ok(&["--plugin", "bind", "--project", "acme", "--", "acme"]);
    sandbox.assert_shows(b"noise\nresult\n", b"", 0);
    sandbox.ok(&["--plugin", "approve-project"]);
    sandbox.assert_shows(b"result\n(tapas: omitted lines: 1)\n", b"", 0);
}

#[test]
fn the_shipped_example_rule_passes_its_own_tests() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/examples/plugins/acme-build.rules"
    );
    let report = Sandbox::new().ok(&["--plugin", "check", "--", path]);
    assert!(report.contains("2 tests passed"), "{report}");
}
