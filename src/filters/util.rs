use std::borrow::Cow;

/// Returns the index of the first occurrence of `needle` in `haystack`.
///
/// Matchers call this many times over the full input. Releases are built at
/// `opt-level = "z"`, which turns off LLVM's loop vectorizer, so the scan is
/// handed to libc's `memchr` on the needle's rarest byte, and only those
/// candidates are compared in full.
pub(crate) fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    if needle.len() > haystack.len() {
        return None;
    }
    let last_start = haystack.len() - needle.len();
    let anchor = rarest_byte_index(needle);
    let anchor_byte = needle[anchor];
    // The anchor byte of a match at `start` sits at `start + anchor`, so only
    // anchors in `anchor..=last_start + anchor` can begin a full match.
    let mut from = anchor;
    while from <= last_start + anchor {
        let found = from + memchr(anchor_byte, &haystack[from..=last_start + anchor])?;
        let start = found - anchor;
        if &haystack[start..start + needle.len()] == needle {
            return Some(start);
        }
        from = found + 1;
    }
    None
}

/// Returns the index of the needle byte least likely to occur in command
/// output, so `memchr` stops on as few false candidates as possible.
fn rarest_byte_index(needle: &[u8]) -> usize {
    // Inlined by hand: size-optimized releases otherwise call a function per
    // needle byte, on every search.
    #[inline(always)]
    fn commonness(byte: u8) -> u8 {
        match byte {
            b' ' => 4,
            b'a' | b'e' | b'i' | b'n' | b'o' | b'r' | b's' | b't' => 3,
            b'a'..=b'z' | b'0'..=b'9' | b'.' | b'/' | b'-' | b':' | b'\n' => 2,
            _ => 1,
        }
    }
    let mut rarest = 0;
    let mut rarest_commonness = u8::MAX;
    for (index, byte) in needle.iter().enumerate() {
        let commonness = commonness(*byte);
        if commonness < rarest_commonness {
            rarest = index;
            rarest_commonness = commonness;
            if commonness == 1 {
                break;
            }
        }
    }
    rarest
}

/// Returns the index of the first `byte` in `haystack`. libc's `memchr` is
/// word- or SIMD-parallel on every supported target, independent of the
/// optimization level Tapas itself is built with.
pub(crate) fn memchr(byte: u8, haystack: &[u8]) -> Option<usize> {
    // SAFETY: the pointer and length describe the live `haystack` slice, and
    // a non-null result points inside it.
    let found = unsafe { libc::memchr(haystack.as_ptr().cast(), i32::from(byte), haystack.len()) };
    (!found.is_null()).then(|| found as usize - haystack.as_ptr() as usize)
}

pub(crate) fn rfind_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(haystack.len());
    }
    haystack
        .windows(needle.len())
        .rposition(|window| window == needle)
}

/// Reports whether `line` starts with any of `prefixes`.
///
/// Releases are built at `opt-level = "z"`, where every `starts_with` is an out-of-line call
/// into `memcmp`. Comparing the first byte inline first rejects most prefixes without a call,
/// which matters for per-line checks against long prefix lists.
pub(crate) fn starts_with_any(line: &[u8], prefixes: &[&[u8]]) -> bool {
    prefixes.iter().any(|prefix| {
        prefix
            .first()
            .is_none_or(|first| line.first() == Some(first))
            && line.starts_with(prefix)
    })
}

pub(crate) fn append_line(output: &mut Vec<u8>, line: &[u8]) {
    output.extend_from_slice(line);
    output.push(b'\n');
}

pub(crate) fn contains_ignore_ascii_case(haystack: &[u8], needle: &[u8]) -> bool {
    let Some(first) = needle.first().map(u8::to_ascii_lowercase) else {
        return false;
    };
    // Checking the first byte inline skips the full comparison, which is not
    // inlined in size-optimized releases, at almost every position.
    haystack.windows(needle.len()).any(|window| {
        window[0].to_ascii_lowercase() == first && window.eq_ignore_ascii_case(needle)
    })
}

