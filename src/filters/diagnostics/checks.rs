use super::super::{drop_steps, find_subslice, starts_with_any};

/// Drops from a script's output what checks print about work without a problem: the
/// combinations of features `cargo hack` ran, the files `addlicense -v` skipped and
/// the progress of `golangci-lint run -v`. The combination that something else was
/// printed after stays.
pub(in crate::filters) fn compact_in_script(input: &[u8]) -> Option<Vec<u8>> {
    let mut output = None;
    if find_subslice(input, b"running `cargo ").is_some() {
        output = Some(drop_steps(input, is_combination, |_| false));
    }
    // Other programs write these two kinds of lines too, so look for the name.
    for (name, is_progress) in [
        (
            b"addlicense ".as_slice(),
            is_skipped_file as fn(&[u8]) -> bool,
        ),
        (b"level=info msg=\"[lintersdb] ", is_linter_progress),
    ] {
        let input = output.as_deref().unwrap_or(input);
        if find_subslice(input, name).is_some() {
            output = Some(drop_steps(input, |_| false, is_progress));
        }
    }
    output
}

/// ``running `cargo check --features fs` on tokio (3/59)``
fn is_combination(text: &[u8]) -> bool {
    text.starts_with(b"running `cargo ") && text.ends_with(b")") && text.contains(&b'/')
}

/// `2026/12/22 21:37:23 skipping: docs/a.md`
fn is_skipped_file(text: &[u8]) -> bool {
    text.first().is_some_and(u8::is_ascii_digit)
        && text
            .get(b"2026/12/22 21:37:23 ".len()..)
            .is_some_and(|text| text.starts_with(b"skipping: "))
}

fn is_linter_progress(text: &[u8]) -> bool {
    text.strip_prefix(b"level=info msg=\"").is_some_and(|text| {
        starts_with_any(
            text,
            &[
                b"[",
                b"golangci-lint has version ",
                b"File cache stats: ",
                b"Memory: ",
                b"Execution took ",
            ],
        )
    })
}
