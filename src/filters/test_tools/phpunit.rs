use super::strip_ansi;
use crate::filters::is_newline;

/// Shortens the reports of PHPUnit and of Pest, which `artisan test` prints too.
pub(super) fn compact(input: &[u8]) -> Option<Vec<u8>> {
    let pest = compact_pest(input);
    compact_phpunit(pest.as_deref().unwrap_or(input)).or(pest)
}

/// Drops the passed tests of each Pest report with the names of the classes
/// that only have passed tests, and the rules between failures. A run that
/// stopped before its totals stays whole: its last test shows where.
fn compact_pest(input: &[u8]) -> Option<Vec<u8>> {
    super::find_subslice(input, b" assertion")?;
    let input = strip_ansi(input);
    let lines: Vec<&[u8]> = input.split_inclusive(is_newline).collect();
    let mut output = Vec::with_capacity(input.len() / 2);
    let mut index = 0;
    let mut found = false;
    while let Some(start) = lines[index..].iter().position(|line| is_class(line)) {
        let start = index + start;
        let Some(totals) = lines[start..].iter().position(|line| is_pest_totals(line)) else {
            break;
        };
        found = true;
        output.extend(lines[index..start].concat());
        index = start + totals;
        let mut failures = false;
        // The last class and test that passed. Text that starts a line comes
        // from the tests, or from a crash before another run.
        let mut last: [&[u8]; 2] = [b"", b""];
        for line in &lines[start..index] {
            let text = line.trim_ascii();
            if !failures {
                if is_class(line) {
                    let passed = line.starts_with(b"   PASS  ");
                    last = [if passed { line } else { b"" }, b""];
                } else if line.starts_with("  ✓ ".as_bytes()) {
                    last[1] = line;
                } else if !text.is_empty() && !line.starts_with(b" ") {
                    for line in std::mem::take(&mut last) {
                        output.extend_from_slice(line);
                    }
                }
            }
            if text.starts_with("────────".as_bytes()) {
                failures = true;
            } else if failures
                || !(text.is_empty()
                    || line.starts_with("  ✓ ".as_bytes())
                    || line.starts_with(b"   PASS  "))
            {
                output.extend_from_slice(line.trim_ascii_end());
                output.push(b'\n');
            }
        }
        output.extend_from_slice(lines[index]);
        index += 1;
    }
    output.extend(lines[index..].concat());
    found.then_some(output)
}

/// `   PASS  Tests\Unit\RulesTest`
fn is_class(line: &[u8]) -> bool {
    [b"   PASS  ", b"   FAIL  ", b"   WARN  "]
        .iter()
        .any(|state| line.starts_with(*state))
}

/// `  Tests:    1 failed, 615 passed (2042 assertions)`. Pest can add counts.
fn is_pest_totals(line: &[u8]) -> bool {
    line.starts_with(b"  Tests:  ") && super::find_subslice(line, b" assertion").is_some()
}

/// Drops the progress rows, header and blank lines of each PHPUnit or ParaTest
/// report. A run that stopped before its totals stays whole: its last progress
/// row shows where.
fn compact_phpunit(input: &[u8]) -> Option<Vec<u8>> {
    let input = strip_ansi(input);
    let lines: Vec<&[u8]> = input.split_inclusive(is_newline).collect();
    let mut output = Vec::with_capacity(input.len() / 2);
    let mut index = 0;
    let mut found = false;
    while index < lines.len() {
        let totals = is_banner(lines[index])
            .then(|| {
                lines[index + 1..]
                    .iter()
                    .take_while(|line| !is_banner(line))
                    .position(|line| is_totals(line))
            })
            .flatten();
        let Some(totals) = totals else {
            output.extend_from_slice(lines[index]);
            index += 1;
            continue;
        };
        found = true;
        let end = index + 2 + totals;
        for line in &lines[index + 1..end] {
            let text = line.trim_ascii_end();
            if !text.is_empty() && !is_header(text) && !is_progress(text) {
                output.extend_from_slice(line);
            }
        }
        index = end;
    }
    found.then_some(output)
}

fn is_banner(line: &[u8]) -> bool {
    line.trim_ascii_end()
        .ends_with(b" by Sebastian Bergmann and contributors.")
}

fn is_totals(line: &[u8]) -> bool {
    let line = line.trim_ascii_end();
    line.starts_with(b"OK (") && line.ends_with(b")")
        || line.starts_with(b"Tests: ") && super::find_subslice(line, b", Assertions: ").is_some()
        || line == b"No tests executed!"
}

fn is_header(line: &[u8]) -> bool {
    line.starts_with(b"Runtime:  ")
        || line.starts_with(b"Configuration: ")
        || line.starts_with(b"Time: ") && super::find_subslice(line, b", Memory: ").is_some()
}

/// `..S..  65 / 836 (  7%)`
fn is_progress(line: &[u8]) -> bool {
    let marks = line
        .iter()
        .take_while(|byte| b".FEWRSIDN".contains(byte))
        .count();
    let counts = &line[marks..];
    marks > 0
        && counts.starts_with(b" ")
        && counts.ends_with(b"%)")
        && counts.contains(&b'/')
        && counts
            .iter()
            .all(|byte| byte.is_ascii_digit() || b" /(%)".contains(byte))
}
