use crate::filters::{is_blank, is_newline};

pub(super) fn collapse_table(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    for line in input.split(is_newline) {
        if line.is_empty() {
            continue;
        }
        let mut first = true;
        for field in line.split(is_blank).filter(|field| !field.is_empty()) {
            if !first {
                output.push(b' ');
            }
            first = false;
            output.extend_from_slice(field);
        }
        output.push(b'\n');
    }
    output
}

pub(super) fn strip_prefix_ignore_ascii_case<'a>(
    input: &'a [u8],
    prefix: &[u8],
) -> Option<&'a [u8]> {
    input
        .get(..prefix.len())
        .filter(|head| head.eq_ignore_ascii_case(prefix))
        .map(|_| &input[prefix.len()..])
}
