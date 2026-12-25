use crate::filters::{is_newline, starts_with_any};

pub(super) fn matches_js_test(input: &[u8]) -> bool {
    matches_mocha(input) || matches_node_test(input)
}

fn matches_mocha(input: &[u8]) -> bool {
    has_number_summary_line(input, b" passing") || has_number_summary_line(input, b" failing")
}

/// Reports whether any trimmed line is a mocha `N <marker>` summary. Only the
/// lines that contain `marker` are inspected, so input without it costs one
/// substring search instead of a search per line.
fn has_number_summary_line(input: &[u8], marker: &[u8]) -> bool {
    let mut from = 0;
    while let Some(found) = find_subslice(&input[from..], marker) {
        let at = from + found;
        let start = input[..at]
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(0, |newline| newline + 1);
        let end = input[at..]
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(input.len(), |newline| at + newline);
        if is_number_summary(strip_ansi(&input[start..end]).trim_ascii(), marker) {
            return true;
        }
        from = end;
    }
    false
}

fn matches_node_test(input: &[u8]) -> bool {
    // Every match needs one of these totals, so input without them skips the
    // per-line scan.
    if find_subslice(input, b"# tests ").is_none()
        && find_subslice(input, "\u{2139} tests ".as_bytes()).is_none()
    {
        return false;
    }
    let mut has_tests = false;
    let mut has_result = false;
    for line in input.split(is_newline) {
        let line = strip_ansi(line);
        let line = line.trim_ascii();
        let total = node_total(line);
        has_tests |= total.is_some_and(|total| total.starts_with(b"tests "));
        has_result |= total
            .is_some_and(|total| total.starts_with(b"fail ") || total.starts_with(b"pass "))
            || line.starts_with(b"not ok ")
            || starts_with_unicode_failure(line);
    }
    has_tests && has_result
}

/// The text after the marker that starts a total: `#` in TAP output and
/// `ℹ` in the readable report.
fn node_total(line: &[u8]) -> Option<&[u8]> {
    line.strip_prefix(b"# ")
        .or_else(|| line.strip_prefix("\u{2139} ".as_bytes()))
}

pub(super) fn apply_js_test(stdout: &[u8], stderr: &[u8]) -> Option<Vec<u8>> {
    let output = if matches_node_test(stdout) || matches_node_test(stderr) {
        [compact_node_test(stdout), compact_node_test(stderr)].concat()
    } else {
        [compact_mocha(stdout, false), compact_mocha(stderr, false)].concat()
    };
    let output = without_script_command(&output);
    (!output.is_empty()).then_some(output)
}

/// Compacts the output of a command that failed or did more than test, so its
/// other lines matter even when no test failed.
pub(super) fn compact_js_test(input: &[u8]) -> Vec<u8> {
    if matches_node_test(input) {
        compact_node_test(input)
    } else if matches_mocha(input) {
        compact_mocha(input, true)
    } else {
        input.to_vec()
    }
}

/// Drops passing tests and keeps every other line, such as what a test printed.
/// The names of the groups help only when a test failed.
fn compact_mocha(input: &[u8], keep_groups: bool) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let keep_groups = keep_groups || has_number_summary_line(input, b" failing");
    let lines: Vec<_> = input.split(is_newline).map(strip_ansi).collect();
    for (index, line) in lines.iter().enumerate() {
        let line = line.trim_ascii_end();
        let text = line.trim_ascii_start();
        if [b" passing".as_slice(), b" failing", b" pending"]
            .iter()
            .any(|marker| is_number_summary(text, marker))
        {
            append_line(&mut output, text);
        } else if !text.is_empty()
            && !starts_with_unicode_pass(text)
            && !is_dependency_frame(text)
            && (keep_groups || !is_dots(text) && !is_group(&lines[index..]))
        {
            append_line(&mut output, line);
        }
    }
    output
}

/// The progress of the `dot` reporter.
fn is_dots(text: &[u8]) -> bool {
    text.chunks(3).all(|mark| mark == "\u{2024}".as_bytes())
}

