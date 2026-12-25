use super::{append_line, find_subslice, strip_ansi};
use crate::filters::{is_newline, starts_with_any};

/// Drops the list of files of each package that a script published, and the
/// name of its archive with the checksums. The sizes and the number of files
/// stay. A package that was only packed keeps its list, which can be the point
/// of `npm pack --dry-run`.
pub(crate) fn compact_published(input: &[u8]) -> Option<Vec<u8>> {
    find_subslice(input, b"Tarball Contents")?;
    let text = strip_ansi(input);
    let lines: Vec<_> = text.split_inclusive(is_newline).collect();
    let mut output = Vec::with_capacity(text.len());
    let mut index = 0;
    while let Some(line) = lines.get(index) {
        index += 1;
        if title(line) != b"Tarball Contents" {
            output.extend_from_slice(line);
            continue;
        }
        let Some(length) = published_length(&lines[index..]) else {
            output.extend_from_slice(line);
            continue;
        };
        for line in &lines[index..index + length] {
            if starts_with_any(message(line), &SIZES) || line.starts_with(WARNING) {
                append_line(&mut output, line.trim_ascii_end());
            }
        }
        index += length;
    }
    Some(output)
}

const WARNING: &[u8] = b"npm warn ";
const SIZES: [&[u8]; 3] = [b"package size:", b"unpacked size:", b"total files:"];

/// The number of lines up to the one that says where the package went. Returns
/// `None` when something else comes first, or when nothing was published.
fn published_length(lines: &[&[u8]]) -> Option<usize> {
    let mut details = false;
    for (index, line) in lines.iter().enumerate() {
        let text = message(line);
        if title(line) == b"Tarball Details" {
            details = true;
        } else if starts_with_any(text, &[b"Publishing to ".as_slice(), b"Published to "]) {
            return (details && find_subslice(text, b"dry-run").is_none()).then_some(index);
        } else if !text.is_empty() && !is_part(text, details) {
            return None;
        }
    }
    None
}

/// `12.7kB dist/index.js` in the list, or `shasum: 938ca7fb` in the details.
fn is_part(text: &[u8], details: bool) -> bool {
    if text.starts_with(WARNING) {
        return true;
    }
    if !details {
        let size = text.split(|byte| *byte == b' ').next().unwrap_or_default();
        return size.first().is_some_and(u8::is_ascii_digit) && size.ends_with(b"B");
    }
    starts_with_any(text, &SIZES)
        || starts_with_any(
            text,
            &[
                b"name:".as_slice(),
                b"version:",
                b"filename:",
                b"shasum:",
                b"integrity:",
            ],
        )
}

/// A line without what npm and lerna start it with.
fn message(line: &[u8]) -> &[u8] {
    [b"npm notice".as_slice(), b"lerna notice"]
        .iter()
        .find_map(|prefix| line.strip_prefix(*prefix))
        .unwrap_or(line)
        .trim_ascii()
}

/// `=== Tarball Details ===` or `Tarball Details`, depending on the version.
fn title(line: &[u8]) -> &[u8] {
    let text = message(line);
    text.strip_prefix(b"=== ")
        .and_then(|text| text.strip_suffix(b" ==="))
        .unwrap_or(text)
}
