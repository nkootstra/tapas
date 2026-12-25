use super::super::{find_subslice, starts_with_any};

/// Drops from a script's output the packages that apt and dpkg downloaded,
/// unpacked and set up. The step that something else was printed after stays,
/// so an error of a package script keeps its package.
pub(in crate::filters) fn compact_in_script(input: &[u8]) -> Option<Vec<u8>> {
    [
        b"(Reading database ... ".as_slice(),
        b"Get:1 http",
        b"Hit:1 http",
    ]
    .iter()
    .find_map(|marker| find_subslice(input, marker))?;
    let mut output = Vec::with_capacity(input.len());
    let mut step: Option<&[u8]> = None;
    for line in input.split_inclusive(|byte| *byte == b'\n') {
        let text = line.trim_ascii_end();
        if is_package_step(text) {
            step = Some(line);
        } else if !is_progress(text) {
            output.extend_from_slice(step.take().unwrap_or_default());
            output.extend_from_slice(line);
        }
    }
    output.extend_from_slice(step.unwrap_or_default());
    Some(output)
}

fn is_package_step(text: &[u8]) -> bool {
    text.ends_with(b" ...")
        && starts_with_any(
            text,
            &[
                b"Preparing to unpack ",
                b"Unpacking ",
                b"Setting up ",
                b"Processing triggers for ",
            ],
        )
}

fn is_progress(text: &[u8]) -> bool {
    let downloaded = [b"Get:".as_slice(), b"Hit:"]
        .iter()
        .find_map(|prefix| text.strip_prefix(*prefix))
        .is_some_and(|row| {
            let digits = row.iter().take_while(|byte| byte.is_ascii_digit()).count();
            digits > 0 && row[digits..].starts_with(b" http")
        });
    downloaded
        || starts_with_any(
            text,
            &[
                b"(Reading database ...",
                b"Selecting previously unselected package ",
                b"Reading package lists...",
                b"Building dependency tree...",
                b"Reading state information...",
            ],
        )
}