/// Whether the first line names a group: each line below it is indented more,
/// up to a test.
fn is_group(lines: &[std::borrow::Cow<'_, [u8]>]) -> bool {
    let mut indent = 0;
    for line in lines {
        let text = line.trim_ascii_start();
        if text.is_empty() {
            continue;
        }
        let deeper = line.len() - text.len();
        if deeper <= indent {
            return false;
        }
        if indent > 0 && (starts_with_unicode_pass(text) || text.starts_with(b"- ")) {
            return true;
        }
        indent = deeper;
    }
    false
}

/// Drops passing tests, totals of zero and Node's own stack frames.
fn compact_node_test(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let lines: Vec<_> = input.split(is_newline).map(strip_ansi).collect();
    let mut index = 0;
    while let Some(line) = lines.get(index) {
        let line = line.trim_ascii_end();
        let text = line.trim_ascii_start();
        index += 1;
        if text.starts_with(b"ok ") {
            let details = &lines[index..];
            if details
                .first()
                .is_some_and(|line| line.trim_ascii() == b"---")
                && let Some(end) = details
                    .iter()
                    .take_while(|line| !line.trim_ascii().starts_with(b"ok "))
                    .position(|line| line.trim_ascii() == b"...")
            {
                index += end + 1;
            }
            // A skipped or planned test also counts as ok.
            if find_subslice(text, b" # ").is_none() {
                continue;
            }
        } else if let Some(total) = node_total(line)
            && is_node_total(total)
        {
            if total.ends_with(b" 0") && total != b"fail 0"
                || starts_with_any(total, &[b"suites ".as_slice(), b"duration_ms "])
            {
                continue;
            }
        } else if text.is_empty()
            || starts_with_unicode_pass(text)
            || is_node_progress(text)
            || is_dependency_frame(text)
            || is_node_yaml_frame(text)
            || line
                .strip_prefix(b"# ")
                .is_some_and(|rule| rule.iter().all(|byte| *byte == b'-'))
        {
            continue;
        }
        append_line(&mut output, line);
    }
    output
}

fn is_node_total(total: &[u8]) -> bool {
    let Some(space) = total.iter().position(|byte| *byte == b' ') else {
        return false;
    };
    matches!(
        &total[..space],
        b"tests"
            | b"suites"
            | b"pass"
            | b"fail"
            | b"cancelled"
            | b"skipped"
            | b"todo"
            | b"duration_ms"
    ) && total[space + 1..]
        .iter()
        .all(|byte| byte.is_ascii_digit() || *byte == b'.')
}

fn is_node_progress(text: &[u8]) -> bool {
    starts_with_any(
        text,
        &[
            b"TAP version ".as_slice(),
            b"# Subtest: ",
            b"1..",
            b"duration_ms: ",
            b"type: '",
            "\u{25b6} ".as_bytes(),
        ],
    )
}

/// `Test.run (node:internal/test_runner/test:1047:25)`: TAP output lists stack
/// frames without `at`.
fn is_node_yaml_frame(text: &[u8]) -> bool {
    text.ends_with(b")")
        && find_subslice(text, b" (node:").is_some_and(|start| {
            !text[..start]
                .strip_prefix(b"async ")
                .unwrap_or(&text[..start])
                .contains(&b' ')
        })
}

fn is_number_summary(line: &[u8], marker: &[u8]) -> bool {
    let Some(position) = find_subslice(line, marker) else {
        return false;
    };
    if position == 0 || !line[..position].iter().all(u8::is_ascii_digit) {
        return false;
    }
    let after = &line[position + marker.len()..];
    after.is_empty() || (after.len() >= 2 && after[0] == b' ' && after[1] == b'(')
}

fn starts_with_unicode_pass(line: &[u8]) -> bool {
    line.starts_with("✔ ".as_bytes()) || line.starts_with("✓ ".as_bytes())
}

fn starts_with_unicode_failure(line: &[u8]) -> bool {
    line.starts_with("✖ ".as_bytes()) || line.starts_with("✕ ".as_bytes())
}

use super::jest::{is_dependency_frame, without_script_command};
use super::{append_line, find_subslice, strip_ansi};

#[cfg(test)]
mod tests {
    use super::*;

    /// The per-line scans the whole-input searches replace.
    fn matches_mocha_per_line(input: &[u8]) -> bool {
        input.split(|byte| *byte == b'\n').any(|line| {
            let line = line.trim_ascii();
            is_number_summary(line, b" passing") || is_number_summary(line, b" failing")
        })
    }

    fn matches_node_test_per_line(input: &[u8]) -> bool {
        let mut has_tests = false;
        let mut has_result = false;
        for line in input.split(|byte| *byte == b'\n') {
            let line = line.trim_ascii();
            let total = |name: &str| {
                line.starts_with(format!("# {name} ").as_bytes())
                    || line.starts_with(format!("\u{2139} {name} ").as_bytes())
            };
            has_tests |= total("tests");
            has_result |= total("fail")
                || total("pass")
                || line.starts_with(b"not ok ")
                || starts_with_unicode_failure(line);
        }
        has_tests && has_result
    }

    #[test]
    fn js_matchers_match_per_line_scans() {
        const PIECES: [&[u8]; 14] = [
            b"3",
            b"12",
            b" passing",
            b" failing",
            b" (4ms)",
            b"x",
            b" ",
            b"\n",
            b"# tests ",
            b"# pass ",
            "\u{2139} tests ".as_bytes(),
            "\u{2139} fail ".as_bytes(),
            b"not ok ",
            "\u{2716} ".as_bytes(),
        ];
        let mut state = 0x853c_49e6_748f_ea9b_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..50_000 {
            let input: Vec<u8> = (0..next() % 12)
                .flat_map(|_| {
                    PIECES[(next() % PIECES.len() as u64) as usize]
                        .iter()
                        .copied()
                })
                .collect();
            assert_eq!(
                matches_mocha(&input),
                matches_mocha_per_line(&input),
                "{input:?}"
            );
            assert_eq!(
                matches_node_test(&input),
                matches_node_test_per_line(&input),
                "{input:?}"
            );
        }
    }
}
