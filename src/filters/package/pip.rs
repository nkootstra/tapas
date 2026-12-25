use crate::filters::{is_blank, is_newline, is_space};

pub(super) fn uv_list_options(args: &[&[u8]]) -> bool {
    let mut args = args.iter().copied();
    while let Some(flag) = args.next() {
        match flag {
            b"--system" | b"--exclude-editable" => continue,
            b"--python" | b"-p" => {
                if args
                    .next()
                    .is_none_or(|value| value.is_empty() || value.starts_with(b"-"))
                {
                    return false;
                }
            }
            _ if flag.starts_with(b"--python=") && flag.len() > b"--python=".len() => continue,
            _ => return false,
        }
    }
    true
}

// Validate the whole table before dropping its heading. A distribution can
// itself be named "package", and editable paths can contain repeated spaces.
pub(super) fn compact_list(stdout: &[u8], allow_outdated: bool) -> Option<Vec<u8>> {
    fn fields(line: &[u8]) -> impl Iterator<Item = &[u8]> {
        line.split(is_space).filter(|s| !s.is_empty())
    }

    let mut lines = stdout.strip_suffix(b"\n")?.split(is_newline);
    let mut header = fields(lines.next()?);
    if header.next()? != b"Package" || header.next()? != b"Version" {
        return None;
    }
    let columns = match header.next() {
        None => 2,
        Some(b"Latest")
            if allow_outdated && header.next()? == b"Type" && header.next().is_none() =>
        {
            4
        }
        _ => return None,
    };
    let separator = lines.next()?;
    if fields(separator).count() != columns || !is_dash_separator(separator) {
        return None;
    }

    // Two versions in a row do not tell which one is installed.
    let mut output = match columns {
        4 => b"Package Version Latest Type\n".to_vec(),
        _ => Vec::new(),
    };
    for line in lines {
        let mut row = fields(line);
        if !row.next()?[0].is_ascii_alphanumeric()
            || !row.next()?[0].is_ascii_digit()
            || line.iter().any(u8::is_ascii_control)
        {
            return None;
        }
        if columns == 4
            && (!row.next()?[0].is_ascii_digit() || !matches!(row.next()?, b"wheel" | b"sdist"))
        {
            return None;
        }
        if row.next().is_some() {
            return None;
        }
        write_collapsed(line, &mut output);
        output.push(b'\n');
    }
    (!output.is_empty()).then_some(output)
}

fn compact_pip_table(stdout: &[u8], stderr: &[u8]) -> Vec<u8> {
    if stdout.is_empty() {
        return stderr.to_vec();
    }
    let mut output = Vec::with_capacity(stdout.len() + stderr.len());
    for raw in stdout.split(is_newline) {
        if raw.is_empty() {
            continue;
        }
        let line = trim_ascii(raw);
        if line.is_empty() || is_dash_separator(line) || is_pip_header(line) {
            continue;
        }
        write_collapsed(line, &mut output);
        output.push(b'\n');
    }
    output.extend_from_slice(stderr);
    output
}

fn is_dash_separator(line: &[u8]) -> bool {
    let mut saw_dash = false;
    for byte in line {
        if *byte == b'-' {
            saw_dash = true;
        } else if !matches!(byte, b' ' | b'\t') {
            return false;
        }
    }
    saw_dash
}

fn is_pip_header(line: &[u8]) -> bool {
    starts_with_ignore_ascii_case(line, b"Package ")
        || line.eq_ignore_ascii_case(b"Package Version")
}

fn starts_with_ignore_ascii_case(input: &[u8], prefix: &[u8]) -> bool {
    input
        .get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
}

fn write_collapsed(line: &[u8], output: &mut Vec<u8>) {
    let mut first = true;
    for token in line.split(is_blank) {
        if token.is_empty() {
            continue;
        }
        if !first {
            output.push(b' ');
        }
        first = false;
        output.extend_from_slice(token);
    }
}

pub(super) fn looks_like_pip_install(input: &[u8]) -> bool {
    [
        b"Collecting ".as_slice(),
        b"Downloading ",
        b"Installing collected packages:",
        b"Successfully installed ",
        b"Requirement already satisfied:",
    ]
    .iter()
    .any(|needle| find_subslice(input, needle).is_some())
}

#[derive(Default)]
struct PipSamples {
    total: usize,
    items: Vec<Vec<u8>>,
}

impl PipSamples {
    fn add(&mut self, item: &[u8]) {
        if item.is_empty() {
            return;
        }
        self.total += 1;
        if self.items.len() < 8 {
            self.items.push(item.to_vec());
        }
    }

