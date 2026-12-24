use crate::filters::is_newline;

pub(super) fn compact_install(stdout: &[u8], stderr: &[u8]) -> Option<Vec<u8>> {
    #[derive(Clone, Copy)]
    enum Section {
        None,
        Dependencies,
        DevDependencies,
    }

    let mut head = Vec::new();
    let mut deprecations = Vec::new();
    let mut deprecation_count = 0usize;
    let mut dependencies = Vec::new();
    let mut dependency_count = 0usize;
    let mut dev_dependencies = Vec::new();
    let mut dev_dependency_count = 0usize;
    let mut packages = Vec::new();

    for input in [stdout, stderr] {
        let mut section = Section::None;
        for raw in input.split(is_newline) {
            let clean = without_thin_spaces(&strip_ansi(raw));
            let line = trim_ascii(&clean);
            match line {
                b"" => continue,
                b"dependencies:" => {
                    section = Section::Dependencies;
                    continue;
                }
                b"devDependencies:" => {
                    section = Section::DevDependencies;
                    continue;
                }
                _ => {}
            }
            if let Some(rest) = line.strip_prefix(b"+ ") {
                let entry = || pnpm_dependency_entry(rest).to_vec();
                match section {
                    Section::Dependencies => {
                        dependency_count += 1;
                        if dependencies.len() < 8 {
                            dependencies.push(entry());
                        }
                    }
                    Section::DevDependencies => {
                        dev_dependency_count += 1;
                        if dev_dependencies.len() < 8 {
                            dev_dependencies.push(entry());
                        }
                    }
                    Section::None => append_line(&mut head, line),
                }
                continue;
            }
            section = Section::None;

            if let Some(rest) = line
                .strip_prefix(b"WARN")
                .map(trim_ascii)
                .and_then(|rest| rest.strip_prefix(b"deprecated "))
            {
                deprecation_count += 1;
                if deprecations.len() < 8 {
                    deprecations.push(deprecated_package_name(rest).to_vec());
                }
            } else if line.starts_with(b"Packages: ") {
                packages = line.to_vec();
            } else if !is_progress(line) {
                // Peer dependency trees lose their meaning without indentation.
                append_line(&mut head, trim_end(&clean));
            }
        }
    }

    if dependency_count + dev_dependency_count == 0 && !packages.is_empty() {
        append_line(&mut head, &packages);
    }
    let mut output = head;
    write_name_summary(
        &mut output,
        b"deprecated",
        b'x',
        deprecation_count,
        &deprecations,
    );
    write_name_summary(&mut output, b"deps", b'+', dependency_count, &dependencies);
    write_name_summary(
        &mut output,
        b"dev",
        b'+',
        dev_dependency_count,
        &dev_dependencies,
    );
    (!output.is_empty()).then_some(output)
}

/// pnpm pads its `WARN` and error labels with U+2009 thin spaces.
fn without_thin_spaces(line: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = find_subslice(rest, THIN_SPACE) {
        output.extend_from_slice(&rest[..at]);
        rest = &rest[at + THIN_SPACE.len()..];
    }
    output.extend_from_slice(rest);
    output
}

const THIN_SPACE: &[u8] = "\u{2009}".as_bytes();

fn is_progress(line: &[u8]) -> bool {
    line.iter().all(|byte| matches!(byte, b'+' | b'-'))
        || [
            b"Progress: ".as_slice(),
            b"Lockfile is up to date",
            b"Already up to date",
            b"Done in ",
        ]
        .iter()
        .any(|prefix| line.starts_with(prefix))
}

fn pnpm_dependency_entry(rest: &[u8]) -> &[u8] {
    let mut index = 0usize;
    while index < rest.len() && !matches!(rest[index], b' ' | b'\t') {
        index += 1;
    }
    while index < rest.len() && matches!(rest[index], b' ' | b'\t') {
        index += 1;
    }
    while index < rest.len() && !matches!(rest[index], b' ' | b'\t') {
        index += 1;
    }
    trim_end(&rest[..index])
}

pub(super) fn looks_like_bun_yarn(input: &[u8]) -> bool {
    [
        b"bun add v".as_slice(),
        b"bun install v",
        b" packages installed [",
        b"yarn add v",
        b"success Saved ",
        b"info Direct dependencies",
    ]
    .iter()
    .any(|needle| find_subslice(input, needle).is_some())
}
use super::exact::trim_ascii;
use super::npm::{deprecated_package_name, write_name_summary};
use super::{append_line, find_subslice, strip_ansi, trim_end};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Route {
    List,
    Outdated,
    Exact,
    Other,
}

impl Route {
    pub(super) fn is_human(self) -> bool {
        matches!(self, Self::List | Self::Outdated)
    }
}

pub(super) fn classify(argv: &[&[u8]]) -> Route {
    let subcommand = argv.get(1).copied().unwrap_or_default();
    if !matches!(subcommand, b"list" | b"ls" | b"outdated") {
        return Route::Other;
    }
    let arguments = crate::invocation_policy::options(argv);
    if arguments.iter().any(|argument| {
        crate::catalog::is_word(
            b"--json --parseable --ndjson --porcelain --json-stream --reporter",
            argument,
        ) || argument.starts_with(b"--json=")
            || argument.starts_with(b"--parseable=")
            || argument.starts_with(b"--reporter=")
    }) {
        return Route::Exact;
    }

    let mut format = None;
    let mut index = 0usize;
    while index < arguments.len() {
        let argument = arguments[index];
        if argument == b"--format" {
            let Some(value) = arguments.get(index + 1).copied() else {
                return Route::Exact;
            };
            if format.replace(value).is_some() {
                return Route::Exact;
            }
            index += 2;
            continue;
        }
        if let Some(value) = argument.strip_prefix(b"--format=")
            && (value.is_empty() || format.replace(value).is_some())
        {
            return Route::Exact;
        }
        index += 1;
    }
    if matches!(subcommand, b"list" | b"ls") && format.is_some()
        || format.is_some_and(|format| format != b"table")
    {
        return Route::Exact;
    }

    if matches!(subcommand, b"list" | b"ls") {
        Route::List
    } else {
        Route::Outdated
    }
}

pub(super) fn compact_outdated(input: &[u8]) -> Option<Vec<u8>> {
    let input = std::str::from_utf8(input).ok()?;
    let lines = input
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect::<Vec<_>>();
    if lines.len() < 5 || !box_border(lines[0], '┌', '┐') || !box_border(lines.last()?, '└', '┘')
    {
        return None;
    }
    let header = box_cells(lines[1])?;
    if header != ["Package", "Current", "Latest"] || !box_border(lines[2], '├', '┤') {
        return None;
    }

    let mut output = b"Package Current Latest\n".to_vec();
    let rows = &lines[3..lines.len() - 1];
    if rows.is_empty() {
        return None;
    }
    for line in rows {
        let cells = box_cells(line)?;
        if cells.len() != 3 || cells.iter().any(|cell| cell.is_empty()) {
            return None;
        }
        output.extend_from_slice(cells.join(" ").as_bytes());
        output.push(b'\n');
    }
    Some(output)
}

fn box_cells(line: &str) -> Option<Vec<&str>> {
    if !line.starts_with('│') || !line.ends_with('│') {
        return None;
    }
    Some(line.trim_matches('│').split('│').map(str::trim).collect())
}

fn box_border(line: &str, start: char, end: char) -> bool {
    line.starts_with(start)
        && line.ends_with(end)
        && line
            .chars()
            .skip(1)
            .take(line.chars().count().saturating_sub(2))
            .all(|character| matches!(character, '─' | '┬' | '┼' | '┴'))
}
