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
    let (anchor, check) = rarest_byte_indexes(needle);
    let anchor_byte = needle[anchor];
    let check_byte = needle[check];
    // The anchor byte of a match at `start` sits at `start + anchor`, so only
    // anchors in `anchor..=last_start + anchor` can begin a full match.
    let mut from = anchor;
    while from <= last_start + anchor {
        let found = from + memchr(anchor_byte, &haystack[from..=last_start + anchor])?;
        let start = found - anchor;
        // The second rarest byte rejects most candidates without a call to
        // `memcmp`, which size-optimized releases do not inline.
        if haystack[start + check] == check_byte && &haystack[start..start + needle.len()] == needle
        {
            return Some(start);
        }
        from = found + 1;
    }
    None
}

/// Reports whether any needle occurs in `haystack`, like calling
/// `find_subslice` once per needle. Meant for short haystacks such as single
/// lines: it makes one pass and checks needles only at bytes that start one,
/// where separate searches would each pay their own setup and libc call.
pub(crate) fn contains_any(haystack: &[u8], needles: &[&[u8]]) -> bool {
    let mut first_bytes = [0u64; 4];
    for needle in needles {
        let Some(&byte) = needle.first() else {
            return true;
        };
        first_bytes[usize::from(byte >> 6)] |= 1 << (byte & 63);
    }
    for (start, &byte) in haystack.iter().enumerate() {
        if first_bytes[usize::from(byte >> 6)] >> (byte & 63) & 1 == 0 {
            continue;
        }
        let rest = &haystack[start..];
        if needles.iter().any(|needle| {
            needle[0] == byte
                && needle.len() <= rest.len()
                && (needle.len() < 2 || rest[1] == needle[1])
                && rest.starts_with(needle)
        }) {
            return true;
        }
    }
    false
}

/// Returns the indexes of the rarest and second rarest needle bytes in
/// command output: `memchr` stops only on the first, and the second filters
/// those stops before a full comparison. A one-byte needle returns 0 twice.
fn rarest_byte_indexes(needle: &[u8]) -> (usize, usize) {
    let mut rarest = (0, u8::MAX);
    let mut second = (0, u8::MAX);
    for (index, byte) in needle.iter().enumerate() {
        let rank = BYTE_RANK[usize::from(*byte)];
        if rank < rarest.1 {
            second = rarest;
            rarest = (index, rank);
        } else if rank < second.1 {
            second = (index, rank);
        }
    }
    (rarest.0, second.0)
}

/// How common each byte is in command output, from 0 (rarest) to 255 (the
/// space). Ranked by mean per-fixture frequency over the regression
/// fixtures; bytes that never occur there take the lowest ranks.
static BYTE_RANK: [u8; 256] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 195, 246, 9, 10, 166, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21,
    22, 23, 176, 24, 25, 26, 27, 255, 153, 225, 175, 28, 158, 140, 188, 204, 206, 169, 219, 208,
    239, 245, 234, 241, 237, 232, 227, 228, 221, 223, 209, 216, 205, 231, 174, 179, 202, 189, 157,
    203, 217, 183, 196, 198, 210, 185, 173, 172, 194, 154, 170, 186, 193, 197, 199, 191, 147, 201,
    207, 214, 187, 167, 168, 156, 163, 159, 192, 145, 184, 160, 224, 165, 251, 230, 242, 244, 254,
    233, 235, 229, 252, 178, 211, 243, 240, 248, 247, 238, 171, 249, 250, 253, 236, 213, 215, 226,
    218, 212, 182, 190, 181, 164, 29, 200, 30, 177, 31, 151, 32, 132, 33, 34, 35, 36, 146, 136, 37,
    38, 142, 39, 40, 133, 150, 222, 41, 137, 149, 42, 43, 44, 45, 180, 46, 47, 48, 161, 49, 50,
    139, 51, 52, 148, 53, 54, 55, 56, 57, 155, 58, 59, 60, 61, 62, 138, 63, 64, 65, 66, 135, 67,
    152, 143, 141, 68, 69, 70, 71, 72, 73, 162, 134, 74, 75, 76, 77, 78, 79, 80, 81, 82, 83, 144,
    84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97, 98, 99, 100, 101, 102, 220, 103, 104,
    105, 106, 107, 108, 109, 110, 111, 112, 113, 114, 115, 116, 117, 118, 119, 120, 121, 122, 123,
    124, 125, 126, 127, 128, 129, 130, 131,
];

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

