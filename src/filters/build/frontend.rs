use crate::filters::{is_blank, is_newline, starts_with_any};

#[derive(Debug)]
struct AssetEntry {
    bytes: usize,
    line: Vec<u8>,
}

#[derive(Default)]
struct AssetSummary {
    count: usize,
    top: Vec<AssetEntry>,
}

impl AssetSummary {
    fn add(&mut self, line: &[u8], bytes: usize) {
        self.count += 1;
        let without_map = find_subslice(line, b"\xe2\x94\x82 map:")
            .map_or(line, |index| trim_ascii_end(&line[..index]));
        let line = compact_spaces(strip_build_prefix(without_map).trim_ascii_end());
        let index = self
            .top
            .iter()
            .position(|entry| bytes > entry.bytes)
            .unwrap_or(self.top.len());
        self.top.insert(index, AssetEntry { bytes, line });
        self.top.truncate(5);
    }

    fn write(&self, output: &mut Vec<u8>) {
        if self.count == 0 {
            return;
        }
        // A summary of a list that is complete adds nothing.
        if self.count == self.top.len() {
            for entry in &self.top {
                append_line(output, &entry.line);
            }
            return;
        }
        output.extend_from_slice(b"assets x");
        output.extend_from_slice(self.count.to_string().as_bytes());
        output.extend_from_slice(b"; largest:\n");
        for entry in &self.top {
            output.extend_from_slice(b"- ");
            append_line(output, &entry.line);
        }
    }
}

pub(super) fn compact_build_output(stdout: &[u8], stderr: &[u8]) -> Vec<u8> {
    if stdout.is_empty() && stderr.is_empty() {
        return Vec::new();
    }
    let mut output = Vec::with_capacity(stdout.len() + stderr.len());
    let mut assets = AssetSummary::default();
    let mut kept_lines = 0usize;
    for input in [stdout, stderr] {
        scan_build_output(input, &mut output, &mut assets, &mut kept_lines);
    }
    assets.write(&mut output);
    if kept_lines == 0 && assets.count == 0 {
        return b"build complete\n".to_vec();
    }
    head_tail(output, 120, 80)
}

/// Sums up the lists of chunks that Vite prints in the output of a script. Every
/// other line stays, so other tools can run before and after the build.
pub(super) fn sum_up_vite_chunks(input: &[u8]) -> Option<Vec<u8>> {
    /// A shorter list is not much longer than its summary.
    const SHORT: usize = 7;
    find_subslice(input, b"\xe2\x94\x82 gzip:")?;
    let lines: Vec<_> = input.split_inclusive(is_newline).collect();
    let chunk = |raw: &[u8]| {
        let line = strip_ansi(raw);
        vite_asset_size_bytes(&line).map(|bytes| (line.to_vec(), bytes))
    };
    let mut output = Vec::with_capacity(input.len() / 2);
    let mut found = false;
    let mut index = 0;
    while index < lines.len() {
        let chunks: Vec<_> = lines[index..]
            .iter()
            .map_while(|line| chunk(line))
            .collect();
        if chunks.len() > SHORT {
            let mut assets = AssetSummary::default();
            for (line, bytes) in &chunks {
                assets.add(trim_ascii(line), *bytes);
            }
            assets.write(&mut output);
            found = true;
        } else {
            output.extend(lines[index..index + chunks.len()].concat());
        }
        index += chunks.len();
        if let Some(line) = lines.get(index) {
            output.extend_from_slice(line);
            index += 1;
        }
    }
    found.then_some(output)
}

fn scan_build_output(
    input: &[u8],
    output: &mut Vec<u8>,
    assets: &mut AssetSummary,
    kept_lines: &mut usize,
) {
    if input.is_empty() {
        return;
    }
    let mut previous_blank = false;
    for raw in input.split(is_newline) {
        let clean = strip_ansi(raw);
        let trimmed = trim_ascii_end(&clean);
        if trimmed.is_empty() {
            if !previous_blank && *kept_lines > 0 {
                output.push(b'\n');
                previous_blank = true;
            }
            continue;
        }
        let body = trim_ascii_start(trimmed);
        if should_drop_build_output(body) || is_webpack_built_module_line(body) {
            continue;
        }
        if let Some(bytes) = asset_size_bytes(body) {
            assets.add(body, bytes);
            continue;
        }
        append_line(output, trimmed);
        *kept_lines += 1;
        previous_blank = false;
    }
}

