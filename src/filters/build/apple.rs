use super::exact::strip_ansi;
use super::{append_line, contains_any, find_subslice, trim_ascii_end, trim_ascii_start};
use crate::filters::{is_newline, starts_with_any};
use std::collections::HashSet;

/// `swift build` and `swift test`, and any `xcodebuild` action that ends with a
/// `** BUILD SUCCEEDED **` line. `xcodebuild -list` and the like stay as they are.
pub(super) fn is_apple_build(argv: &[&[u8]], stdout: &[u8], stderr: &[u8]) -> bool {
    match super::command_basename(argv[0]) {
        b"swift" => matches!(argv.get(1), Some(&(b"build" | b"test"))),
        b"xcodebuild" => [stdout, stderr].into_iter().any(|input| {
            input
                .split(is_newline)
                .any(|line| line.starts_with(b"** ") && line.trim_ascii_end().ends_with(b" **"))
        }),
        _ => false,
    }
}

/// Shortens what Swift tools printed in a script.
pub(in crate::filters) fn compact_in_script(input: &[u8]) -> Option<Vec<u8>> {
    input
        .split(is_newline)
        .any(|line| {
            let text = line.trim_ascii();
            is_xcbeautify_noise(text)
                || is_swift_progress(text)
                    && contains_any(text, &[b"] Compiling ", b"] Emitting module "])
                || text.starts_with(b"Test Case '")
                || find_subslice(text, b".swift:").is_some()
                    && find_subslice(text, b": error: ").is_some()
        })
        .then(|| compact_apple_build(input))
}

/// Drops the steps a build ran, tests that passed and the source around a
/// diagnostic. Every other line stays, so what a script or test printed does too.
pub(super) fn compact_apple_build(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::new();
    // `xcodebuild` prints a step's name, then the indented commands it ran.
    let mut step: Option<Vec<u8>> = None;
    let mut in_step = false;
    let mut testing = false;
    let mut drop_totals = false;
    let mut diagnostic = Vec::new();
    // Swift reports an error in a declaration once for each compile stage.
    let mut reported: HashSet<Vec<u8>> = HashSet::new();
    let mut repeated = false;
    let mut source: Option<Vec<u8>> = None;
    // Blank lines between two lines that a test printed.
    let mut blank_lines = 0;
    let mut text_end = None;
    for raw in input.split(is_newline) {
        let clean = strip_ansi(raw);
        let line = trim_ascii_end(&clean);
        let text = trim_ascii_start(line);
        if text.is_empty() {
            blank_lines += 1;
            continue;
        }
        let blank_lines = std::mem::take(&mut blank_lines);
        if (in_step && is_step_command(line)) || (step.is_some() && line.starts_with(b"    cd /")) {
            step = None;
            in_step = true;
            continue;
        }
        in_step = false;
        if let Some(name) = step.take() {
            append_line(&mut output, &name);
        }

        if !diagnostic.is_empty()
            && let Some((numbered, code)) = source_row(text)
        {
            if repeated {
                continue;
            }
            if numbered {
                source = Some(line.to_vec());
            } else if !code.is_empty() {
                if let Some(source) = source.take() {
                    append_line(&mut output, &source);
                }
                if !repeats_diagnostic(code, &diagnostic) {
                    append_line(&mut output, line);
                }
            }
            continue;
        }
        source = None;
        diagnostic.clear();
        testing |= starts_with_any(line, &[b"Test Suite '", b"Test Case '", "◇ ".as_bytes()]);
        if contains_any(line, &[b": error: ", b": warning: ", b": note: "]) {
            diagnostic.extend_from_slice(line);
            // A new error can share a note with an earlier one, so that note stays.
            let is_note = contains_any(line, &[b": note: "]);
            repeated = !testing && (repeated || !is_note) && reported.contains(&diagnostic);
            if !repeated {
                append_line(&mut output, line);
                reported.insert(diagnostic.clone());
            }
            continue;
        }

        if let Some(suite) = text.strip_prefix(b"Test Suite '") {
            let whole_run = starts_with_any(suite, &[b"All tests'", b"Selected tests'"]);
            let started = find_subslice(suite, b"' started at ").is_some();
            drop_totals = !whole_run && !started;
            if whole_run && !started {
                append_line(&mut output, line);
            }
        } else if drop_totals && text.starts_with(b"Executed ") {
            drop_totals = false;
        } else if is_apple_noise(line, text) {
            in_step = !testing;
        } else if !testing && line.first().is_some_and(u8::is_ascii_uppercase) {
            step = Some(line.to_vec());
        } else {
            if testing && text_end == Some(output.len()) {
                output.resize(output.len() + blank_lines, b'\n');
            }
            append_line(&mut output, line);
            text_end = Some(output.len());
        }
    }
    if let Some(name) = step {
        append_line(&mut output, &name);
    }
    output
}

