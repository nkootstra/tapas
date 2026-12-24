use std::fs;

use super::support::{TestHome, tapas};

#[test]
fn cursor_setup_adds_its_hook_beside_existing_ones_and_unsetup_restores_the_file() {
    let home = TestHome::new();
    let hooks = home.path(".cursor/hooks.json");
    let launcher = home.path(".tapas/bin/tapas-read");
    fs::create_dir_all(hooks.parent().unwrap()).unwrap();
    let entry = format!(
        r#"{{"type":"command","command":"'{}' --hook-eval cursor","timeout":10,"matcher":"^Shell$"}}"#,
        launcher.display()
    );
    let other = r#"{"command":"./hooks/audit.sh"}"#;

    for (original, expected) in [
        (
            None,
            format!("{{\"version\":1,\"hooks\":{{\"preToolUse\":[{entry}]}}}}\n"),
        ),
        (
            Some("{}".into()),
            format!("{{\"version\":1,\"hooks\":{{\"preToolUse\":[{entry}]}}}}"),
        ),
        (
            Some(format!(
                r#"{{"version":1,"hooks":{{"preToolUse":[{other}]}}}}"#
            )),
            format!(r#"{{"version":1,"hooks":{{"preToolUse":[{other},{entry}]}}}}"#),
        ),
    ] {
        if let Some(original) = &original {
            fs::write(&hooks, original).unwrap();
        }

        let setup = tapas(&home, &["--setup", "cursor"], b"");
        assert!(setup.status.success(), "{:?}", setup.stderr);
        assert_eq!(fs::read_to_string(&hooks).unwrap(), expected);

        let unsetup = tapas(&home, &["--unsetup", "cursor"], b"");
        assert!(unsetup.status.success(), "{:?}", unsetup.stderr);
        assert_eq!(fs::read_to_string(&hooks).ok(), original);
        assert!(fs::symlink_metadata(&launcher).is_err(), "link was kept");
    }
}

#[test]
fn cursor_setup_refuses_hooks_it_did_not_install() {
    for (command, message) in [
        ("smll hook", "Conflicting command-wrapper integration"),
        (
            "/old/tapas --hook-eval cursor",
            "a Tapas-looking hook exists",
        ),
    ] {
        let home = TestHome::new();
        let hooks = home.path(".cursor/hooks.json");
        fs::create_dir_all(hooks.parent().unwrap()).unwrap();
        let original =
            format!(r#"{{"version":1,"hooks":{{"preToolUse":[{{"command":"{command}"}}]}}}}"#);
        fs::write(&hooks, &original).unwrap();

        let setup = tapas(&home, &["--setup", "cursor"], b"");

        assert_eq!(setup.status.code(), Some(1), "{command}");
        assert!(String::from_utf8_lossy(&setup.stderr).contains(message));
        assert_eq!(fs::read_to_string(&hooks).unwrap(), original);
    }
}