/// A fixed set of needles, each at least two bytes long, matched ignoring
/// ASCII case. Built at compile time with a bitmap of each needle's first two
/// bytes, so `contains` checks only the positions where some needle could
/// start, in one pass over the haystack.
pub(crate) struct AsciiCaseNeedles<'a> {
    needles: &'a [&'a [u8]],
    pairs: [u64; 64],
}

const fn ascii_case_pair(first: u8, second: u8) -> usize {
    ((first.to_ascii_lowercase() as usize) << 4 ^ second.to_ascii_lowercase() as usize) & 4095
}

impl<'a> AsciiCaseNeedles<'a> {
    pub(crate) const fn new(needles: &'a [&'a [u8]]) -> Self {
        let mut pairs = [0u64; 64];
        let mut index = 0;
        while index < needles.len() {
            let needle = needles[index];
            assert!(needle.len() >= 2, "needles must be at least two bytes");
            let pair = ascii_case_pair(needle[0], needle[1]);
            pairs[pair >> 6] |= 1 << (pair & 63);
            index += 1;
        }
        Self { needles, pairs }
    }

    /// Reports whether any needle occurs in `haystack`, ignoring ASCII case.
    pub(crate) fn contains(&self, haystack: &[u8]) -> bool {
        for start in 0..haystack.len().saturating_sub(1) {
            let pair = ascii_case_pair(haystack[start], haystack[start + 1]);
            if self.pairs[pair >> 6] >> (pair & 63) & 1 == 0 {
                continue;
            }
            let rest = &haystack[start..];
            if self.needles.iter().any(|needle| {
                needle.len() <= rest.len() && rest[..needle.len()].eq_ignore_ascii_case(needle)
            }) {
                return true;
            }
        }
        false
    }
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

pub(crate) fn normalize_log_line(line: &[u8], compose: bool) -> Cow<'_, [u8]> {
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
            return Cow::Owned(normalized);
        }
    }
    Cow::Borrowed(line)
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
    if line.len() < 21
        || !matches!(line[10], b'T' | b' ')
        || !line[11..13].iter().all(u8::is_ascii_digit)
        || line[13] != b':'
        || !line[14..16].iter().all(u8::is_ascii_digit)
        || line[16] != b':'
        || !line[17..19].iter().all(u8::is_ascii_digit)
    {
        return 0;
    }
    let mut rest = &line[19..];
    if let [b'.' | b',', fraction @ ..] = rest {
        let digits = fraction.iter().take_while(|b| b.is_ascii_digit()).count();
        if digits == 0 {
            return 0;
        }
        rest = &fraction[digits..];
    }
    rest = match rest {
        [b'Z', tail @ ..] => tail,
        [b'+' | b'-', a, b, tail @ ..] if a.is_ascii_digit() && b.is_ascii_digit() => match tail {
            [b':', c, d, suffix @ ..] | [c, d, suffix @ ..]
                if c.is_ascii_digit() && d.is_ascii_digit() =>
            {
                suffix
            }
            _ => tail,
        },
        _ => rest,
    };
    // A standalone timestamp or date-prefixed identifier is itself data.
    if !matches!(rest.first(), Some(b' ' | b'\t')) {
        return 0;
    }
    let payload = rest.trim_ascii_start();
    if payload.is_empty() {
        0
    } else {
        line.len() - payload.len()
    }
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

