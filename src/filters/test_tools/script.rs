use super::catalog_routes::compact_playwright_in_script;
use super::{append_line, compact_js_test, find_subslice, jest, matches_js_test, strip_ansi, tsc};
use crate::filters::diagnostics::{
    compact_biome_diagnostics, compact_lint_rows, has_biome_report, has_lint_totals,
};
use crate::filters::package::publish::compact_published;
use crate::filters::{is_newline, starts_with_any};
use std::collections::HashMap;

/// The tools whose output a package script printed. The script may do more, so
/// every line that is not known noise stays, also when it passed.
#[derive(Clone, Copy)]
pub(super) struct Script {
    tsc: bool,
    jest: bool,
    js_test: bool,
    npm_error: bool,
    biome: bool,
    eslint: bool,
}

impl Script {
    /// Looks at both streams: vitest prints its totals on one and the failures
    /// on the other.
    pub(super) fn detect(streams: &[&[u8]]) -> Self {
        let any = |test: &dyn Fn(&[u8]) -> bool| streams.iter().any(|stream| test(stream));
        Self {
            tsc: any(&tsc::has_errors),
            jest: any(&jest::has_totals),
            js_test: any(&matches_js_test),
            npm_error: any(&|stream| find_subslice(stream, NPM_FAILURE).is_some()),
            biome: any(&has_biome_report),
            eslint: any(&has_lint_totals),
        }
    }

    pub(super) fn compact(self, input: &[u8]) -> Vec<u8> {
        let mut output = input.to_vec();
        if self.npm_error {
            output = without_npm_context(&output);
        }
        if self.biome
            && let Some(compacted) = compact_biome_diagnostics(&output)
        {
            output = compacted;
        }
        if self.eslint {
            output = compact_lint_rows(&output);
        }
        if self.tsc {
            output = tsc::compact(&output);
        }
        if self.jest {
            output = jest::compact(&output);
        }
        // A test of Node's runner can itself start vitest.
        if self.js_test {
            output = compact_js_test(&output);
        }
        for compact in [compact_playwright_in_script, compact_published] {
            if let Some(compacted) = compact(&output) {
                output = compacted;
            }
        }
        output
    }
}

const NPM_FAILURE: &[u8] = b"npm error Lifecycle script `";

/// After a failed workspace script, npm repeats where and what it ran. The exit
/// code stays.
fn without_npm_context(input: &[u8]) -> Vec<u8> {
    const REPEATED: [&[u8]; 6] = [
        NPM_FAILURE,
        b"npm error path ",
        b"npm error workspace ",
        b"npm error location ",
        b"npm error command failed",
        b"npm error command sh -c ",
    ];
    let mut output = Vec::with_capacity(input.len());
    for line in input.split_inclusive(is_newline) {
        if !starts_with_any(&strip_ansi(line), &REPEATED) {
            output.extend_from_slice(line);
        }
    }
    output
}

/// Turbo starts every line with its task and mixes tasks that run at the same
/// time. Prints each task's lines together below its name. Returns `None` for
/// output without turbo's totals.
pub(super) fn compact_turbo(input: &[u8]) -> Option<Vec<u8>> {
    find_subslice(input, b"Tasks: ")?;
    let lines: Vec<_> = input.split(is_newline).map(strip_ansi).collect();
    let end = lines
        .iter()
        .position(|line| line.starts_with(b" Tasks: "))?;
    // `tail` cuts off the line that starts a task. Its name still starts every
    // line, unless turbo was told not to print names.
    let named = lines[..end].iter().all(|line| {
        line.is_empty()
            || is_turbo_banner(line)
            || line_task(line).is_some()
            // `web#build:  ERROR  command (/r/web) npm run build exited (1)`
            || find_subslice(line, b":  ERROR  ").is_some()
    });
    let mut tasks: Vec<(&[u8], Vec<u8>)> = Vec::new();
    let mut output = Vec::with_capacity(input.len() / 2);
    let mut totals = Vec::new();
    for (index, raw) in lines.iter().enumerate() {
        let line = raw.trim_ascii_end();
        let started = started_task(line);
        let name = started.or_else(|| line_task(raw).filter(|_| named && index < end));
        if let Some(name) = name
            && !tasks.iter().any(|(task, _)| *task == name)
        {
            tasks.push((name, Vec::new()));
        }
        if started.is_some() {
            continue;
        }
        if let Some((name, body)) = tasks
            .iter_mut()
            .filter(|(name, _)| {
                raw.strip_prefix(*name)
                    .is_some_and(|text| text.starts_with(b":"))
            })
            // `web:build:types: text` also starts with the task `web:build`.
            .max_by_key(|(name, _)| name.len())
        {
            // Trailing spaces tell a tool's own blank lines from the end of its report.
            let text = &raw[name.len() + 1..];
            let text = text.strip_prefix(b" ").unwrap_or(text);
            append_line(body, text);
        } else if !line.is_empty() && !is_turbo_banner(line) {
            append_line(
                if tasks.is_empty() {
                    &mut output
                } else {
                    &mut totals
                },
                line,
            );
        }
    }
    for (name, body) in &tasks {
        let body = super::compact_tools(body);
        let shown: Vec<_> = body
            .split(is_newline)
            .filter(|line| !line.is_empty() && !is_script_name(line))
            .collect();
        // A task that only echoed its command has nothing to add to the totals.
        if shown
            .iter()
            .all(|line| starts_with_any(line, &[b"> ".as_slice(), b"$ "]))
        {
            continue;
        }
        output.extend_from_slice(name);
        output.extend_from_slice(b":\n");
        for line in shown {
            append_line(&mut output, line);
        }
    }
    output.extend_from_slice(&totals);
    Some(output)
}