fn is_step_command(line: &[u8]) -> bool {
    line.strip_prefix(b"    ").is_some_and(|command| {
        starts_with_any(
            command,
            &[
                b"/",
                b"cd ",
                b"builtin-",
                b"export ",
                b"write-file ",
                b"Signing Identity: ",
            ],
        )
    })
}

/// Splits `2 | code` and `  |  `- warning: …` into whether the row has a line
/// number and what follows the bar.
fn source_row(text: &[u8]) -> Option<(bool, &[u8])> {
    let digits = text.iter().take_while(|byte| byte.is_ascii_digit()).count();
    let code = trim_ascii_start(&text[digits..]).strip_prefix(b"|")?;
    Some((digits > 0, trim_ascii_start(code)))
}

/// The compiler prints its message again below the source line.
fn repeats_diagnostic(marker: &[u8], diagnostic: &[u8]) -> bool {
    marker
        .strip_prefix(b"`- ")
        .or_else(|| marker.strip_prefix(b"|- "))
        .is_some_and(|message| find_subslice(diagnostic, message).is_some())
}

fn is_apple_noise(line: &[u8], text: &[u8]) -> bool {
    if text.starts_with(b"Test Case '") || text.starts_with(b"Test case '") {
        return text.ends_with(b"' started.")
            || contains_any(text, &[b"' passed (", b"' passed on '", b"' skipped ("]);
    }
    if is_xcbeautify_noise(text) {
        return true;
    }
    if text.starts_with("◇ ".as_bytes()) {
        return text.ends_with(b" started.");
    }
    if let Some(passed) = text.strip_prefix("✔ ".as_bytes()) {
        return !passed.starts_with(b"Test run ")
            && find_subslice(passed, b" passed after ").is_some();
    }
    is_swift_progress(text)
        || contains_any(
            line,
            &[
                b" IDETestOperationsObserverDebug: ",
                b"] Starting appintentsmetadataprocessor export",
                b"] Extracted no relevant App Intents symbols",
            ],
        )
        || starts_with_any(
            line,
            &[
                b"    Target '",
                "        ➜ ".as_bytes(),
                b"Build description path: ",
                b"Build description signature: ",
                b"Building for debugging...",
                b"Building for production...",
                b"Command line invocation:",
                b"Computed https://",
                b"Computing version for ",
                b"ComputePackagePrebuildTargetDependencyGraph",
                b"ComputeTargetDependencyGraph",
                b"CreateBuildDescription",
                b"CreateBuildOperation",
                b"CreateBuildRequest",
                b"Creating working copy for ",
                b"ExecuteExternalTool /",
                b"Fetched https://",
                b"Fetching https://",
                b"GatherProvisioningInputs",
                b"Prepare packages",
                b"Resolve Package Graph",
                b"SendProjectDescription",
                b"SwiftCompile normal ",
                b"SwiftDriverJobDiscovery ",
                b"SwiftEmitModule normal ",
                b"SwiftExplicitDependency",
                b"note: Building targets in ",
                b"note: Target dependency graph ",
                "↳ Target Platform: ".as_bytes(),
                "↳ Testing Library Version: ".as_bytes(),
            ],
        )
}

/// `[App] Compiling Cart.swift`, `✔ adds() (0.1 seconds)` and `Suite Cart started`
fn is_xcbeautify_noise(text: &[u8]) -> bool {
    const STEPS: &[&[u8]] = &[
        b"Compiling ",
        b"Copy ",
        b"Copying ",
        b"Extract App Intents ",
        b"Generating ",
        b"Linking ",
        b"Processing ",
        b"RegisterExecutionPolicyException ",
        b"Signing ",
        b"Touching ",
        b"Write Auxiliary File ",
    ];
    if text.starts_with(b"[") {
        return find_subslice(text, b"] ")
            .is_some_and(|end| starts_with_any(&text[end + 2..], STEPS));
    }
    if text.starts_with("✔ ".as_bytes()) {
        return text.ends_with(b" seconds)");
    }
    text.starts_with(b"Suite ")
        && (text.ends_with(b" started") || find_subslice(text, b" passed after ").is_some())
}

/// `[3/4] Compiling Lib Lib.swift` or, from Swift 6.4, `[3 / 4] Lib`
fn is_swift_progress(text: &[u8]) -> bool {
    let Some(rest) = text.strip_prefix(b"[") else {
        return false;
    };
    let count = rest
        .iter()
        .take_while(|byte| byte.is_ascii_digit() || b"/ ".contains(byte))
        .count();
    count >= 3 && rest[..count].contains(&b'/') && rest[count..].starts_with(b"]")
}