/// Removes CSI escape sequences (`ESC [` … final byte). Input without an
/// escape byte, the common case, is returned borrowed; otherwise the text
/// between escapes is copied in whole segments. A lone ESC that does not
/// start a CSI sequence is kept.
pub(crate) fn strip_ansi_csi(input: &[u8]) -> Cow<'_, [u8]> {
    let Some(first_escape) = memchr(0x1b, input) else {
        return Cow::Borrowed(input);
    };
    let mut output = Vec::with_capacity(input.len());
    output.extend_from_slice(&input[..first_escape]);
    let mut cursor = first_escape;
    loop {
        // `cursor` is at an ESC byte.
        if input.get(cursor + 1) == Some(&b'[') {
            cursor += 2;
            while cursor < input.len() {
                let byte = input[cursor];
                cursor += 1;
                if (0x40..=0x7e).contains(&byte) {
                    break;
                }
            }
        } else {
            output.push(0x1b);
            cursor += 1;
        }
        let rest = &input[cursor..];
        match memchr(0x1b, rest) {
            Some(next) => {
                output.extend_from_slice(&rest[..next]);
                cursor += next;
            }
            None => {
                output.extend_from_slice(rest);
                return Cow::Owned(output);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use super::{
        AsciiCaseNeedles, contains_any, contains_ignore_ascii_case, find_subslice,
        rarest_byte_indexes, starts_with_any, strip_ansi, strip_ansi_csi,
    };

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
    fn rarest_byte_indexes_skip_common_bytes() {
        // "error " anchors on neither the space nor 'e', the two most common
        // bytes, and checks a different byte than it anchors on.
        let (anchor, check) = rarest_byte_indexes(b"error ");
        assert!(!matches!(b"error "[anchor], b' ' | b'e'));
        assert_ne!(anchor, check);
        // An uppercase or symbol byte outranks lowercase text.
        let (anchor, _) = rarest_byte_indexes(b"npm ERR!");
        assert!(!b"npm ERR!"[anchor].is_ascii_lowercase() && b"npm ERR!"[anchor] != b' ');
        assert_eq!(rarest_byte_indexes(b"x"), (0, 0));
    }

    #[test]
    fn ascii_case_needles_match_per_needle_search() {
        let mut state = 0x1b87_3593_u32;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        for _ in 0..20_000 {
            let haystack: Vec<u8> = (0..next() % 40)
                .map(|_| b"aAb: \xe2"[next() as usize % 6])
                .collect();
            let needles: Vec<Vec<u8>> = (0..next() % 5)
                .map(|_| {
                    (0..2 + next() % 3)
                        .map(|_| b"aBb: \xe2"[next() as usize % 6])
                        .collect()
                })
                .collect();
            let needles: Vec<&[u8]> = needles.iter().map(Vec::as_slice).collect();
            assert_eq!(
                AsciiCaseNeedles::new(&needles).contains(&haystack),
                needles
                    .iter()
                    .any(|needle| contains_ignore_ascii_case(&haystack, needle)),
                "haystack {haystack:?} needles {needles:?}"
            );
        }
    }

    #[test]
    fn contains_any_matches_per_needle_search() {
        let mut state = 0x2545_f491_u32;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        for _ in 0..20_000 {
            let haystack: Vec<u8> = (0..next() % 40)
                .map(|_| b"ab \xe2"[next() as usize % 4])
                .collect();
            let needles: Vec<Vec<u8>> = (0..next() % 5)
                .map(|_| {
                    (0..next() % 4)
                        .map(|_| b"ab \xe2"[next() as usize % 4])
                        .collect()
                })
                .collect();
            let needles: Vec<&[u8]> = needles.iter().map(Vec::as_slice).collect();
            assert_eq!(
                contains_any(&haystack, &needles),
                needles
                    .iter()
                    .any(|needle| find_subslice(&haystack, needle).is_some()),
                "haystack {haystack:?} needles {needles:?}"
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

    #[test]
    fn strip_ansi_csi_matches_per_byte_strip() {
        fn per_byte(input: &[u8]) -> Vec<u8> {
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
        assert!(matches!(strip_ansi_csi(b"plain"), Cow::Borrowed(b"plain")));
        let mut state = 0x2545_f491_u32;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        for _ in 0..20_000 {
            let input: Vec<u8> = (0..next() % 24)
                .map(|_| b"\x1b[;3mx "[next() as usize % 7])
                .collect();
            assert_eq!(*strip_ansi_csi(&input), *per_byte(&input), "{input:?}");
        }
    }
}
