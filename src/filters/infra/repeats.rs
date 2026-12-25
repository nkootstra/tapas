use super::super::is_newline;
use std::collections::HashMap;

/// Jobs that run the same step on several systems often fail with the same
/// text. Shows lines that an earlier line is also followed by once, below that
/// earlier line. The line itself stays, so every job still says what it found.
pub(super) fn fold_repeated_runs(input: &[u8]) -> Vec<u8> {
    let mut shown: Vec<&[u8]> = Vec::new();
    // Where each line is shown. `None` when that is more than one place, as a
    // reader could not tell which of them a repeated line refers to.
    let mut places: HashMap<&[u8], Option<usize>> = HashMap::new();
    let mut output = Vec::with_capacity(input.len());
    let lines: Vec<_> = input.split_inclusive(is_newline).collect();
    let mut index = 0;
    while let Some(line) = lines.get(index) {
        output.extend_from_slice(line);
        index += 1;
        if let Some(Some(place)) = places.get(line) {
            let same = shown[place + 1..]
                .iter()
                .zip(&lines[index..])
                .take_while(|(above, line)| above == line)
                .count();
            let bytes: usize = lines[index..index + same]
                .iter()
                .map(|line| line.len())
                .sum();
            if same >= 3 && bytes >= MIN_BYTES {
                output.extend_from_slice(
                    format!("  [then the same {same} lines as above]\n").as_bytes(),
                );
                index += same;
                shown.push(b"");
                continue;
            }
        }
        places
            .entry(line)
            .and_modify(|place| *place = None)
            .or_insert(Some(shown.len()));
        shown.push(line);
    }
    output
}

const MIN_BYTES: usize = 150;
