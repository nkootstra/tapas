/// Returns the index of the first occurrence of `needle` in `haystack`.
///
/// Matchers call this hundreds of times over the full input, so it must not
/// pay a `memcmp` per byte. Blocks of candidate positions are screened by
/// comparing only the needle's first and last bytes, a branch-free loop that
/// LLVM vectorizes; the full comparison runs only where both bytes agree.
pub(crate) fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    const BLOCK: usize = 32;

    let (&first, rest) = match needle.split_first() {
        Some(split) => split,
        None => return Some(0),
    };
    if rest.is_empty() {
        return haystack.iter().position(|byte| *byte == first);
    }
    if needle.len() > haystack.len() {
        return None;
    }
    let last_offset = rest.len();
    let last = needle[last_offset];
    // Every start in 0..starts leaves room for the whole needle.
    let starts = haystack.len() - last_offset;
    let matches_at = |start: usize| {
        haystack[start] == first
            && haystack[start + last_offset] == last
            && &haystack[start + 1..start + needle.len()] == rest
    };

    let mut start = 0;
    while start + BLOCK <= starts {
        let heads: &[u8; BLOCK] = haystack[start..start + BLOCK].try_into().unwrap();
        let tails: &[u8; BLOCK] = haystack[start + last_offset..start + last_offset + BLOCK]
            .try_into()
            .unwrap();
        let mut candidate = false;
        for (head, tail) in heads.iter().zip(tails) {
            candidate |= (*head == first) & (*tail == last);
        }
        if candidate && let Some(offset) = (0..BLOCK).find(|offset| matches_at(start + offset)) {
            return Some(start + offset);
        }
        start += BLOCK;
    }
    (start..starts).find(|start| matches_at(*start))
}

pub(crate) fn rfind_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(haystack.len());
    }
    haystack
        .windows(needle.len())
        .rposition(|window| window == needle)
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

pub(crate) fn strip_ansi(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let mut index = 0usize;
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
    output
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
    use super::{contains_ignore_ascii_case, find_subslice};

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