/// `pnpm -r` starts every line with its package and script, and mixes scripts
/// that run at the same time. Prints the lines of each script together below
/// its command. Any other line ends the group, so nothing moves past it.
/// Returns `None` for output without such scripts.
pub(super) fn compact_pnpm(input: &[u8]) -> Option<Vec<u8>> {
    let text = strip_ansi(input);
    let mut scripts: HashMap<&[u8], bool> = text
        .split(is_newline)
        .filter_map(|line| Some((pnpm_line(line, b'$')?.0, false)))
        .collect();
    if scripts.is_empty() {
        return None;
    }
    for line in text.split(is_newline) {
        if let Some((name, _)) = pnpm_line(line, b':')
            && let Some(printed) = scripts.get_mut(name)
        {
            *printed = true;
        }
    }
    // Without a line of its own, `user host$ make` is a prompt.
    scripts.retain(|_, printed| *printed);
    if scripts.is_empty() {
        return None;
    }

    let mut output = Vec::with_capacity(text.len());
    let mut group = Vec::<PnpmScript>::new();
    let mut places = HashMap::<&[u8], usize>::new();
    for line in text.split(is_newline) {
        let started = pnpm_line(line, b'$').filter(|(name, _)| scripts.contains_key(name));
        let printed = pnpm_line(line, b':').filter(|(name, _)| scripts.contains_key(name));
        let Some((name, body)) = started.or(printed) else {
            places.clear();
            for script in group.drain(..) {
                script.append_to(&mut output);
            }
            append_line(&mut output, line);
            continue;
        };
        if started.is_some() {
            // A second run of the same script gets its own place.
            places.remove(name);
        }
        let place = *places.entry(name).or_insert_with(|| {
            group.push(PnpmScript {
                name,
                title: &line[..name.len() + 1],
                body: Vec::new(),
            });
            group.len() - 1
        });
        if started.is_some() {
            group[place].title = line;
        } else {
            append_line(&mut group[place].body, body);
        }
    }
    for script in group {
        script.append_to(&mut output);
    }
    if !text.ends_with(b"\n") || output.ends_with(b"\n\n") {
        output.pop();
    }
    Some(output)
}

struct PnpmScript<'a> {
    name: &'a [u8],
    title: &'a [u8],
    body: Vec<u8>,
}

impl PnpmScript<'_> {
    fn append_to(&self, output: &mut Vec<u8>) {
        if self.body == b"Done\n" {
            output.extend_from_slice(self.name);
            output.extend_from_slice(b": Done\n");
            return;
        }
        append_line(output, self.title);
        for line in super::compact_tools(&self.body).split(is_newline) {
            if !line.trim_ascii().is_empty() {
                append_line(output, line);
            }
        }
    }
}

/// Splits `packages/web build: text` or `packages/web build$ command`, by the
/// mark after the script, into the package with its script and the text.
fn pnpm_line(line: &[u8], mark: u8) -> Option<(&[u8], &[u8])> {
    let package = line.iter().position(|b| *b == b' ')?;
    let script = line[package + 1..].iter().position(|b| *b == b' ');
    let end = script.map_or(line.len(), |len| package + 1 + len);
    let name = line[..end].strip_suffix(&[mark])?;
    (package > 0 && name.len() > package + 1).then(|| (name, line.get(end + 1..).unwrap_or(b"")))
}

/// The task in front of `@acme/web:build: text`.
fn line_task(line: &[u8]) -> Option<&[u8]> {
    let name =
        &line[..find_subslice(line, b": ").or_else(|| line.strip_suffix(b":").map(<[u8]>::len))?];
    let (package, task) = name.split_at(name.iter().position(|byte| *byte == b':')?);
    // `src/a.ts:3:5: error` is a place in a file.
    (!package.is_empty()
        && task.get(1).is_some_and(u8::is_ascii_alphabetic)
        && !name.iter().any(u8::is_ascii_whitespace))
    .then_some(name)
}

/// `web:test: cache miss, executing 1f759d2147c4251e`
fn started_task(line: &[u8]) -> Option<&[u8]> {
    let end = find_subslice(line, b": cache ")?;
    let name = &line[..end];
    (name.contains(&b':')
        && !name.iter().any(u8::is_ascii_whitespace)
        && starts_with_any(
            &line[end + b": cache ".len()..],
            &[b"miss".as_slice(), b"hit", b"bypass"],
        ))
    .then_some(name)
}

fn is_turbo_banner(line: &[u8]) -> bool {
    line.trim_ascii_start()
        .strip_prefix("\u{2022} ".as_bytes())
        .is_some_and(|text| {
            starts_with_any(
                text,
                &[
                    b"turbo ".as_slice(),
                    b"Packages in scope: ",
                    b"Remote caching ",
                ],
            )
        })
}

/// `> @acme/web@1.0.0 test`, which repeats the task's name.
fn is_script_name(line: &[u8]) -> bool {
    line.strip_prefix(b"> ").is_some_and(|text| {
        let mut words = text.split(|byte| *byte == b' ');
        let package = words.next().unwrap_or_default();
        package
            .iter()
            .rposition(|byte| *byte == b'@')
            .is_some_and(|at| at > 0 && package.get(at + 1).is_some_and(u8::is_ascii_digit))
            && words.next().is_some()
            && words.next().is_none()
    })
}
