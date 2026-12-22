use std::ops::Range;

/// Splits a shell call at top-level `&&`, `||`, `;` and newlines and returns
/// the span of each non-blank command. Joining the spans with the bytes between
/// them gives back the call, so a caller can insert text without touching
/// anything else.
///
/// This is not a shell parser. A pipeline stays inside one span. Syntax that
/// could hide a boundary, capture or redirect the output of later commands, or
/// run a command repeatedly returns `None`, which leaves the whole call alone.
pub(super) fn split(call: &[u8]) -> Option<Vec<Range<usize>>> {
    let mut commands = Vec::new();
    let mut start = 0;
    let mut index = 0;
    let mut quote = None;
    while let Some(&byte) = call.get(index) {
        let rest = &call[index..];
        let mut width = 1;
        if quote == Some(b'\'') {
            if byte == b'\'' {
                quote = None;
            }
        } else if byte == b'\\' {
            width = 2;
        } else if byte == b'`' || rest.starts_with(b"$(") || rest.starts_with(b"${") {
            return None;
        } else if quote.is_some() {
            if byte == b'"' {
                quote = None;
            }
        } else {
            let previous = index.checked_sub(1).map(|before| call[before]);
            let separator = match byte {
                b'\'' | b'"' => {
                    // `$'...'` has its own escape rules.
                    if previous == Some(b'$') {
                        return None;
                    }
                    quote = Some(byte);
                    0
                }
                b'(' | b')' | b'{' | b'}' | b'\r' => return None,
                b'#' if previous.is_none_or(|before| {
                    before.is_ascii_whitespace() || b";|&".contains(&before)
                }) =>
                {
                    return None;
                }
                _ if rest.starts_with(b"<<") || rest.starts_with(b"[[") => return None,
                _ if rest.starts_with(b"&&") || rest.starts_with(b"||") => 2,
                // `2>&1` and `&>file` are redirects; any other `&` backgrounds.
                b'&' if previous != Some(b'>') && rest.get(1) != Some(&b'>') => return None,
                b';' => 1,
                // A pipeline continues after a trailing `|`.
                b'\n' if !call[start..index].trim_ascii_end().ends_with(b"|") => 1,
                _ => 0,
            };
            if separator > 0 {
                push_command(&mut commands, call, start..index)?;
                start = index + separator;
                width = separator;
            }
        }
        index += width;
    }
    if quote.is_some() {
        return None;
    }
    push_command(&mut commands, call, start..call.len())?;
    Some(commands)
}

fn push_command(commands: &mut Vec<Range<usize>>, call: &[u8], span: Range<usize>) -> Option<()> {
    let command = call[span.clone()].trim_ascii_start();
    let word = command
        .split(u8::is_ascii_whitespace)
        .next()
        .unwrap_or_default();
    // Every loop and conditional has a `do` or `then` in command position, and
    // `exec` can redirect everything that follows it.
    if matches!(word, b"do" | b"then" | b"exec") {
        return None;
    }
    if !command.is_empty() {
        commands.push(span.end - command.len()..span.end);
    }
    Some(())
}