pub(crate) fn byte_after_lines(data: &[u8], line_count: usize) -> usize {
    if line_count == 0 {
        return 0;
    }
    data.iter()
        .enumerate()
        .filter(|(_, byte)| **byte == b'\n')
        .nth(line_count - 1)
        .map_or(data.len(), |(index, _)| index + 1)
}

pub(crate) fn trim_ascii_end_space(mut input: &[u8]) -> &[u8] {
    while input
        .last()
        .is_some_and(|byte| matches!(byte, b' ' | b'\t' | b'\r'))
    {
        input = &input[..input.len() - 1];
    }
    input
}

pub(crate) fn normalize_log_line(line: &[u8], compose: bool) -> Vec<u8> {
    if compose && let Some(pipe) = line.iter().position(|byte| *byte == b'|') {
        let service = line[..pipe].trim_ascii();
        if !service.is_empty() {
            let payload = line[pipe + 1..].trim_ascii_start();
            let payload = &payload[timestamp_end(payload)..];
            let mut normalized = service.to_vec();
            normalized.push(b'|');
            if !payload.is_empty() {
                normalized.push(b' ');
                normalized.extend_from_slice(payload);
            }
            return normalized;
        }
    }
    line.to_vec()
}

pub(crate) fn timestamp_end(line: &[u8]) -> usize {
    if line.len() < 10
        || !line[..4].iter().all(u8::is_ascii_digit)
        || line[4] != b'-'
        || !line[5..7].iter().all(u8::is_ascii_digit)
        || line[7] != b'-'
        || !line[8..10].iter().all(u8::is_ascii_digit)
    {
        return 0;
    }
    let mut cursor = if line.get(10) == Some(&b' ')
        && line.len() >= 19
        && line[11..13].iter().all(u8::is_ascii_digit)
        && line[13] == b':'
        && line[14..16].iter().all(u8::is_ascii_digit)
        && line[16] == b':'
        && line[17..19].iter().all(u8::is_ascii_digit)
    {
        19
    } else {
        0
    };
    while cursor < line.len() && !matches!(line[cursor], b' ' | b'\t') {
        cursor += 1;
    }
    while line
        .get(cursor)
        .is_some_and(|byte| matches!(byte, b' ' | b'\t'))
    {
        cursor += 1;
    }
    cursor
}

/// Removes ANSI escape sequences. Input without an escape byte, the usual case
/// for one line of output, is returned borrowed rather than copied.
pub(crate) fn strip_ansi(input: &[u8]) -> Cow<'_, [u8]> {
    let Some(first_escape) = memchr(0x1b, input) else {
        return Cow::Borrowed(input);
    };
    let mut output = Vec::with_capacity(input.len());
    output.extend_from_slice(&input[..first_escape]);
    let mut index = first_escape;
    while index < input.len() {
        let Some(relative) = input[index..].iter().position(|byte| *byte == 0x1b) else {
            output.extend_from_slice(&input[index..]);
            break;
        };
        let escape = index + relative;
        output.extend_from_slice(&input[index..escape]);
        index = escape;
        match input.get(index + 1) {
            Some(b'[') => {
                index += 2;
                while index < input.len() && !(0x40..=0x7e).contains(&input[index]) {
                    index += 1;
                }
                index += usize::from(index < input.len());
            }
            Some(b']') => {
                index += 2;
                while index < input.len() {
                    if input[index] == 0x07 {
                        index += 1;
                        break;
                    }
                    if input[index] == 0x1b && input.get(index + 1) == Some(&b'\\') {
                        index += 2;
                        break;
                    }
                    index += 1;
                }
            }
            Some(_) => index += 2,
            None => index += 1,
        }
    }
    Cow::Owned(output)
}

