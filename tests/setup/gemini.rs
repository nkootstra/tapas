use std::fs;

use super::support::{TestHome, tapas, tapas_with_env};
use std::process::Command;

#[test]
fn gemini_setup_adds_its_hook_beside_existing_ones_and_unsetup_restores_the_file() {
    let home = TestHome::new();
    let settings = home.path(".gemini/settings.json");
    let original = br#"{"ui":{"theme":"dark"},"hooks":{"BeforeTool":[{"matcher":"write_file","hooks":[{"type":"command","command":"other-hook"}]}]}}"#;
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(&settings, original).unwrap();

    let setup = tapas(&home, &["--setup", "gemini"], b"");

    assert!(setup.status.success(), "{:?}", setup.stderr);
    let launcher = home.path(".tapas/bin/tapas-read");
    assert_eq!(
        fs::read_link(&launcher).unwrap(),
        std::path::Path::new(env!("CARGO_BIN_EXE_tapas"))
    );
    assert_eq!(
        fs::read_to_string(&settings).unwrap(),
        format!(
            r#"{{"ui":{{"theme":"dark"}},"hooks":{{"BeforeTool":[{{"matcher":"write_file","hooks":[{{"type":"command","command":"other-hook"}}]}},{{"matcher":"^run_shell_command$","hooks":[{{"type":"command","command":"'{}' --hook-eval gemini","timeout":10000}}]}}]}}}}"#,
            launcher.display()
        )
    );

    let repeated = tapas(&home, &["--setup", "gemini"], b"");
    assert_eq!(repeated.stdout, b"already installed\nok\n");

    let unsetup = tapas(&home, &["--unsetup", "gemini"], b"");
    assert!(unsetup.status.success(), "{:?}", unsetup.stderr);
    assert_eq!(fs::read(&settings).unwrap(), original);
    assert!(fs::symlink_metadata(&launcher).is_err(), "link was kept");
}

#[test]
fn gemini_setup_does_not_replace_a_file_that_is_not_its_link() {
    let home = TestHome::new();
    let launcher = home.path(".tapas/bin/tapas-read");
    fs::create_dir_all(launcher.parent().unwrap()).unwrap();
    fs::write(&launcher, b"mine").unwrap();

    let setup = tapas(&home, &["--setup", "gemini"], b"");

    assert!(!setup.status.success());
    assert_eq!(fs::read(&launcher).unwrap(), b"mine");
    assert!(!home.path(".gemini/settings.json").exists());
}

// Gemini reads project settings that contain comments, so a wrapper there runs
// beside the Tapas hook.
#[test]
fn gemini_setup_refuses_a_second_wrapper_in_commented_project_settings() {
    let home = TestHome::new();
    let project = home.path("project");
    fs::create_dir_all(project.join(".gemini")).unwrap();
    let setup = |settings: &str| {
        fs::write(project.join(".gemini/settings.json"), settings).unwrap();
        Command::new(env!("CARGO_BIN_EXE_tapas"))
            .args(["--setup", "gemini"])
            .env_clear()
            .env("HOME", &home.0)
            .current_dir(&project)
            .output()
            .unwrap()
    };
    let hook = r#"{"hooks":{"BeforeTool":[{"hooks":[{"type":"command","command":"smll hook"}]}]}}"#;

    for settings in [
        format!("// team settings\n{hook}\n"),
        format!(
            "/* https://x */ {}",
            hook.replace("\"command\":\"smll", "\"command\": // \"\n\"smll")
        ),
    ] {
        let refused = setup(&settings);
        assert_eq!(refused.status.code(), Some(1), "{settings}");
        assert!(
            refused
                .stderr
                .starts_with(b"Conflicting command-wrapper integration")
        );
        assert!(!home.path(".gemini/settings.json").exists());
    }

    for settings in [
        format!("// {hook}\n{{}}\n"),
        format!("/*\n{hook}\n*/\n{{}}"),
        "{} // \"command\": \"smll\"".to_owned(),
        r#"{"note":"\"/*", /* a */ "mcpServers":{"a":{"command":"smll"}}}"#.to_owned(),
    ] {
        let accepted = setup(&settings);
        assert!(
            accepted.status.success(),
            "{settings}: {:?}",
            accepted.stderr
        );
    }
}

#[test]
fn gemini_setup_that_fails_keeps_the_program_the_installed_hook_runs() {
    let home = TestHome::new();
    assert!(tapas(&home, &["--setup", "gemini"], b"").status.success());
    let launcher = home.path(".tapas/bin/tapas-read");
    let installed = home.path("installed-tapas");
    fs::copy(env!("CARGO_BIN_EXE_tapas"), &installed).unwrap();
    fs::remove_file(&launcher).unwrap();
    std::os::unix::fs::symlink(&installed, &launcher).unwrap();
    fs::write(home.path(".gemini/settings.json"), b"{").unwrap();

    let setup = tapas(&home, &["--setup", "gemini"], b"");

    assert!(!setup.status.success());
    assert_eq!(fs::read_link(&launcher).unwrap(), installed);
}

#[test]
fn gemini_setup_follows_a_moved_home_and_refuses_a_second_wrapper() {
    let home = TestHome::new();
    let moved = home.path("moved");
    let environment = [("GEMINI_CLI_HOME", moved.as_path())];
    let settings = home.path("moved/.gemini/settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    let conflicting = br#"{"hooks":{"BeforeTool":[{"matcher":"run_shell_command","hooks":[{"type":"command","command":"smll hook"}]}]}}"#;
    fs::write(&settings, conflicting).unwrap();

    let refused = tapas_with_env(&home, &["--setup", "gemini"], b"", &environment);

    assert_eq!(refused.status.code(), Some(1));
    assert!(
        refused
            .stderr
            .starts_with(b"Conflicting command-wrapper integration")
    );
    assert_eq!(fs::read(&settings).unwrap(), conflicting);

    fs::write(&settings, b"{}").unwrap();
    let setup = tapas_with_env(&home, &["--setup", "gemini"], b"", &environment);
    assert!(setup.status.success(), "{:?}", setup.stderr);
    assert!(
        fs::read_to_string(&settings)
            .unwrap()
            .contains("BeforeTool")
    );
    assert!(!home.path(".gemini").exists());
}
