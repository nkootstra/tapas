use super::super::{append_line, find_subslice, strip_ansi};

/// Drops from a script's output the documents that Sphinx went through without
/// printing anything, and the redirects it checked. The document that something
/// else was printed after stays, because an exception does not name its
/// document. Documents with the same notice about toctrees share its line.
pub(in crate::filters) fn compact_in_script(input: &[u8]) -> Option<Vec<u8>> {
    find_subslice(input, b"reading sources... [")
        .or_else(|| find_subslice(input, b"writing output... ["))?;
    let mut output = Vec::with_capacity(input.len());
    let mut document: Option<&[u8]> = None;
    let mut toctrees: &[u8] = b"";
    // Without colors, a carriage return ends the progress.
    for line in input.split(|byte| matches!(byte, b'\n' | b'\r')) {
        let stripped = strip_ansi(line);
        let text = stripped.trim_ascii();
        if text.is_empty() || is_good_redirect(text) {
            continue;
        }
        if is_progress(text) {
            document = Some(line);
            continue;
        }
        if let Some(document) = document.take() {
            append_line(&mut output, document.trim_ascii_end());
        }
        let (reason, name) = toctree_notice(line).unwrap_or_default();
        if !reason.is_empty() && reason == toctrees {
            output.pop();
            output.extend_from_slice(b", ");
            append_line(&mut output, name);
        } else {
            append_line(&mut output, line);
        }
        toctrees = reason;
    }
    if let Some(document) = document {
        append_line(&mut output, document.trim_ascii_end());
    }
    Some(output)
}

/// `reading sources... [ 19%] reference/api/pandas.Index`
fn is_progress(text: &[u8]) -> bool {
    [
        b"reading sources... [".as_slice(),
        b"writing output... [",
        b"copying images... [",
        b"highlighting module code... [",
    ]
    .iter()
    .find_map(|step| text.strip_prefix(*step))
    .is_some_and(|rest| {
        let rest = rest.trim_ascii_start();
        let digits = rest.iter().take_while(|byte| byte.is_ascii_digit()).count();
        digits > 0 && rest[digits..].starts_with(b"%]")
    })
}

/// Splits `/docs/api/a.rst: document is referenced in multiple toctrees: ['api',
/// 'index'], selecting: index <- api/a` into the reason and the document.
fn toctree_notice(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let start = find_subslice(line, b": document is referenced in multiple toctrees: ")?;
    let reason = &line[start..];
    let end = find_subslice(reason, b" <- ")?;
    Some((&reason[..end], &reason[end + b" <- ".len()..]))
}

/// `(good) old.html --> new.html`
fn is_good_redirect(text: &[u8]) -> bool {
    text.starts_with(b"(good) ") && find_subslice(text, b" --> ").is_some()
}