pub(crate) fn strip_ansi_csi(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let mut cursor = 0;
    while cursor < input.len() {
        if input[cursor] == 0x1b && input.get(cursor + 1) == Some(&b'[') {
            cursor += 2;
            while cursor < input.len() {
                let byte = input[cursor];
                cursor += 1;
                if (0x40..=0x7e).contains(&byte) {
                    break;
                }
            }
        } else {
            output.push(input[cursor]);
            cursor += 1;
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use super::{contains_ignore_ascii_case, find_subslice, starts_with_any, strip_ansi};

    #[test]
    fn strip_ansi_borrows_plain_input_and_strips_escapes() {
        assert!(matches!(
            strip_ansi(b"plain line"),
            Cow::Borrowed(b"plain line")
        ));
        assert_eq!(&*strip_ansi(b""), b"");
        assert_eq!(&*strip_ansi(b"a\x1b[31mred\x1b[0m b"), b"ared b");
        assert_eq!(
            &*strip_ansi(b"\x1b]8;;https://x\x07link\x1b]8;;\x1b\\!"),
            b"link!"
        );
        assert_eq!(&*strip_ansi(b"x\x1b(By"), b"xBy");
        assert_eq!(&*strip_ansi(b"end\x1b"), b"end");
        assert_eq!(&*strip_ansi(b"cut\x1b[3"), b"cut");
    }

    #[test]
    fn starts_with_any_matches_starts_with() {
        let prefixes: &[&[u8]] = &[b"ab", b"b", b"abc"];
        for line in [&b""[..], b"a", b"ab", b"abc", b"b", b"ba", b"c"] {
            assert_eq!(
                starts_with_any(line, prefixes),
                prefixes.iter().any(|prefix| line.starts_with(prefix)),
                "{line:?}"
            );
        }
        assert!(starts_with_any(b"", &[b""]));
        assert!(starts_with_any(b"x", &[b"", b"y"]));
        assert!(!starts_with_any(b"x", &[]));
    }

    fn naive(haystack: &[u8], needle: &[u8]) -> Option<usize> {
        if needle.is_empty() {
            return Some(0);
        }
        haystack
            .windows(needle.len())
            .position(|window| window == needle)
    }

    #[test]
    fn find_subslice_matches_naive_search() {
        // A small alphabet forces many partial first/last-byte candidates,
        // and lengths around the block size exercise the block and tail paths.
        let mut state = 0x2545_f491_u32;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        for _ in 0..20_000 {
            let haystack: Vec<u8> = (0..next() % 100)
                .map(|_| b"ab\n"[next() as usize % 3])
                .collect();
            let needle: Vec<u8> = (0..next() % 6)
                .map(|_| b"ab\n"[next() as usize % 3])
                .collect();
            assert_eq!(
                find_subslice(&haystack, &needle),
                naive(&haystack, &needle),
                "haystack {haystack:?} needle {needle:?}"
            );
        }
    }

    #[test]
    fn contains_ignore_ascii_case_matches_naive_search() {
        fn naive(haystack: &[u8], needle: &[u8]) -> bool {
            !needle.is_empty()
                && haystack
                    .windows(needle.len())
                    .any(|window| window.eq_ignore_ascii_case(needle))
        }
        let mut state = 0x9e37_79b9_u32;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        for _ in 0..20_000 {
            let haystack: Vec<u8> = (0..next() % 60)
                .map(|_| b"aAbB:\n"[next() as usize % 6])
                .collect();
            let needle: Vec<u8> = (0..next() % 5)
                .map(|_| b"aAbB:\n"[next() as usize % 6])
                .collect();
            assert_eq!(
                contains_ignore_ascii_case(&haystack, &needle),
                naive(&haystack, &needle),
                "haystack {haystack:?} needle {needle:?}"
            );
        }
    }

    #[test]
    fn find_subslice_edges() {
        assert_eq!(find_subslice(b"", b""), Some(0));
        assert_eq!(find_subslice(b"", b"a"), None);
        assert_eq!(find_subslice(b"ab", b"abc"), None);
        assert_eq!(find_subslice(b"abc", b"abc"), Some(0));
        let mut long = vec![b'x'; 70];
        long.extend_from_slice(b"npm WARN");
        assert_eq!(find_subslice(&long, b"npm WARN"), Some(70));
        assert_eq!(find_subslice(&long, b"WARN"), Some(74));
        assert_eq!(find_subslice(&long, b"npm WARN!"), None);
    }
}
