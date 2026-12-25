use crate::filters::{is_newline, starts_with_any};
use std::collections::{HashMap, HashSet};

pub(super) fn compact_dotnet(stdout: &[u8], stderr: &[u8]) -> Vec<u8> {
    let (mut output, stderr) = compact(stdout, stderr);
    output.extend_from_slice(&stderr);
    output
}

/// Drops the progress of `dotnet`, passed tests, the frames of its test runner,
/// the second copy of each compiler message, and what its code and file already
/// tell. What a build step printed itself stays.
pub(in crate::filters) fn compact(stdout: &[u8], stderr: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let failed: HashSet<&[u8]> = stdout
        .split(is_newline)
        .filter_map(|line| line.trim_ascii().strip_prefix(b"Failed "))
        .filter_map(|line| line.rsplitn(2, |byte| *byte == b'[').nth(1))
        .map(<[u8]>::trim_ascii)
        .collect();
    // Only `dotnet restore` itself has no other result.
    let restored_first = [
        b"Build succeeded.".as_slice(),
        b"Build FAILED.",
        b"Passed!",
        b"Failed!",
        PLATFORM_SUMMARY,
    ]
    .iter()
    .any(|result| find_subslice(stdout, result).is_some());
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
            let shown = if message {
                short_message(line)
            } else {
                line.to_vec()
            };
            if !text.is_empty()
                && !is_dotnet_noise(text)
                && !(restored_first && text.starts_with(b"Restored ") && text.ends_with(b")."))
                && !announced
                && (!message || messages.insert(trim_ascii(&shown).to_vec()))
            {
                append_line(&mut output, &shown);
            }
        }
        group_warnings(output)
    };
    let platform = compact_platform(stdout);
    (
        compact(platform.as_deref().unwrap_or(stdout)),
        compact(stderr),
    )
}

/// Shows a warning that several lines have once, with the files and positions
/// below it. Errors stay where they are.
fn group_warnings(input: Vec<u8>) -> Vec<u8> {
    // The files of each warning in order, each with its `(line,column)`s.
    let mut groups = HashMap::<&[u8], Vec<(&[u8], Vec<&[u8]>)>>::new();
    for line in input.split(is_newline) {
        if let Some(warning) = Warning::parse(line) {
            let files = groups.entry(warning.text).or_default();
            match files.iter_mut().find(|(file, _)| *file == warning.path) {
                Some((_, positions)) => positions.push(warning.position),
                None => files.push((warning.path, vec![warning.position])),
            }
        }
    }
    if groups.values().map(Vec::len).sum::<usize>() == 0 {
        return input;
    }
    let mut output = Vec::with_capacity(input.len());
    for line in input.split_inclusive(is_newline) {
        let Some(Warning { mark, text, .. }) = Warning::parse(line) else {
            output.extend_from_slice(line);
            continue;
        };
        let Some(files) = groups.remove(text) else {
            continue;
        };
        output.extend_from_slice(mark);
        if let [(path, positions)] = files.as_slice() {
            output.extend_from_slice(path);
            output.extend_from_slice(&positions.concat());
            output.extend_from_slice(b": ");
            append_line(&mut output, text);
            continue;
        }
        let folder = common_folder(&files);
        output.extend_from_slice(text);
        if folder > 0 {
            output.extend_from_slice(b" (in ");
            output.extend_from_slice(&files[0].0[..folder]);
            output.push(b')');
        }
        output.push(b'\n');
        for (path, positions) in &files {
            output.extend_from_slice(b"  ");
            output.extend_from_slice(&path[folder..]);
            append_line(&mut output, &positions.concat());
        }
    }
    output
}

/// `##[warning]/r/A.cs(1,2): warning CA1819: Text`
struct Warning<'a> {
    mark: &'a [u8],
    path: &'a [u8],
    position: &'a [u8],
    text: &'a [u8],
}

impl<'a> Warning<'a> {
    fn parse(line: &'a [u8]) -> Option<Self> {
        const MARK: &[u8] = b"##[warning]";
        let line = line.trim_ascii_end();
        let end = find_subslice(line, b"): warning ")? + 1;
        let start = line[..end].iter().rposition(|byte| *byte == b'(')?;
        let position = &line[start..end];
        let is_position = position[1..position.len() - 1]
            .iter()
            .all(|byte| byte.is_ascii_digit() || *byte == b',');
        let (mark, path) = line[..start].split_at(if line.starts_with(MARK) {
            MARK.len().min(start)
        } else {
            0
        });
        (is_position && !path.is_empty()).then_some(Self {
            mark,
            path,
            position,
            text: &line[end + 2..],
        })
    }
}

/// The length of the folder that all files are in.
fn common_folder(files: &[(&[u8], Vec<&[u8]>)]) -> usize {
    let first = files[0].0;
    let same = files[1..]
        .iter()
        .map(|(path, _)| path.iter().zip(first).take_while(|(a, b)| a == b).count())
        .min()
        .unwrap_or(0);
    first[..same]
        .iter()
        .rposition(|byte| matches!(byte, b'/' | b'\\'))
        .map_or(0, |at| at + 1)
}

/// Shortens what `dotnet` printed in a script.
pub(in crate::filters) fn compact_in_script(input: &[u8]) -> Option<Vec<u8>> {
    [PLATFORM_SUMMARY, b"Test run for ", b"proj]"]
        .iter()
        .any(|mark| find_subslice(input, mark).is_some())
        .then(|| compact(input, b"").0)
}

