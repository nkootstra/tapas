use super::{
    RecognizedStream, classify_golangci_lint, classify_mypy, classify_pyright, classify_ruff,
    golangci_lint, mypy, ruff,
};
use crate::filters::{is_newline, strip_ansi_csi};

/// A linter that ends its report with a count.
struct Linter {
    /// Whether the report starts on this line. Gets the next line as well.
    starts: fn(&[u8], &[u8]) -> bool,
    ends: fn(&[u8]) -> bool,
    classify: fn(&[u8]) -> Option<RecognizedStream>,
}

const LINTERS: [Linter; 4] = [
    Linter {
        starts: ruff::starts_report,
        ends: |line| count_before(line, b"Found ", &[b" error.", b" errors."]),
        classify: classify_ruff,
    },
    Linter {
        starts: |line, _| mypy::diagnostic(line).is_some(),
        ends: |line| {
            line.ends_with(b")")
                && line
                    .split(|byte| *byte == b'(')
                    .next()
                    .is_some_and(|count| count_before(count, b"Found ", &[b" file ", b" files "]))
        },
        classify: classify_mypy,
    },
    Linter {
        starts: |line, _| golangci_lint::diagnostic(line).is_some(),
        ends: golangci_lint::is_summary,
        classify: classify_golangci_lint,
    },
    Linter {
        starts: |line, next| {
            line.starts_with(b"/")
                && next
                    .strip_prefix(b"  ")
                    .and_then(|next| next.strip_prefix(line))
                    .is_some_and(|rest| rest.starts_with(b":"))
        },
        ends: |line| count_before(line, b"", &[b" information", b" informations"]),
        classify: classify_pyright,
    },
];

/// Shortens the reports of linters in the output of a script. A report that
/// holds a line its linter does not print stays as it is.
pub(in crate::filters) fn compact_lint_reports(input: &[u8]) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    let mut starts = [None; LINTERS.len()];
    let mut kept = 0;
    let mut end = 0;
    let mut lines = input.split_inclusive(is_newline).peekable();
    while let Some(raw) = lines.next() {
        let start = end;
        end += raw.len();
        let line = strip_ansi_csi(raw);
        let line = line.trim_ascii_end();
        let next = lines.peek().map(|next| strip_ansi_csi(next));
        let next = next.as_deref().unwrap_or_default();
        let mut shortened = false;
        for (linter, begun) in LINTERS.iter().zip(&mut starts) {
            if begun.is_none() && (linter.starts)(line, next) {
                *begun = Some(start);
            }
            if (linter.ends)(line)
                && let Some(begun) = begun.take()
                && let Some(RecognizedStream::Diagnostics(report)) =
                    (linter.classify)(&input[begun..end])
            {
                output.extend_from_slice(&input[kept..begun]);
                output.extend(report);
                kept = end;
                shortened = true;
                break;
            }
        }
        if shortened {
            // Lines of this report can look like the start of another one.
            starts = [None; LINTERS.len()];
        }
    }
    output.extend_from_slice(&input[kept..]);
    (kept > 0).then_some(output)
}

/// `Found 3 errors.`: the text before a number, and one of the ways to end.
fn count_before(line: &[u8], before: &[u8], ends: &[&[u8]]) -> bool {
    line.strip_prefix(before)
        .is_some_and(|rest| rest.first().is_some_and(u8::is_ascii_digit))
        && ends.iter().any(|end| line.ends_with(end))
}
