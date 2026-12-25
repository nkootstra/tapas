use std::env;

fn main() {
    println!("cargo:rerun-if-env-changed=TAPAS_BUILD_LABEL");
    let label = env::var("TAPAS_BUILD_LABEL").unwrap_or_else(|_| {
        env::var("CARGO_PKG_VERSION").expect("Cargo always provides CARGO_PKG_VERSION")
    });
    assert!(
        !label.contains(['\n', '\r']),
        "TAPAS_BUILD_LABEL must be one line"
    );
    println!("cargo:rustc-env=TAPAS_BUILD_LABEL={label}");

    // Release builds abort on panic, so nothing reads the unwind tables. They
    // take about 7 KB of the compressed macOS binary. Tests do unwind.
    let is = |name, value| env::var(name).is_ok_and(|actual| actual == value);
    if is("CARGO_CFG_TARGET_OS", "macos") && is("PROFILE", "release") {
        println!("cargo:rustc-link-arg-bins=-Wl,-no_compact_unwind");
        // Only debuggers and profilers read this table of 3 KB.
        println!("cargo:rustc-link-arg-bins=-Wl,-no_function_starts");
    }
}
