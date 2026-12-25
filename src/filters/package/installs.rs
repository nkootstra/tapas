use super::super::{
    build::docker, drop_steps, find_subslice, is_newline, starts_with_any, strip_ansi,
};

const SHORT_LIST: usize = 20;

/// Drops from a script's output the packages that Composer, Poetry, PDM,
/// Bundler, npm and pnpm report one by one, and the layers of a Docker image. The totals stay,
/// and so does a package that something else was printed after. A short list stays
/// whole, because it is how a reader learns what was added.
pub(in crate::filters) fn compact_in_script(input: &[u8]) -> Option<Vec<u8>> {
    let bundler = [
        b"Fetching gem metadata from ".as_slice(),
        b"Bundle complete!",
        b"Using bundler ",
    ]
    .iter()
    .any(|line| find_subslice(input, line).is_some());
    let packages = input
        .split(is_newline)
        .filter(|line| is_package_step(strip_ansi(line).trim_ascii_end()))
        .count();
    let output = drop_steps(
        input,
        if packages > SHORT_LIST {
            is_package_step
        } else {
            |_| false
        },
        if bundler {
            is_bundler_progress
        } else {
            is_progress
        },
    );
    (output.len() < input.len()).then_some(output)
}

fn is_package_step(text: &[u8]) -> bool {
    text.strip_prefix(b"  - Installing ")
        .is_some_and(is_archive)
        || text
            .strip_prefix("  \u{2714} Install ".as_bytes())
            .is_some_and(|row| row.ends_with(b" successful"))
        || text
            .strip_prefix(b"Installing ")
            .is_some_and(is_gem_version)
}

fn is_progress(text: &[u8]) -> bool {
    let composer = starts_with_any(text, &[b"  - Downloading ".as_slice(), b"  - Locking "])
        && text.ends_with(b")")
        && find_subslice(text, b"/").is_some();
    composer
        || text.starts_with(b"Progress: resolved ")
        || text.ends_with(b" packages are looking for funding")
        || text == b"  run `npm fund` for details"
        || docker::is_layer_progress(text)
}

/// Also `Using rake 13.2.1`, which other programs print about their tools.
fn is_bundler_progress(text: &[u8]) -> bool {
    is_progress(text)
        || [b"Using ".as_slice(), b"Fetching "]
            .iter()
            .find_map(|verb| text.strip_prefix(*verb))
            .is_some_and(is_gem_version)
}

/// `psr/log (3.0.2): Extracting archive`, `acme/app (dev-main 1f2e3d4)`, `h11 (0.16.0)`
fn is_archive(row: &[u8]) -> bool {
    let row = row.strip_suffix(b": Extracting archive").unwrap_or(row);
    let Some(at) = find_subslice(row, b" (") else {
        return false;
    };
    let (name, version) = (&row[..at], &row[at + 2..]);
    let version = version.strip_prefix(b"v").unwrap_or(version);
    row.ends_with(b")")
        && !name.contains(&b' ')
        && (name.contains(&b'/') || version.first().is_some_and(u8::is_ascii_digit))
}

/// `rake 13.2.1`, `json 2.9.1 with native extensions`, `prism 1.4.0 (x86_64-linux-gnu)`
fn is_gem_version(row: &[u8]) -> bool {
    let mut words = row.splitn(3, |byte| *byte == b' ');
    words.next().is_some_and(|name| !name.is_empty())
        && words.next().is_some_and(|version| {
            version.first().is_some_and(u8::is_ascii_digit) && version.contains(&b'.')
        })
        && words.next().is_none_or(|rest| {
            rest == b"with native extensions" || rest.starts_with(b"(") && rest.ends_with(b")")
        })
}
