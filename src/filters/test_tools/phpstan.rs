//! PHPStan prints a table for each file and pads every line to the widest one.

use super::{append_line, find_subslice, strip_ansi, tsc};
use crate::filters::is_newline;

/// Names each file, repeated message and repeated tip once. A table that ends
/// before its closing rule stays as it is.
pub(super) fn compact(input: &[u8]) -> Option<Vec<u8>> {
    find_subslice(input, b"  Line   ")?;
    let input = strip_ansi(input);
    let lines: Vec<_> = input
        .split(is_newline)
        .map(<[u8]>::trim_ascii_end)
        .collect();
    let mut output = Vec::with_capacity(input.len() / 2);
    let mut findings = Vec::new();
    let mut tips: Vec<Tip> = Vec::new();
    let mut found = false;
    let mut index = 0;
    while index < lines.len() {
        if let Some(length) = read_table(&lines[index..], &mut findings, &mut tips) {
            found = true;
            index += length;
            continue;
        }
        let line = lines[index];
        index += 1;
        if line.is_empty() && !findings.is_empty() || is_progress(line) {
            continue;
        }
        write_findings(&mut findings, &mut tips, &mut output);
        // Splitting leaves an empty part after the last line.
        if index < lines.len() || !line.is_empty() {
            append_line(&mut output, line);
        }
    }
    write_findings(&mut findings, &mut tips, &mut output);
    found.then_some(output)
}

/// A tip and the findings that have it.
type Tip = (Vec<u8>, Vec<usize>);

/// Writes a tip that several findings have once, below all of them.
fn write_findings(findings: &mut Vec<tsc::Diagnostic>, tips: &mut Vec<Tip>, output: &mut Vec<u8>) {
    for (tip, places) in tips.iter() {
        if let [finding] = places.as_slice() {
            let message = &mut findings[*finding].message;
            message.extend_from_slice(b"\n  ");
            message.extend_from_slice(tip);
        }
    }
    tsc::emit(findings, output);
    findings.clear();
    for (tip, places) in tips.drain(..) {
        if places.len() > 1 {
            append_line(output, &tip);
        }
    }
}

#[derive(PartialEq)]
enum Part {
    Message,
    Identifier,
    Tip,
}

/// Reads the table of one file and tells how many lines it has.
fn read_table(
    lines: &[&[u8]],
    findings: &mut Vec<tsc::Diagnostic>,
    tips: &mut Vec<Tip>,
) -> Option<usize> {
    let rule = *lines.first()?;
    let (start, width) = columns(rule)?;
    let mut file = Vec::new();
    let mut last = lines.get(1)?.strip_prefix(b"  Line ")?.trim_ascii();
    let is_rule = |line: &&[u8]| *line == rule;
    let header = 2 + lines[2..].iter().take(4).position(is_rule)?;
    // Only a word that is longer than the column is cut, inside a name.
    let is_cut = |text: &[u8], rest: &[u8]| {
        text.len() == width
            && !text.contains(&b' ')
            && !matches!(text.last(), Some(b')' | b'.' | b',' | b';' | b':'))
            && !rest.starts_with(b"(")
    };
    for rest in &lines[2..header] {
        let rest = rest.trim_ascii();
        file.extend_from_slice(last);
        if !is_cut(last, rest) {
            file.push(b' ');
        }
        last = rest;
    }
    file.extend_from_slice(last);
    // Other programs print tables with a column `Line` too.
    if !file.contains(&b'.') && !file.contains(&b'/') {
        return None;
    }
    // A trait is checked once for each class that uses it.
    let context = find_subslice(&file, b" (in context of ").map(|start| file.split_off(start));
    let rows = &lines[header + 1..];
    let rows = &rows[..rows.iter().position(is_rule)?];

    let mut table: Vec<(tsc::Diagnostic, Vec<u8>)> = Vec::new();
    let mut part = Part::Identifier;
    let mut above: &[u8] = b"";
    for row in rows {
        let (number, text) = row.split_at_checked(start)?;
        let number = number.trim_ascii();
        if !number.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let identifier = text.strip_prefix("🪪".as_bytes());
        let tip = text.strip_prefix("💡".as_bytes());
        // A finding about the whole file has no line number. It starts after an
        // identifier, or where its first word fits on the line above.
        let word = text.split(|byte| *byte == b' ').next().unwrap_or(text);
        let is_new = part == Part::Identifier
            || columns_of(above) + 1 + columns_of(word) <= width
                && !["•", "- ", "http"]
                    .iter()
                    .any(|start| text.starts_with(start.as_bytes()));
        if !number.is_empty() || is_new && identifier.is_none() && tip.is_none() {
            table.push((
                tsc::Diagnostic {
                    file: file.clone(),
                    position: number.to_vec(),
                    message: text.to_vec(),
                },
                Vec::new(),
            ));
            part = Part::Message;
        } else {
            let (finding, advice) = table.last_mut()?;
            if let Some(identifier) = identifier {
                finding.message.extend_from_slice(b" [");
                finding.message.extend_from_slice(identifier.trim_ascii());
                finding.message.push(b']');
                part = Part::Identifier;
            } else if let Some(tip) = tip {
                advice.extend_from_slice(tip.trim_ascii());
                part = Part::Tip;
            } else {
                let target = if part == Part::Tip {
                    advice
                } else {
                    &mut finding.message
                };
                if !is_cut(above, text) && !target.is_empty() {
                    target.push(b' ');
                }
                target.extend_from_slice(text);
            }
        }
        above = text;
    }
    for (mut finding, advice) in table {
        finding
            .message
            .extend_from_slice(context.as_deref().unwrap_or_default());
        if let Some((_, places)) = tips.iter_mut().find(|(tip, _)| *tip == advice) {
            places.push(findings.len());
        } else if !advice.is_empty() {
            tips.push((advice, vec![findings.len()]));
        }
        findings.push(finding);
    }
    Some(header + 1 + rows.len() + 1)
}

/// How many columns a text takes. An emoji in front of a tip takes two.
fn columns_of(text: &[u8]) -> usize {
    String::from_utf8_lossy(text)
        .chars()
        .map(|letter| 1 + usize::from(letter > '\u{1f000}'))
        .sum()
}

/// Finds where the text starts below ` ------ -----------`, and how wide it is.
fn columns(rule: &[u8]) -> Option<(usize, usize)> {
    let rule = rule.strip_prefix(b" ")?;
    let gap = rule.iter().position(|byte| *byte == b' ')?;
    let (first, second) = (&rule[..gap], &rule[gap + 1..]);
    let is_rule = |part: &[u8]| part.len() > 4 && part.iter().all(|byte| *byte == b'-');
    (is_rule(first) && is_rule(second)).then(|| (first.len() + 3, second.len() - 2))
}

/// ` 860/1228 [▓▓▓▓░░]  70%`
fn is_progress(line: &[u8]) -> bool {
    let line = line.trim_ascii_start();
    line.first().is_some_and(u8::is_ascii_digit)
        && (find_subslice(line, "[▓".as_bytes()).is_some()
            || find_subslice(line, "[░".as_bytes()).is_some())
}
