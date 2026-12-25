use std::collections::HashMap;

use super::super::{append_line, find_subslice, strip_ansi_csi as strip_ansi};
use crate::filters::{is_newline, starts_with_any, trim_ascii_end_space};

/// Paragraphs that read the same on every run. Each ends at a blank line.
const BOILERPLATE: &[&[u8]] = &[
    b"Terraform used the selected providers",
    b"OpenTofu used the selected providers",
    b"Terraform has compared your real infrastructure",
    b"OpenTofu has compared your real infrastructure",
    b"Note: You didn't use the -out option",
    b"You may now begin working with",
    b"If you ever set or change modules",
];

/// The subcommand, looking past `-chdir=DIR`.
pub(super) fn plan_command<'a>(argv: &[&'a [u8]]) -> Option<&'a [u8]> {
    argv.iter()
        .skip(1)
        .copied()
        .find(|argument| !argument.starts_with(b"-chdir"))
}

/// Shortens what Terraform and OpenTofu print for people. Every line it does
/// not know stays; only progress that a later line repeats, fixed advice and
/// layout go.
pub(super) fn compact_plan(input: &[u8]) -> Vec<u8> {
    let input = strip_ansi(input);
    let mut last = HashMap::new();
    for (index, line) in input.split(is_newline).enumerate() {
        if let Some((step, subject, _)) = progress(line) {
            last.insert((step, subject), index);
        }
    }

    let mut output = Vec::with_capacity(input.len() / 2);
    let mut read = 0usize;
    let mut skipping = false;
    let mut heredoc: Option<&[u8]> = None;
    // Columns before the outermost attribute's depth, while inside a listing.
    let mut body: Option<usize> = None;
    let mut unknown = Unknown::default();

    for (index, raw) in input.split(is_newline).enumerate() {
        if let Some(marker) = heredoc {
            append_line(&mut output, raw);
            if raw.trim_ascii_start().starts_with(marker) {
                heredoc = None;
            }
            continue;
        }
        let line = trim_ascii_end_space(raw);
        if line.is_empty() {
            skipping = false;
            continue;
        }
        if skipping {
            continue;
        }
        if let Some((step, subject, done)) = progress(line) {
            if last.get(&(step, subject)) != Some(&index) {
                continue;
            }
            if step == Step::Read && done {
                read += 1;
                continue;
            }
        }
        if read > 0 {
            append_line(&mut output, format!("{read} objects read").as_bytes());
            read = 0;
        }
        if starts_with_any(line, BOILERPLATE) {
            skipping = true;
            continue;
        }
        if let Some(rest) = find_subslice(line, b" has created a lock file ")
            .map(|start| &line[start + b" has created a lock file ".len()..])
        {
            let name = rest.split(|byte| *byte == b' ').next().unwrap_or(rest);
            output.extend_from_slice(b"Created ");
            output.extend_from_slice(name);
            append_line(&mut output, b"; commit it");
            skipping = true;
            continue;
        }
        if line.ends_with(b" will perform the following actions:") {
            continue;
        }
        if starts_with_any(line, &["─".as_bytes(), "╷".as_bytes(), "╵".as_bytes()]) {
            continue;
        }
        if let Some(text) = line.strip_prefix("│".as_bytes()) {
            unknown.finish(&mut output);
            body = None;
            if !text.is_empty() {
                append_line(&mut output, text.strip_prefix(b" ").unwrap_or(text));
            }
            continue;
        }
        if line.starts_with(b"Outputs:") {
            // Output values are laid out for copying, so they stay as they are.
            unknown.finish(&mut output);
            for rest in input.split(is_newline).skip(index) {
                if !rest.is_empty() {
                    append_line(&mut output, rest);
                }
            }
            return output;
        }
        body = match line {
            _ if line.starts_with(b"  # ") || line.starts_with(b"Changes to Outputs:") => Some(1),
            _ if line.starts_with(b"# ") => Some(0),
            _ if matches!(line[0], b' ' | b'}')
                || starts_with_any(
                    line,
                    &[b"-/+ ".as_slice(), b"+/- ", b"resource ", b"data "],
                ) =>
            {
                body
            }
            _ => None,
        };
        let Some(base) = body else {
            unknown.finish(&mut output);
            append_line(&mut output, line);
            continue;
        };
        let (marker, column) = attribute_marker(line);
        let text = &line[column..];
        let depth = (column / 4).saturating_sub(base);
        if marker == b"+"
            && let Some(name) = text.strip_suffix(b" = (known after apply)")
        {
            unknown.add(&mut output, depth, trim_ascii_end_space(name));
            continue;
        }
        unknown.finish(&mut output);
        output.resize(output.len() + depth, b' ');
        if !marker.is_empty() {
            output.extend_from_slice(marker);
            output.push(b' ');
        }
        let text = if marker == b"-" {
            text.strip_suffix(b" -> null").unwrap_or(text)
        } else {
            text
        };
        append_attribute(&mut output, text);
        heredoc = find_subslice(text, b"<<-")
            .or_else(|| find_subslice(text, b"<<~"))
            // `<<-EOT # forces replacement`
            .and_then(|start| text[start + 3..].split(|byte| *byte == b' ').next())
            .filter(|name| !name.is_empty() && name.iter().all(u8::is_ascii_uppercase));
    }
    unknown.finish(&mut output);
    if read > 0 {
        append_line(&mut output, format!("{read} objects read").as_bytes());
    }
    output
}