fn should_drop_build_output(line: &[u8]) -> bool {
    if line.ends_with(b" packages in scope") || is_script_header(line) {
        return true;
    }
    // Node.js also warns about leaks and unsafe settings this way.
    if line.starts_with(b"(node:") {
        return contains_any(line, &[b"DeprecationWarning: ", b"ExperimentalWarning: "]);
    }
    starts_with_any(
        line,
        &[
            b"cache hit, replaying logs ".as_slice(),
            b"cache miss, executing ",
            b"(Use `node --trace-",
            b"transforming...",
            b"rendering chunks (",
            b"computing gzip size (",
            b"Creating an optimized production build",
            b"info  - Linting",
            b"\xe2\x84\xb9 vite v",
            b"\xe2\x84\xb9 rendering chunks",
            b"\xe2\x84\xb9 computing gzip size",
            b"Duration:",
        ],
    )
}

fn is_script_header(line: &[u8]) -> bool {
    let Some(body) = line.strip_prefix(b"> ") else {
        return false;
    };
    find_subslice(body, b"@").is_some() && body.contains(&b' ')
        || [
            b"vite ".as_slice(),
            b"next ",
            b"nuxt ",
            b"webpack ",
            b"npm ",
            b"pnpm ",
            b"yarn ",
            b"bun ",
        ]
        .iter()
        .any(|prefix| body.starts_with(prefix))
}

fn asset_size_bytes(line: &[u8]) -> Option<usize> {
    vite_asset_size_bytes(line).or_else(|| webpack_asset_size_bytes(line))
}

fn vite_asset_size_bytes(line: &[u8]) -> Option<usize> {
    let marker = find_subslice(line, b"\xe2\x94\x82 gzip:")?;
    let before = strip_build_prefix(trim_ascii(&line[..marker]));
    let mut tokens = before.split(is_blank).filter(|token| !token.is_empty());
    let mut previous = None;
    let mut current = None;
    for token in &mut tokens {
        previous = current;
        current = Some(token);
    }
    parse_size_bytes(previous?, current?)
}

fn webpack_asset_size_bytes(line: &[u8]) -> Option<usize> {
    let mut tokens = line.split(is_blank).filter(|token| !token.is_empty());
    if tokens.next()? != b"asset" {
        return None;
    }
    tokens.next()?;
    parse_size_bytes(tokens.next()?, tokens.next()?)
}

fn is_webpack_built_module_line(line: &[u8]) -> bool {
    find_subslice(line, b"[built]").is_some() && find_subslice(line, b"[code generated]").is_some()
}

fn parse_size_bytes(number: &[u8], unit: &[u8]) -> Option<usize> {
    let multiplier = if unit.eq_ignore_ascii_case(b"B")
        || unit.eq_ignore_ascii_case(b"byte")
        || unit.eq_ignore_ascii_case(b"bytes")
    {
        1u64
    } else if unit.eq_ignore_ascii_case(b"kB") || unit == b"KiB" {
        1024
    } else if unit.eq_ignore_ascii_case(b"MB") || unit == b"MiB" {
        1024 * 1024
    } else if unit.eq_ignore_ascii_case(b"GB") || unit == b"GiB" {
        1024 * 1024 * 1024
    } else {
        return None;
    };
    let mut whole = 0u64;
    let mut fraction = 0u64;
    let mut scale = 1u64;
    let mut saw_digit = false;
    let mut saw_dot = false;
    for byte in number {
        if *byte == b',' {
            continue;
        }
        if *byte == b'.' {
            if saw_dot {
                return None;
            }
            saw_dot = true;
            continue;
        }
        if !byte.is_ascii_digit() {
            return None;
        }
        saw_digit = true;
        let digit = u64::from(*byte - b'0');
        if saw_dot {
            if scale < 1_000_000 {
                fraction = fraction.checked_mul(10)?.checked_add(digit)?;
                scale = scale.checked_mul(10)?;
            }
        } else {
            whole = whole.checked_mul(10)?.checked_add(digit)?;
        }
    }
    if !saw_digit {
        return None;
    }
    let whole_bytes = whole.checked_mul(multiplier)?;
    let fraction_bytes = fraction.checked_mul(multiplier)? / scale;
    usize::try_from(whole_bytes.checked_add(fraction_bytes)?).ok()
}

