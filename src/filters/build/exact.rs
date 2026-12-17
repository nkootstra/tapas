pub(super) fn trim_ascii_start(mut input: &[u8]) -> &[u8] {
    while input
        .first()
        .is_some_and(|byte| matches!(byte, b' ' | b'\t' | b'\r'))
    {
        input = &input[1..];
    }
    input
}

pub(super) fn trim_ascii(input: &[u8]) -> &[u8] {
    trim_ascii_end(trim_ascii_start(input))
}

/// Removes CSI and OSC sequences; any other escape drops only its ESC byte.
/// Input without an escape byte, the usual case for one line, is returned borrowed.
pub(super) fn strip_ansi(input: &[u8]) -> Cow<'_, [u8]> {
    let Some(first_escape) = memchr(0x1b, input) else {
        return Cow::Borrowed(input);
    };
    let mut output = Vec::with_capacity(input.len());
    let mut index = 0usize;
    let mut next_escape = Some(first_escape);
    while let Some(escape) = next_escape {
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
            _ => index += 1,
        }
        next_escape = memchr(0x1b, &input[index..]).map(|relative| index + relative);
    }
    output.extend_from_slice(&input[index..]);
    Cow::Owned(output)
}

use std::borrow::Cow;

use super::super::memchr;
use super::trim_ascii_end;

#[cfg(test)]
mod tests {
    use super::strip_ansi;

    fn strip_ansi_per_byte(input: &[u8]) -> Vec<u8> {
        let mut output = Vec::with_capacity(input.len());
        let mut index = 0usize;
        while index < input.len() {
            if input[index] != 0x1b {
                output.push(input[index]);
                index += 1;
                continue;
            }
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
                _ => index += 1,
            }
        }
        output
    }

    #[test]
    fn strip_ansi_matches_per_byte_strip() {
        // Escape-heavy alphabet: ESC, CSI/OSC introducers, final bytes, BEL and `\\`.
        let alphabet = b"\x1b[]m\x07\\a1;";
        let mut state = 0xda94_2042_e4dd_58b5_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..20_000 {
            let input: Vec<u8> = (0..next() % 14)
                .map(|_| alphabet[(next() % alphabet.len() as u64) as usize])
                .collect();
            assert_eq!(
                *strip_ansi(&input),
                *strip_ansi_per_byte(&input),
                "{input:?}"
            );
        }
    }
}