/// New attributes whose value is not known yet, gathered onto one line.
#[derive(Default)]
struct Unknown {
    depth: Option<usize>,
}

impl Unknown {
    fn add(&mut self, output: &mut Vec<u8>, depth: usize, name: &[u8]) {
        if self.depth == Some(depth) {
            output.extend_from_slice(b", ");
        } else {
            self.finish(output);
            output.resize(output.len() + depth, b' ');
            output.extend_from_slice(b"+ known after apply: ");
            self.depth = Some(depth);
        }
        output.extend_from_slice(name);
    }

    fn finish(&mut self, output: &mut Vec<u8>) {
        if self.depth.take().is_some() {
            output.push(b'\n');
        }
    }
}

/// Splits off the change marker and finds the column where the text starts.
fn attribute_marker(line: &[u8]) -> (&[u8], usize) {
    let indent = line.iter().take_while(|byte| **byte == b' ').count();
    for marker in [b"-/+".as_slice(), b"+/-", b"<=", b"+", b"-", b"~"] {
        if let Some(rest) = line[indent..].strip_prefix(marker)
            && rest.starts_with(b" ")
        {
            return (marker, indent + marker.len() + 1);
        }
    }
    (b"", indent)
}

/// Writes `name = value` without the spaces that line names up.
fn append_attribute(output: &mut Vec<u8>, text: &[u8]) {
    let name = text
        .iter()
        .position(|byte| *byte == b' ')
        .unwrap_or(text.len());
    let rest = text[name..].trim_ascii_start();
    if rest.starts_with(b"= ") {
        output.extend_from_slice(&text[..name]);
        output.push(b' ');
        append_line(output, rest);
    } else {
        append_line(output, text);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Step {
    Read,
    Create,
    Modify,
    Destroy,
    Install,
}

/// What a progress line is about, and whether it reports the end of that step.
fn progress(line: &[u8]) -> Option<(Step, &[u8], bool)> {
    if let Some(rest) = line.strip_prefix(b"- ") {
        for (prefix, done) in [
            (b"Finding latest version of ".as_slice(), false),
            (b"Finding ", false),
            (b"Reusing previous version of ", false),
            (b"Installing ", false),
            (b"Installed ", true),
            (b"Using previously-installed ", true),
        ] {
            if let Some(subject) = rest.strip_prefix(prefix) {
                let end = subject
                    .iter()
                    .position(|byte| *byte == b' ')
                    .unwrap_or(subject.len());
                let subject = &subject[..end];
                return Some((
                    Step::Install,
                    subject.strip_suffix(b"...").unwrap_or(subject),
                    done,
                ));
            }
        }
        return None;
    }
    if line.first() == Some(&b' ') {
        return None;
    }
    let colon = find_subslice(line, b": ")?;
    let (subject, state) = (&line[..colon], &line[colon + 2..]);
    if subject.ends_with(b")") {
        // `NAME (local-exec): text` is what the user's own script printed.
        return None;
    }
    let states: [(&[u8], Step, bool); 14] = [
        (b"Refreshing state...", Step::Read, true),
        (b"Read complete after ", Step::Read, true),
        (b"Reading...", Step::Read, false),
        (b"Still reading...", Step::Read, false),
        (b"Creation complete after ", Step::Create, true),
        (b"Creating...", Step::Create, false),
        (b"Still creating...", Step::Create, false),
        (b"Modifications complete after ", Step::Modify, true),
        (b"Modifying...", Step::Modify, false),
        (b"Still modifying...", Step::Modify, false),
        (b"Destruction complete after ", Step::Destroy, true),
        (b"Destroying...", Step::Destroy, false),
        (b"Still destroying...", Step::Destroy, false),
        (b"Refresh complete after ", Step::Read, true),
    ];
    states
        .iter()
        .find(|(prefix, ..)| state.starts_with(prefix))
        .map(|(_, step, done)| (*step, subject, *done))
}