fn strip_build_prefix(line: &[u8]) -> &[u8] {
    let line = trim_ascii(line);
    line.strip_prefix(b"\xe2\x84\xb9 ").map_or(line, trim_ascii)
}

fn compact_spaces(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let mut in_space = false;
    for byte in input {
        if matches!(byte, b' ' | b'\t') {
            in_space = true;
        } else {
            if in_space && !output.is_empty() {
                output.push(b' ');
            }
            output.push(*byte);
            in_space = false;
        }
    }
    output
}

fn head_tail(data: Vec<u8>, head_lines: usize, tail_lines: usize) -> Vec<u8> {
    let newline_count = data.iter().filter(|byte| **byte == b'\n').count();
    let line_count = newline_count + usize::from(!data.is_empty() && !data.ends_with(b"\n"));
    if line_count <= head_lines + tail_lines {
        return data;
    }
    let omitted = line_count - head_lines - tail_lines;
    let head_end = byte_after_lines(&data, head_lines);
    let tail_start = byte_after_lines(&data, line_count - tail_lines);
    let mut output = Vec::with_capacity(data.len());
    output.extend_from_slice(&data[..head_end]);
    output.extend_from_slice(b"(tapas: omitted ");
    output.extend_from_slice(omitted.to_string().as_bytes());
    output.extend_from_slice(b" relevant lines; rerun with tapas --raw)\n");
    output.extend_from_slice(&data[tail_start..]);
    output
}

pub(super) fn matches_build_compact(stdout: &[u8], stderr: &[u8]) -> bool {
    [stdout, stderr]
        .into_iter()
        .flat_map(|input| input.split(is_newline))
        .map(strip_ansi)
        .any(|line| {
            line.starts_with(b"Build Summary: ") || classify_build_line(&line) != BuildLine::Other
        })
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum BuildLine {
    CargoProgress,
    CargoCheckProgress,
    CargoFetch,
    CargoVerboseInvocation,
    MakeProgress,
    NinjaProgress(usize),
    GoProgress,
    Kept,
    Other,
}

fn is_cargo_fetch(line: &[u8]) -> bool {
    line == b"    Updating crates.io index"
        || starts_with_any(
            line,
            &[
                b" Downloading crates ...".as_slice(),
                b"  Downloaded ",
                b"    Blocking waiting for file lock on ",
            ],
        )
}

pub(super) fn classify_build_line(line: &[u8]) -> BuildLine {
    if line.is_empty() {
        return BuildLine::Other;
    }
    if line.starts_with(b"   Compiling ") {
        return BuildLine::CargoProgress;
    }
    if line.starts_with(b"    Checking ") {
        return BuildLine::CargoCheckProgress;
    }
    if is_cargo_fetch(line) {
        return BuildLine::CargoFetch;
    }
    if line.starts_with(b"     Running `rustc ") {
        return BuildLine::CargoVerboseInvocation;
    }
    if line.starts_with(b"go build:") {
        return BuildLine::GoProgress;
    }
    if let Some(completed) = ninja_completed(line) {
        return BuildLine::NinjaProgress(completed);
    }
    if starts_with_any(
        line,
        &[
            b"gcc ".as_slice(),
            b"g++ ",
            b"cc ",
            b"clang ",
            b"clang++ ",
            b"CC ",
            b"CXX ",
            b"LD ",
            b"LINK ",
            b"AR ",
        ],
    ) {
        return BuildLine::MakeProgress;
    }
    if contains_any(line, &[b"error:".as_slice(), b"error[", b"ERROR", b"FAIL"])
        || contains_any(line, &[b"warning:".as_slice(), b"WARN"])
    {
        return BuildLine::Kept;
    }
    BuildLine::Other
}
use super::exact::{strip_ansi, trim_ascii};
use super::native::ninja_completed;
use super::{
    append_line, byte_after_lines, contains_any, find_subslice, trim_ascii_end, trim_ascii_start,
};