/// Leaves out the documentation link, which the code names, and the project when
/// the file is inside its folder. A project with several targets shows which.
/// `/r/app/A.cs(1,2): warning CA1819: Text (https://…/ca1819) [/r/app/app.csproj::TargetFramework=net9.0]`
fn short_message(line: &[u8]) -> Vec<u8> {
    const LINK: &[u8] = b" (https://learn.microsoft.com/";
    let parts = line
        .strip_suffix(b"]")
        .and_then(|line| Some(line.split_at(line.windows(2).rposition(|part| part == b" [")?)));
    let Some((mut message, project)) = parts else {
        return line.to_vec();
    };
    if let Some(at) = find_subslice(message, LINK)
        && message[at + 2..].iter().position(|byte| *byte == b')') == Some(message.len() - at - 3)
    {
        message = &message[..at];
    }
    let (path, target) = match find_subslice(project, b"::TargetFramework=") {
        Some(at) => (
            &project[2..at],
            &project[at + b"::TargetFramework=".len()..],
        ),
        None => (&project[2..], b"".as_slice()),
    };
    let folder = path
        .iter()
        .rposition(|byte| matches!(byte, b'/' | b'\\'))
        .map_or(b"".as_slice(), |at| &path[..=at]);
    // `##[warning]` can come before the path.
    let inside = !folder.is_empty() && find_subslice(message, folder).is_some_and(|at| at < 16);
    let mut output = message.to_vec();
    if !inside {
        output.extend_from_slice(project);
        output.push(b']');
    } else if !target.is_empty() {
        output.extend_from_slice(b" [");
        output.extend_from_slice(target);
        output.push(b']');
    }
    output
}

/// Microsoft's testing platform prints three lines for each skipped test: its
/// name, the reason and the assembly. Counts tests with the same reason before
/// the summary, which has the total. `None` for output without its summary.
fn compact_platform(input: &[u8]) -> Option<Vec<u8>> {
    find_subslice(input, PLATFORM_SUMMARY)?;
    let mut assemblies = HashSet::new();
    for line in input.split(is_newline) {
        assemblies.extend(line.strip_prefix(b"Running tests from "));
    }
    let mut output = Vec::with_capacity(input.len());
    let mut skipped = Vec::<(&[u8], usize, &[u8])>::new();
    let mut places = HashMap::new();
    let mut lines = input.split(is_newline).peekable();
    while let Some(line) = lines.next() {
        if let Some(name) = line.strip_prefix(b"skipped ") {
            let mut detail = lines.clone();
            let reason = detail.next().unwrap_or_default();
            if detail.next().is_some_and(|line| line.starts_with(FROM)) {
                lines = detail;
                let at = *places.entry(reason).or_insert_with(|| {
                    skipped.push((reason, 0, name));
                    skipped.len() - 1
                });
                skipped[at].1 += 1;
                continue;
            }
        }
        if line.starts_with(PLATFORM_SUMMARY) {
            places.clear();
            for (reason, count, name) in skipped.drain(..) {
                let name = if count == 1 {
                    name.to_vec()
                } else {
                    format!("{count} tests").into_bytes()
                };
                append_line(
                    &mut output,
                    &[b"skipped ", &name[..], b": ", trim_ascii(reason)].concat(),
                );
            }
        }
        // With one assembly, its name is already above the tests.
        if assemblies.len() == 1
            && line
                .strip_prefix(FROM)
                .is_some_and(|name| assemblies.contains(name))
        {
            continue;
        }
        if lines.peek().is_some() || !line.is_empty() {
            append_line(&mut output, line);
        }
    }
    Some(output)
}

const PLATFORM_SUMMARY: &[u8] = b"Test run summary: ";
const FROM: &[u8] = b"  from ";

/// Which node of MSBuild works on which project, with more than one node:
/// `13:4>Project "/r/A.csproj" (13:4) is building "/r/B.csproj" (26:3) on node 1`
fn is_node_progress(line: &[u8]) -> bool {
    if line.starts_with(b"Creating directory \"") {
        return line.ends_with(b"\".");
    }
    let digits = line
        .iter()
        .take_while(|byte| byte.is_ascii_digit() || **byte == b':')
        .count();
    let Some(row) = line[digits..].strip_prefix(b">").filter(|_| digits > 0) else {
        return false;
    };
    row == b"CoreClean:"
        || row.starts_with(b"Project \"") && find_subslice(row, b" on node ").is_some()
        // A failed project ends with `-- FAILED.`
        || row.starts_with(b"Done Building Project \"") && row.ends_with(b").")
}

fn is_dotnet_noise(line: &[u8]) -> bool {
    line.starts_with(b"Passed ") && line.ends_with(b"]")
        || line.ends_with(b"projects are up-to-date for restore.")
        || line.ends_with(b" test files matched the specified pattern.")
        || line.ends_with(b".dll") && find_subslice(line, b" -> ").is_some()
        || is_node_progress(line)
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
                b"at System.Reflection.IntrinsicInvokeHelper.",
                b"at System.Reflection.MethodBaseInvoker.",
                b"at System.Reflection.RuntimeMethodInfo.Invoke(",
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
