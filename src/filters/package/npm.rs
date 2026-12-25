use crate::filters::is_newline;

pub(super) fn compact_npm(stdout: &[u8], stderr: &[u8]) -> Vec<u8> {
    let mut deprecations = Vec::new();
    let mut deprecation_count = 0usize;
    let mut lines = Vec::new();
    for input in [stdout, stderr] {
        for raw in input.split(is_newline) {
            let clean = strip_ansi(raw);
            let line = trim_ascii(&clean);
            if line.is_empty() {
                continue;
            }
            if let Some(rest) = line
                .strip_prefix(b"npm WARN deprecated ")
                .or_else(|| line.strip_prefix(b"npm warn deprecated "))
            {
                deprecation_count += 1;
                if deprecations.len() < 8 {
                    deprecations.push(deprecated_package_name(rest).to_vec());
                }
                continue;
            }
            // Install scripts of packages print here too, so only known lines go.
            if should_keep_install_line(line) {
                append_line(&mut lines, kept_text(&clean));
            }
        }
    }

    let mut output = Vec::new();
    write_name_summary(
        &mut output,
        b"deprecated",
        b'x',
        deprecation_count,
        &deprecations,
    );
    output.extend_from_slice(&lines);
    output
}

pub(super) fn deprecated_package_name(rest: &[u8]) -> &[u8] {
    let token_end = rest
        .iter()
        .position(|byte| matches!(byte, b':' | b' ' | b'\t'))
        .unwrap_or(rest.len());
    let token = &rest[..token_end];
    token
        .iter()
        .rposition(|byte| *byte == b'@')
        .filter(|index| *index > 0)
        .map_or(token, |at| &token[..at])
}

pub(super) fn write_name_summary(
    output: &mut Vec<u8>,
    label: &[u8],
    sigil: u8,
    count: usize,
    items: &[Vec<u8>],
) {
    if count == 0 {
        return;
    }
    output.extend_from_slice(label);
    output.push(b' ');
    output.push(sigil);
    output.extend_from_slice(count.to_string().as_bytes());
    if !items.is_empty() {
        output.extend_from_slice(b": ");
        for (index, item) in items.iter().enumerate() {
            if index > 0 {
                output.extend_from_slice(b", ");
            }
            output.extend_from_slice(item);
        }
        if count > items.len() {
            output.extend_from_slice(b", ...");
        }
    }
    output.push(b'\n');
}

/// A vulnerability summary and its audit remediation advice.
///
/// npm prints the count with or without the historical `found ` prefix, and the
/// advice lines that follow identify the fix; dropping them hides a security
/// finding behind an otherwise successful install summary.
fn is_audit_line(line: &[u8]) -> bool {
    find_subslice(line, b"vulnerabilit").is_some() || starts_with_any(line, AUDIT_PREFIXES)
}

const AUDIT_PREFIXES: &[&[u8]] = &[
    b"To address ",
    b"Some issues need review",
    b"a different dependency",
    b"npm audit fix",
    b"run `npm audit`",
    b"Run `npm audit`",
];

/// Reports whether a line is anything but the known progress and advice of an installer.
pub(super) fn should_keep_install_line(line: &[u8]) -> bool {
    is_audit_line(line)
        || !starts_with_any(line, DROPPED_INSTALL_PREFIXES)
            && find_subslice(line, b" looking for funding").is_none()
            // `guzzlehttp/guzzle ........ DONE`
            && !line.ends_with(b". DONE")
}

/// Output of install scripts keeps its indentation; the installer's own lines do not need it.
pub(super) fn kept_text(clean: &[u8]) -> &[u8] {
    let line = trim_ascii(clean);
    if is_audit_line(line) || find_subslice(line, b" installed [").is_some() {
        line
    } else {
        trim_end(clean)
    }
}

const DROPPED_INSTALL_PREFIXES: &[&[u8]] = &[
    b"npm notice",
    b"run `npm ",
    b"Progress: ",
    b"Lockfile is up to date",
    b"bun add v",
    b"bun install v",
    b"bun remove v",
    b"yarn add v",
    b"yarn install v",
    b"yarn remove v",
    b"[1/4]",
    b"[2/4]",
    b"[3/4]",
    b"[4/4]",
    b"info ",
    b"installed ",
    b"Loading composer repositories",
    b"Updating dependencies",
    b"Installing dependencies from lock file",
    b"Writing lock file",
    b"Generating autoload files",
    b"Generating optimized autoload files",
    b"Verifying lock file",
    b"Running composer ",
    b"Discovered Package:",
    b"Use the `composer ",
    b"./composer.json has been updated",
    b"> @",
    b"INFO  Discovering packages.",
    b"- Downloading ",
    b"- Installing ",
    b"- Locking ",
    b"- Removing ",
];

pub(super) fn has_package_error_marker(input: &[u8]) -> bool {
    [
        b"npm ERR!".as_slice(),
        b"npm error",
        b"npm err!",
        b"ERROR ",
        b"error:",
        b"error ",
        b"Your requirements could not be resolved",
        b"ERROR:",
    ]
    .iter()
    .any(|needle| find_subslice(input, needle).is_some())
}
use super::exact::trim_ascii;
use super::{append_line, find_subslice, starts_with_any, strip_ansi, trim_end};
