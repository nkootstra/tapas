#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Signals {
    bits: u32,
}

const CARGO_TEST: u32 = 1 << 0;
const JEST: u32 = 1 << 1;
const JS_TEST: u32 = 1 << 2;
const TSC: u32 = 1 << 3;
const GO_TEST: u32 = 1 << 4;
const PYTEST: u32 = 1 << 5;
const NPM_INSTALL: u32 = 1 << 6;

const NEEDLES: &[(&[u8], u32)] = &[
    (b" passing", JS_TEST),
    (b" failing", JS_TEST),
    (b"# tests ", JS_TEST),
    (b"--- ", GO_TEST),
    (b"=== ", GO_TEST),
    (b"Benchmark", GO_TEST),
    (b"Done in ", NPM_INSTALL),
    (b"Found ", TSC),
    (b"FAIL\t", GO_TEST),
    (b"Lock file operations:", NPM_INSTALL),
    (b"Nothing to install", NPM_INSTALL),
    (b"No security vulnerability", NPM_INSTALL),
    (b"Packages: ", NPM_INSTALL),
    (b"Package operations:", NPM_INSTALL),
    (b"Test", JEST),
    (b"Your requirements could not be resolved", NPM_INSTALL),
    (b"added ", NPM_INSTALL),
    (b"audited ", NPM_INSTALL),
    (b"collected ", PYTEST),
    (b"error TS", TSC),
    (b"failed in ", PYTEST),
    (b"npm ", NPM_INSTALL),
    (b"ok  \t", GO_TEST),
    (b"passed in ", PYTEST),
    (b"packages installed", NPM_INSTALL),
    (b"short test summary info", PYTEST),
    (b"success Saved ", NPM_INSTALL),
    (b"test", CARGO_TEST),
    (b"test session starts", PYTEST),
    (b"up to date", NPM_INSTALL),
    ("\u{2139} tests ".as_bytes(), JS_TEST),
];

const NO_NEEDLE: u8 = u8::MAX;
const FIRST_NEEDLE: [u8; 256] = build_first_needle();
const PAST_LAST_NEEDLE: [u8; 256] = build_past_last_needle();
const SIGNAL_BITS_BY_FIRST_BYTE: [u32; 256] = build_signal_bits_by_first_byte();
const ALL_SIGNALS: u32 = CARGO_TEST | JEST | JS_TEST | TSC | GO_TEST | PYTEST | NPM_INSTALL;
/// A bit per hashed pair of leading needle bytes. Most input positions start
/// no needle's first two bytes, so one bit test skips them; collisions only
/// cost a needle comparison.
const NEEDLE_PAIRS: [u64; 64] = build_needle_pairs();

const fn pair_hash(first: u8, second: u8) -> usize {
    ((first as usize) << 4 ^ second as usize) & 4095
}

const fn build_needle_pairs() -> [u64; 64] {
    let mut table = [0_u64; 64];
    let mut index = 0;
    while index < NEEDLES.len() {
        let needle = NEEDLES[index].0;
        let hash = pair_hash(needle[0], needle[1]);
        table[hash >> 6] |= 1 << (hash & 63);
        index += 1;
    }
    table
}

const fn build_first_needle() -> [u8; 256] {
    let mut table = [NO_NEEDLE; 256];
    let mut index = 0;
    while index < NEEDLES.len() {
        let first_byte = NEEDLES[index].0[0] as usize;
        if table[first_byte] == NO_NEEDLE {
            table[first_byte] = index as u8;
        }
        index += 1;
    }
    table
}

const fn build_past_last_needle() -> [u8; 256] {
    let mut table = [0_u8; 256];
    let mut index = 0;
    while index < NEEDLES.len() {
        table[NEEDLES[index].0[0] as usize] = (index + 1) as u8;
        index += 1;
    }
    table
}

const fn build_signal_bits_by_first_byte() -> [u32; 256] {
    let mut table = [0_u32; 256];
    let mut index = 0;
    while index < NEEDLES.len() {
        let (needle, bit) = NEEDLES[index];
        table[needle[0] as usize] |= bit;
        index += 1;
    }
    table
}

impl Signals {
    pub fn compute(input: &[u8]) -> Self {
        let mut bits = 0_u32;
        // Every needle is at least two bytes long, so none starts at the last byte.
        for (offset, pair) in input.windows(2).enumerate() {
            let hash = pair_hash(pair[0], pair[1]);
            if NEEDLE_PAIRS[hash >> 6] >> (hash & 63) & 1 == 0 {
                continue;
            }
            let first = FIRST_NEEDLE[input[offset] as usize];
            if first == NO_NEEDLE {
                continue;
            }
            if bits & SIGNAL_BITS_BY_FIRST_BYTE[input[offset] as usize]
                == SIGNAL_BITS_BY_FIRST_BYTE[input[offset] as usize]
            {
                continue;
            }
            let past_last = PAST_LAST_NEEDLE[input[offset] as usize];
            for &(needle, bit) in &NEEDLES[first as usize..past_last as usize] {
                // Checking the second byte inline rejects hash collisions and other
                // needles that share the first byte without an out-of-line comparison call.
                if bits & bit == 0
                    && input[offset + 1] == needle[1]
                    && input[offset..].starts_with(needle)
                {
                    bits |= bit;
                }
            }
            if bits == ALL_SIGNALS {
                break;
            }
        }
        Self { bits }
    }

    pub fn cargo_test(self) -> bool {
        self.bits & CARGO_TEST != 0
    }

    pub fn jest(self) -> bool {
        self.bits & JEST != 0
    }

    pub fn js_test(self) -> bool {
        self.bits & JS_TEST != 0
    }

    pub fn tsc(self) -> bool {
        self.bits & TSC != 0
    }

    pub fn go_test(self) -> bool {
        self.bits & GO_TEST != 0
    }

    pub fn pytest(self) -> bool {
        self.bits & PYTEST != 0
    }

    pub fn npm_install(self) -> bool {
        self.bits & NPM_INSTALL != 0
    }
}

#[cfg(test)]
mod tests {
    use super::{NEEDLES, Signals};

    fn naive(input: &[u8]) -> Signals {
        let bits = NEEDLES
            .iter()
            .filter(|(needle, _)| input.windows(needle.len()).any(|window| window == *needle))
            .fold(0, |bits, (_, bit)| bits | bit);
        Signals { bits }
    }

    #[test]
    fn compute_matches_naive_search() {
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..5_000 {
            let mut input = Vec::new();
            for _ in 0..next() % 12 {
                let (needle, _) = NEEDLES[(next() % NEEDLES.len() as u64) as usize];
                // Append a random prefix of a needle, so inputs hold full matches,
                // near misses and matches cut off at the end of the input.
                let len = 1 + (next() % needle.len() as u64) as usize;
                input.extend_from_slice(&needle[..len.max(needle.len() * (next() % 2) as usize)]);
                input.push(b" \tx\n"[(next() % 4) as usize]);
            }
            input.truncate((next() % (input.len() as u64 + 1)) as usize);
            assert_eq!(
                Signals::compute(&input),
                naive(&input),
                "{:?}",
                String::from_utf8_lossy(&input)
            );
        }
    }
}