    fn add_counted_sample(&mut self, item: &[u8]) {
        if item.is_empty() {
            return;
        }
        self.total += 1;
        if self.items.len() < 8 && !self.items.iter().any(|existing| existing == item) {
            self.items.push(item.to_vec());
        }
    }
}

pub(super) fn compact_pip(stdout: &[u8], stderr: &[u8]) -> Vec<u8> {
    if !looks_like_pip_install(stdout) && !looks_like_pip_install(stderr) {
        return compact_pip_table(stdout, stderr);
    }

    let mut collected = PipSamples::default();
    let mut satisfied = PipSamples::default();
    let mut installing = PipSamples::default();
    let mut downloads = 0usize;
    let mut important = Vec::new();
    for input in [stdout, stderr] {
        scan_pip_install(
            input,
            &mut collected,
            &mut satisfied,
            &mut installing,
            &mut downloads,
            &mut important,
        );
    }

    let mut output = Vec::new();
    // The closing line names every package again, with its version.
    let installed = important.split(is_newline).any(is_installed_line);
    if !installed {
        write_pip_samples(&mut output, b"Collecting", &collected);
        if downloads > 0 {
            output.extend_from_slice(b"Downloaded ");
            output.extend_from_slice(downloads.to_string().as_bytes());
            output.extend_from_slice(b" files\n");
        }
    }
    write_pip_samples(&mut output, b"Satisfied", &satisfied);
    if !installed {
        write_pip_samples(&mut output, b"Installing", &installing);
    }
    output.extend_from_slice(&important);
    output
}

fn scan_pip_install(
    input: &[u8],
    collected: &mut PipSamples,
    satisfied: &mut PipSamples,
    installing: &mut PipSamples,
    downloads: &mut usize,
    important: &mut Vec<u8>,
) {
    for raw in input.split(is_newline) {
        let clean = strip_ansi(raw);
        let line = trim_ascii(&clean);
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix(b"Collecting ") {
            collected.add(first_token(rest));
        } else if line.starts_with(b"Downloading ") {
            *downloads += 1;
        } else if let Some(rest) = line.strip_prefix(b"Requirement already satisfied: ") {
            satisfied.add_counted_sample(&satisfied_name(rest));
        } else if let Some(rest) = line.strip_prefix(b"Installing collected packages:") {
            for raw_name in rest.split(|byte| *byte == b',') {
                installing.add(trim_pip_package_name(raw_name));
            }
        } else if !is_pip_progress_line(line) && !is_step(line) {
            append_line(important, line);
        }
    }
}

fn is_installed_line(line: &[u8]) -> bool {
    line.starts_with(b"Successfully installed ")
}

/// A step that pip reports besides its result. The version that an upgrade
/// replaces is not one of them.
fn is_step(line: &[u8]) -> bool {
    let build = [
        b"Installing build dependencies".as_slice(),
        b"Installing backend dependencies",
        b"Getting requirements to build ",
        b"Preparing ",
        b"Building wheel for ",
        b"Building editable for ",
    ];
    starts_with_any(line, &build)
        && (line.ends_with(b": started") || line.ends_with(b": finished with status 'done'"))
        || starts_with_any(
            line,
            &[
                b"Using cached ",
                b"Building wheels for collected packages: ",
                b"Created wheel for ",
                b"Stored in directory: ",
                b"Attempting uninstall: ",
                b"Uninstalling ",
                b"Successfully uninstalled ",
            ],
        )
}

/// Shortens the installs in the output of a script. An install without a
/// result stays as it is, because it failed.
pub(in crate::filters) fn compact_in_script(input: &[u8]) -> Option<Vec<u8>> {
    [
        b"Successfully installed ".as_slice(),
        b"Requirement already satisfied: ",
    ]
    .iter()
    .find_map(|marker| find_subslice(input, marker))?;

    let mut output = Vec::new();
    let mut kept = 0;
    let mut start = 0;
    let mut end = 0;
    let mut installed = false;
    let mut satisfied = false;
    let mut collecting = false;
    for raw in input.split_inclusive(is_newline).chain([b"".as_slice()]) {
        let clean = strip_ansi(raw);
        let line = clean.trim_ascii();
        // Before an install, a warning can come from any program.
        let warning = starts_with_any(line, &[b"WARNING: ", b"DEPRECATION: "]);
        if is_install_line(line) && !(start == end && warning) {
            installed |= is_installed_line(line);
            collecting |= line.starts_with(b"Collecting ");
            satisfied |= line.starts_with(b"Requirement already satisfied: ");
        } else {
            if start < end && (installed || satisfied && !collecting) {
                output.extend_from_slice(&input[kept..start]);
                output.extend(compact_pip(&input[start..end], b""));
                kept = end;
            }
            start = end + raw.len();
            installed = false;
            satisfied = false;
            collecting = false;
        }
        end += raw.len();
    }
    output.extend_from_slice(&input[kept..]);
    (kept > 0).then_some(output)
}

