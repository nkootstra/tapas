use super::{append_line, find_subslice};
use crate::filters::{is_newline, starts_with_any};

/// Leaves the frames of Rust's standard library out of the backtraces that
/// `RUST_BACKTRACE=1` prints. They surround every panic and never point at the
/// code under test. The numbers of the other frames show where they were.
/// `RUST_BACKTRACE=full` asks for every frame, and prints an address in each.
pub(super) fn compact(input: &[u8]) -> Option<Vec<u8>> {
    find_subslice(input, HEADER)?;
    let lines: Vec<_> = input.split_inclusive(is_newline).collect();
    let mut output = Vec::with_capacity(input.len());
    let mut index = 0;
    while let Some(line) = lines.get(index) {
        index += 1;
        let start = index;
        let mut kept = Vec::new();
        let mut omitted = 0;
        if line.trim_ascii() == HEADER {
            while let Some(name) = lines.get(index).and_then(|line| frame(line)) {
                let place = lines
                    .get(index + 1)
                    .and_then(|line| line.trim_ascii().strip_prefix(b"at "));
                let end = index + 1 + usize::from(place.is_some());
                if place.map_or_else(|| is_std_name(name), is_std_file) {
                    omitted += 1;
                } else {
                    kept.extend_from_slice(&lines[index..end]);
                }
                index = end;
            }
        }
        if omitted == 0 || kept.is_empty() {
            output.extend_from_slice(line);
            index = start;
            continue;
        }
        let heading = line.trim_ascii_end().strip_suffix(b":")?;
        output.extend_from_slice(heading);
        append_line(
            &mut output,
            format!(" (without {omitted} frames of the standard library):").as_bytes(),
        );
        for line in kept {
            output.extend_from_slice(line);
        }
    }
    Some(output)
}

const HEADER: &[u8] = b"stack backtrace:";

/// The function in `   4: cart::total`.
fn frame(line: &[u8]) -> Option<&[u8]> {
    let line = line.trim_ascii();
    let digits = line.iter().take_while(|byte| byte.is_ascii_digit()).count();
    line[digits..]
        .strip_prefix(b": ")
        .filter(|name| digits > 0 && !name.trim_ascii_start().starts_with(b"0x"))
}

/// A function without a place, such as `core::panicking::assert_failed_inner`.
fn is_std_name(name: &[u8]) -> bool {
    starts_with_any(
        name,
        &[b"core::".as_slice(), b"std::", b"alloc::", b"__rustc::"],
    )
}

/// `/rustc/8bab26f4f/library/core/src/panicking.rs:80:14`, or the same file in
/// the source that rustup installed.
fn is_std_file(place: &[u8]) -> bool {
    let separator = |byte: &u8| matches!(byte, b'/' | b'\\');
    let mut folders = place.split(separator);
    let from_rustc = folders.next() == Some(b"") && folders.next() == Some(b"rustc");
    from_rustc && folders.nth(1) == Some(b"library")
        || find_subslice(place, b"/lib/rustlib/src/rust/library/").is_some()
        || find_subslice(place, b"\\lib\\rustlib\\src\\rust\\library\\").is_some()
}
