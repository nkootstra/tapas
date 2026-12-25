use crate::filters::{is_newline, starts_with_any};
use std::collections::HashSet;

pub(super) fn compact_dotnet(stdout: &[u8], stderr: &[u8]) -> Vec<u8> {
    let (mut output, stderr) = compact(stdout, stderr);
    output.extend_from_slice(&stderr);
    output
}

/// Drops the progress of `dotnet`, passed tests, the frames of its test runner and
/// the second copy of each compiler message. What a build step printed itself stays.
pub(in crate::filters) fn compact(stdout: &[u8], stderr: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let failed: HashSet<&[u8]> = stdout
        .split(is_newline)
        .filter_map(|line| line.trim_ascii().strip_prefix(b"Failed "))
        .filter_map(|line| line.rsplitn(2, |byte| *byte == b'[').nth(1))
        .map(<[u8]>::trim_ascii)
        .collect();
    let mut messages = HashSet::new();
    let mut compact = |input: &[u8]| {
        let mut output = Vec::with_capacity(input.len());
        let mut in_failed_test = false;
        for raw in input.split(is_newline) {
            let clean = strip_ansi(raw);
            let line = trim_ascii_end(&clean);
            let text = trim_ascii(line);
            if text == b"Error Message:" {
                in_failed_test = true;
            } else if starts_with_any(line, &[b"Failed!".as_slice(), b"Test Run Failed"]) {
                in_failed_test = false;
            }
            // `[xUnit.net 00:00:00.06]  Name [FAIL]` announces a failure listed below.
            let announced = text.starts_with(b"[xUnit.net ")
                && text
                    .strip_suffix(b" [FAIL]")
                    .and_then(|line| line.splitn(2, |byte| *byte == b']').nth(1))
                    .is_some_and(|name| failed.contains(name.trim_ascii()));
            let message = !in_failed_test
                && (contains_ignore_ascii_case(text, b": error ")
                    || contains_ignore_ascii_case(text, b": warning "));
            if !text.is_empty()
                && !is_dotnet_noise(text)
                && !announced
                && (!message || messages.insert(text.to_vec()))
            {
                append_line(&mut output, line);
            }
        }
        output
    };
    (compact(stdout), compact(stderr))
}

fn is_dotnet_noise(line: &[u8]) -> bool {
    line.starts_with(b"Passed ") && line.ends_with(b"]")
        || line.ends_with(b"projects are up-to-date for restore.")
        || line.ends_with(b" test files matched the specified pattern.")
        || line.ends_with(b".dll") && find_subslice(line, b" -> ").is_some()
        || line.starts_with(b"[xUnit.net ")
            && [
                &b"] xUnit.net VSTest Adapter"[..],
                b"]   Discovering:",
                b"]   Discovered:",
                b"]   Starting:",
                b"]   Finished:",
            ]
            .iter()
            .any(|step| find_subslice(line, step).is_some())
        || starts_with_any(
            line,
            &[
                b"Determining projects to restore".as_slice(),
                b"MSBuild version ",
                b"Time Elapsed ",
                b"Formatting code files in workspace",
                b"Test run for ",
                b"VSTest version ",
                b"Microsoft (R) Test Execution",
                b"Copyright (c) Microsoft",
                b"Starting test execution, please wait",
                b"at System.RuntimeMethodHandle.InvokeMethod(",
                b"at System.Reflection.MethodBaseInvoker.",
                b"at InvokeStub_",
            ],
        )
}

pub(super) fn matches_command_output(command: &[u8], input: &[u8]) -> bool {
    input.split(is_newline).any(|raw| {
        let line = trim_ascii(raw);
        match command {
            b"build" => {
                contains_ignore_ascii_case(line, b"build failed")
                    || contains_ignore_ascii_case(line, b"build succeeded")
                    || contains_ignore_ascii_case(line, b": error ")
                    || contains_ignore_ascii_case(line, b": warning ")
                    || find_subslice(line, b" error CS").is_some()
                    || find_subslice(line, b" warning CS").is_some()
            }
            b"format" => {
                contains_ignore_ascii_case(line, b"format complete")
                    || contains_ignore_ascii_case(line, b"formatted code file")
                    || contains_ignore_ascii_case(line, b"would be formatted")
                    || line.starts_with(b"Formatting code files in workspace")
                    || line.starts_with(b"Warnings were encountered while loading the workspace")
            }
            _ => false,
        }
    })
}

pub(super) fn compact_evidence(exit_code: i32) -> EvidenceClass {
    if exit_code == 0 {
        EvidenceClass::PotentiallyLossy
    } else {
        EvidenceClass::FactComplete
    }
}

pub(super) fn has_recognized_failure(input: &[u8]) -> bool {
    [
        b"error:".as_slice(),
        b"Error:",
        b": error ",
        b" error CS",
        b"[ERROR]",
        b"ERROR ",
        b"FAILURE:",
        b"BUILD FAILED",
        b"BUILD FAILURE",
        b"Build FAILED",
        b"Test run failed",
        b"[FAIL]",
        b"Failed!",
        b" FAILED",
        b"Exception",
        b"AssertionError",
        b"** BUILD FAILED **",
        b"** TEST FAILED **",
    ]
    .iter()
    .any(|needle| find_subslice(input, needle).is_some())
}

pub(super) fn matches_build_output(input: &[u8]) -> bool {
    find_subslice(input, b"Tasks:").is_some()
        && find_subslice(input, b"Duration:").is_some()
        && (find_subslice(input, b"\n> ").is_some() || input.starts_with(b"> "))
        || find_subslice(input, b"vite v").is_some()
            && (find_subslice(input, b"building for production").is_some()
                || find_subslice(input, b"building SSR bundle").is_some())
        || find_subslice(input, b"\xe2\x96\xb2 Next.js").is_some()
        || find_subslice(input, b"Creating an optimized production build").is_some()
        || find_subslice(input, b"Compiled successfully").is_some()
        || find_subslice(input, b"Nuxt ").is_some() && find_subslice(input, b"with Nitro").is_some()
        || find_subslice(input, b"webpack ").is_some()
            && find_subslice(input, b" compiled ").is_some()
        || find_subslice(input, b"modules transformed").is_some()
        || find_subslice(input, b"\xe2\x9c\x93 built in ").is_some()
        || find_subslice(input, b"\xce\xa3 Total size:").is_some()
}
use super::exact::{strip_ansi, trim_ascii};
use super::{
    EvidenceClass, append_line, contains_ignore_ascii_case, find_subslice, trim_ascii_end,
};