/// A line that only pip prints, so the lines of other tools end an install.
fn is_install_line(line: &[u8]) -> bool {
    let archive = || {
        [b".whl".as_slice(), b".whl.metadata", b".tar.gz", b".zip"]
            .iter()
            .any(|kind| {
                line.split(is_space)
                    .nth_back(2)
                    .is_some_and(|name| name.ends_with(kind))
            })
    };
    if starts_with_any(line, &[b"Downloading ", b"Using cached "]) {
        return archive();
    }
    is_installed_line(line)
        || is_step(line)
        || line
            .first()
            .is_some_and(|byte| !byte.is_ascii_alphanumeric())
            && is_pip_progress_line(line)
        || starts_with_any(
            line,
            &[
                b"Collecting ",
                b"Requirement already satisfied: ",
                b"Installing collected packages: ",
                b"Successfully built ",
                b"Found existing installation: ",
                b"WARNING: ",
                b"DEPRECATION: ",
            ],
        )
}

/// The requirement and, when pip names it, the installed version.
fn satisfied_name(input: &[u8]) -> Vec<u8> {
    let mut name = satisfied_requirement(input).to_vec();
    if let Some(open) = input.iter().rposition(|byte| *byte == b'(')
        && input.get(open + 1).is_some_and(u8::is_ascii_digit)
    {
        name.push(b' ');
        name.extend_from_slice(trim_ascii(&input[open..]));
    }
    name
}

fn satisfied_requirement(input: &[u8]) -> &[u8] {
    let input = trim_ascii(input);
    if let Some(index) = find_subslice(input, b" in ") {
        return trim_ascii(&input[..index]);
    }
    if let Some(index) = find_subslice(input, b" (from ") {
        return trim_ascii(&input[..index]);
    }
    first_token(input)
}

fn trim_pip_package_name(mut input: &[u8]) -> &[u8] {
    while input
        .first()
        .is_some_and(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b','))
    {
        input = &input[1..];
    }
    while input
        .last()
        .is_some_and(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b','))
    {
        input = &input[..input.len() - 1];
    }
    input
}

fn is_pip_progress_line(line: &[u8]) -> bool {
    find_subslice(line, b" eta ").is_some()
        || line
            .split(|byte| matches!(byte, b' ' | b'\t' | b'\r'))
            .any(is_speed_token)
}

fn is_speed_token(token: &[u8]) -> bool {
    let token = token.trim_ascii_matches(b".,;()[]");
    [
        b"B/s".as_slice(),
        b"kB/s",
        b"KB/s",
        b"MB/s",
        b"GB/s",
        b"KiB/s",
        b"MiB/s",
        b"GiB/s",
    ]
    .iter()
    .any(|unit| {
        token == *unit
            || token
                .strip_suffix(*unit)
                .is_some_and(|prefix| prefix.iter().any(u8::is_ascii_digit))
    })
}

fn write_pip_samples(output: &mut Vec<u8>, label: &[u8], samples: &PipSamples) {
    if samples.total == 0 {
        return;
    }
    output.extend_from_slice(label);
    output.push(b' ');
    output.extend_from_slice(samples.total.to_string().as_bytes());
    output.extend_from_slice(b": ");
    for (index, item) in samples.items.iter().enumerate() {
        if index > 0 {
            output.extend_from_slice(b", ");
        }
        output.extend_from_slice(item);
    }
    if samples.total > samples.items.len() {
        output.extend_from_slice(b", ... (+");
        output.extend_from_slice((samples.total - samples.items.len()).to_string().as_bytes());
        output.extend_from_slice(b")");
    }
    output.push(b'\n');
}

trait ByteSliceExt {
    fn trim_ascii_matches(&self, matches: &[u8]) -> &[u8];
}

impl ByteSliceExt for [u8] {
    fn trim_ascii_matches(&self, matches: &[u8]) -> &[u8] {
        let start = self
            .iter()
            .position(|byte| !matches.contains(byte))
            .unwrap_or(self.len());
        let end = self
            .iter()
            .rposition(|byte| !matches.contains(byte))
            .map_or(start, |index| index + 1);
        &self[start..end]
    }
}

