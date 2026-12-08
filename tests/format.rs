use std::process::Command;

/// Fails the ordinary test run on unformatted code, so the mistake surfaces
/// before the CI format gate does.
#[test]
fn sources_are_rustfmt_clean() {
    let output = Command::new(env!("CARGO"))
        .args(["fmt", "--all", "--", "--check"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo fmt should run; rust-toolchain.toml pins the rustfmt component");
    assert!(
        output.status.success(),
        "run `cargo fmt --all`:\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
