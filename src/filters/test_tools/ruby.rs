use super::super::{append_line, find_subslice, is_newline};
use super::strip_ansi;

/// Shortens the Minitest and RSpec runs in the output of any command. Drops
/// only what they print about examples that passed or that the report repeats.
pub(super) fn compact_in_script(input: &[u8]) -> Option<Vec<u8>> {
    let input = strip_ansi(input);
    let text = input.strip_suffix(b"\n").unwrap_or(&input);
    let lines: Vec<&[u8]> = text.split(is_newline).collect();
    let mut dropped = vec![false; lines.len()];
    let mut run = 0;
    for (index, line) in lines.iter().enumerate() {
        if find_subslice(line, b" runs, ").is_some()
            && find_subslice(line, b" assertions, ").is_some()
        {
            drop_minitest(&lines[run..index], &mut dropped[run..index]);
            run = index + 1;
        } else if let Some(examples) = example_count(line) {
            drop_rspec(&lines[run..index], &mut dropped[run..index], examples);
            run = index + 1;
        } else if run > 0 && *line == b"You have skipped tests. Run with --verbose for details." {
            dropped[index] = true;
        }
    }
    if !dropped.contains(&true) {
        return None;
    }
    let mut output = Vec::with_capacity(input.len());
    let mut blank = false;
    for (line, _) in lines.iter().zip(dropped).filter(|(_, dropped)| !dropped) {
        // The dropped lines had blank lines around them.
        if !(blank && line.is_empty()) {
            append_line(&mut output, line);
        }
        blank = line.is_empty();
    }
    Some(output)
}

fn drop_minitest(lines: &[&[u8]], dropped: &mut [bool]) {
    let Some(start) = lines.iter().rposition(|line| *line == b"# Running:") else {
        return;
    };
    let Some(end) = lines[start..]
        .iter()
        .position(|line| line.starts_with(b"Finished in "))
    else {
        return;
    };
    dropped[start] = true;
    for index in start + 1..start + end {
        let line = lines[index];
        // With `-v`, a row is `UserTest#test_name = 0.01 s = .`
        dropped[index] = !line.is_empty() && line.iter().all(|byte| b".FES".contains(byte))
            || line.ends_with(b" s = .") && line.contains(&b'#');
    }
}

fn drop_rspec(lines: &[&[u8]], dropped: &mut [bool], examples: usize) {
    let Some(finished) = lines
        .iter()
        .rposition(|line| line.starts_with(b"Finished in "))
    else {
        return;
    };
    let report = lines[..finished]
        .iter()
        .position(|line| *line == b"Failures:" || line.starts_with(b"Pending:"))
        .unwrap_or(finished);
    let lines = &lines[..report];
    let is_progress =
        |line: &[u8]| !line.is_empty() && line.iter().all(|byte| b".F*".contains(byte));
    let marks: usize = lines
        .iter()
        .filter(|line| is_progress(line))
        .map(|line| line.len())
        .sum();
    if marks > 0 {
        for (line, dropped) in lines.iter().zip(dropped) {
            *dropped = marks <= examples && is_progress(line);
        }
        return;
    }
    let Some(start) = outline_start(lines, examples) else {
        return;
    };
    for index in start..report {
        dropped[index] = indent(lines[index]) > 0
            || is_constant(lines[index])
                && lines.get(index + 1).is_some_and(|next| indent(next) == 2);
    }
}

/// Finds the first line of the outline that the documentation format prints,
/// which ends where the report starts. The outline has one innermost line for
/// each example. With any other number of them, something else printed indented
/// text, and the two cannot be told apart.
fn outline_start(lines: &[&[u8]], examples: usize) -> Option<usize> {
    let mut found = 0;
    let mut below = 0;
    for (index, line) in lines.iter().enumerate().rev() {
        if line.trim_ascii().is_empty() {
            continue;
        }
        let depth = indent(line);
        if depth == 0 {
            if found == examples && below == 2 {
                let above = index.checked_sub(1).map_or(0, |above| indent(lines[above]));
                // `env:` starts the variables of a job step.
                return (above == 0 && !line.ends_with(b":")).then_some(index);
            }
        } else if !depth.is_multiple_of(2) {
            return None;
        } else {
            if depth >= below {
                found += 1;
            } else if depth + 2 != below {
                return None;
            }
            if found > examples {
                return None;
            }
            below = depth;
        }
    }
    None
}

fn indent(line: &[u8]) -> usize {
    line.iter().take_while(|byte| **byte == b' ').count()
}

/// `Users::ApiController`, the heading of its examples.
fn is_constant(line: &[u8]) -> bool {
    line.first().is_some_and(u8::is_ascii_uppercase)
        && line
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_:".contains(byte))
}

/// `697 examples, 1 failure`
fn example_count(line: &[u8]) -> Option<usize> {
    let digits = line.iter().take_while(|byte| byte.is_ascii_digit()).count();
    let rest = &line[digits..];
    (rest.starts_with(b" example, ") || rest.starts_with(b" examples, "))
        .then(|| std::str::from_utf8(&line[..digits]).ok()?.parse().ok())
        .flatten()
}