/// Reports whether a line on its own proves that an installer wrote the input.
/// Ordinary text can mention the same words, so the line must have the exact form.
pub(super) fn has_install_summary(input: &[u8]) -> bool {
    input.split(is_newline).any(|raw| {
        let line = trim_ascii(raw);
        [b"added ".as_slice(), b"removed ", b"changed ", b"audited "]
            .iter()
            .any(|verb| has_count_after(line, verb))
            || [
                b"Packages: +".as_slice(),
                b"Packages: -",
                b"Package operations: ",
                b"Lock file operations: ",
            ]
            .iter()
            .any(|label| {
                line.strip_prefix(*label)
                    .and_then(<[u8]>::first)
                    .is_some_and(u8::is_ascii_digit)
            })
            || line.first().is_some_and(u8::is_ascii_digit)
                && find_subslice(line, b" packages installed [").is_some()
            || line == b"Already up to date"
            || starts_with_any(
                line,
                &[
                    b"up to date, audited ".as_slice(),
                    b"up to date in ",
                    b"npm error ",
                    b"npm ERR! ",
                    b"npm warn ",
                    b"npm WARN ",
                    b"success Saved ",
                    b"Nothing to install, update or remove",
                    b"No security vulnerability advisories found",
                    b"Your requirements could not be resolved to ",
                ],
            )
    })
}

/// Matches `added 12 packages` for the verb `added `.
pub(super) fn has_count_after(line: &[u8], verb: &[u8]) -> bool {
    line.strip_prefix(verb).is_some_and(|rest| {
        let digits = rest.iter().take_while(|byte| byte.is_ascii_digit()).count();
        digits > 0 && rest[digits..].starts_with(b" package")
    })
}

pub(super) fn matches_npm_install(input: &[u8]) -> bool {
    find_subslice(input, b"added ").is_some() && find_subslice(input, b"packages").is_some()
        || has_up_to_date_summary(input)
        || find_subslice(input, b"audited ").is_some()
            && find_subslice(input, b"packages").is_some()
        || [
            b"npm error".as_slice(),
            b"npm ERR!",
            b"npm WARN",
            b"npm warn",
            b"Packages: +",
            b"Packages: -",
            b"Already up to date",
            b" packages installed [",
            b"success Saved ",
            b"Package operations:",
            b"Lock file operations:",
            b"Nothing to install",
            b"No security vulnerability",
            b"Your requirements could not be resolved",
        ]
        .iter()
        .any(|needle| find_subslice(input, needle).is_some())
        || find_subslice(input, b"Done in ").is_some() && find_subslice(input, b"s.").is_some()
}
/// Reports whether a line holds "up to date" together with "audited" or "packages".
/// Only lines containing "up to date" are inspected, instead of searching every line.
fn has_up_to_date_summary(input: &[u8]) -> bool {
    let mut from = 0;
    while let Some(found) = find_subslice(&input[from..], b"up to date") {
        let at = from + found;
        let start = input[..at]
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(0, |newline| newline + 1);
        let end = input[at..]
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(input.len(), |newline| at + newline);
        let line = &input[start..end];
        if find_subslice(line, b"audited").is_some() || find_subslice(line, b"packages").is_some() {
            return true;
        }
        from = end;
    }
    false
}

use super::bun_yarn::first_token;
use super::exact::trim_ascii;
use super::{append_line, find_subslice, starts_with_any, strip_ansi};

#[cfg(test)]
mod tests {
    use super::{find_subslice, has_up_to_date_summary};

    fn naive(input: &[u8]) -> bool {
        input.split(|byte| *byte == b'\n').any(|line| {
            find_subslice(line, b"up to date").is_some()
                && (find_subslice(line, b"audited").is_some()
                    || find_subslice(line, b"packages").is_some())
        })
    }

    #[test]
    fn up_to_date_summary_matches_per_line_search() {
        let pieces: &[&[u8]] = &[
            b"up to date",
            b"audited",
            b"packages",
            b"\n",
            b" ",
            b"up to",
        ];
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..5_000 {
            let mut input = Vec::new();
            for _ in 0..next() % 10 {
                input.extend_from_slice(pieces[(next() % pieces.len() as u64) as usize]);
            }
            assert_eq!(
                has_up_to_date_summary(&input),
                naive(&input),
                "{:?}",
                String::from_utf8_lossy(&input)
            );
        }
    }
}
