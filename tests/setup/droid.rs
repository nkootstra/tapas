use std::fs;

use super::support::{TestHome, tapas};

#[test]
fn droid_setup_adds_its_hook_beside_existing_ones_and_unsetup_restores_the_file() {
    let home = TestHome::new();
    let hooks = home.path(".factory/hooks.json");
    let launcher = home.path(".tapas/bin/tapas-read");
    fs::create_dir_all(hooks.parent().unwrap()).unwrap();
    let entry = format!(
        r#"{{"matcher":"Execute","hooks":[{{"type":"command","command":"'{}' --hook-eval droid","timeout":10,"preserveRiskLevel":true}}]}}"#,
        launcher.display()
    );
    let other = r#"{"matcher":"Edit","hooks":[{"type":"command","command":"other-hook"}]}"#;

    for (original, expected) in [
        (None, format!("{{\"PreToolUse\":[{entry}]}}\n")),
        (
            Some(format!(r#"{{"Stop":[{other}]}}"#)),
            format!(r#"{{"Stop":[{other}],"PreToolUse":[{entry}]}}"#),
        ),
        (
            Some(format!(r#"{{"PreToolUse":[{other}]}}"#)),
            format!(r#"{{"PreToolUse":[{other},{entry}]}}"#),
        ),
    ] {
        if let Some(original) = &original {
            fs::write(&hooks, original).unwrap();
        }

        let setup = tapas(&home, &["--setup", "droid"], b"");
        assert!(setup.status.success(), "{:?}", setup.stderr);
        assert_eq!(fs::read_to_string(&hooks).unwrap(), expected);
        let repeated = tapas(&home, &["--setup", "droid"], b"");
        assert_eq!(repeated.stdout, b"already installed\nok\n");

        let unsetup = tapas(&home, &["--unsetup", "droid"], b"");
        assert!(unsetup.status.success(), "{:?}", unsetup.stderr);
        assert_eq!(fs::read_to_string(&hooks).ok(), original);
        assert!(fs::symlink_metadata(&launcher).is_err(), "link was kept");
    }
}

// Droid drops these hooks without a word when hooks.json has the same event.
#[test]
fn droid_setup_refuses_to_turn_off_hooks_in_another_file() {
    let entries = r#"{"PreToolUse":[{"hooks":[{"type":"command","command":"guard"}]}]}"#;
    for (file, content) in [
        ("hooks/hooks.json", entries.to_owned()),
        ("settings.json", format!(r#"{{"hooks":{entries}}}"#)),
        (
            "settings.json",
            format!("// mine\n{{\"hooks\":{entries}}}\n"),
        ),
    ] {
        let home = TestHome::new();
        let path = home.path(".factory").join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, &content).unwrap();

        let setup = tapas(&home, &["--setup", "droid"], b"");

        assert_eq!(setup.status.code(), Some(1), "{file}: {content}");
        assert!(String::from_utf8_lossy(&setup.stderr).contains("Open /hooks in Droid"));
        assert!(!home.path(".factory/hooks.json").exists());
        assert!(!home.path(".tapas/bin/tapas-read").exists());
    }

    // Other events and settings stay in effect.
    let home = TestHome::new();
    fs::create_dir_all(home.path(".factory")).unwrap();
    let settings = r#"{"model":"x","hooks":{"Stop":[]}}"#;
    fs::write(home.path(".factory/settings.json"), settings).unwrap();
    let setup = tapas(&home, &["--setup", "droid"], b"");
    assert!(setup.status.success(), "{:?}", setup.stderr);
}

// An empty list left behind would turn off the same event in settings.json.
#[test]
fn droid_unsetup_after_an_edit_leaves_no_empty_event() {
    for (original, edit, expected) in [
        (None, ("{", r#"{"Stop":[],"#), "{\"Stop\":[]}\n"),
        (
            Some(r#"{"Stop":[]}"#),
            ("[]", r#"[{"hooks":[]}]"#),
            r#"{"Stop":[{"hooks":[]}]}"#,
        ),
    ] {
        let home = TestHome::new();
        let hooks = home.path(".factory/hooks.json");
        if let Some(original) = original {
            fs::create_dir_all(hooks.parent().unwrap()).unwrap();
            fs::write(&hooks, original).unwrap();
        }
        assert!(tapas(&home, &["--setup", "droid"], b"").status.success());
        let installed = fs::read_to_string(&hooks).unwrap();
        let edited = installed.replacen(edit.0, edit.1, 1);
        assert_ne!(edited, installed);
        fs::write(&hooks, edited).unwrap();

        let unsetup = tapas(&home, &["--unsetup", "droid"], b"");

        assert!(unsetup.status.success(), "{:?}", unsetup.stderr);
        assert_eq!(fs::read_to_string(&hooks).unwrap(), expected);
    }
}
