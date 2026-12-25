use super::super::{drop_steps, find_subslice, starts_with_any};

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
    Some(drop_steps(input, is_package_step, is_progress))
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
