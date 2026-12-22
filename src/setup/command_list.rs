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
                b'&' if rest.get(1) != Some(&b'>')
                    && (previous != Some(b'>') || call[..index].ends_with(b"\\>")) =>
                {
                    return None;
                }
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
    if runs_later_text_differently(command) {
        return None;
    }
    if !command.is_empty() {
        commands.push(span.end - command.len()..span.end);
    }
    Some(())
}

/// Whether a command opens a loop or conditional, or can redirect or background
/// what follows it. Zsh allows `for x in a; cmd`, so `do` is no reliable marker.
fn runs_later_text_differently(command: &[u8]) -> bool {
    for word in command.split(u8::is_ascii_whitespace) {
        let word: Vec<u8> = word
            .iter()
            .copied()
            .filter(|byte| !b"\\'\"".contains(byte))
            .collect();
        match word.as_slice() {
            b"" | b"!" | b"time" | b"command" | b"builtin" | b"noglob" | b"nocorrect" => {}
            b"exec" | b"eval" | b"coproc" | b"for" | b"foreach" | b"select" | b"repeat"
            | b"while" | b"until" | b"if" | b"case" | b"function" => return true,
            // Options of a prefix, as in `time -p while` and `command -p exec`.
            word if word.starts_with(b"-") => {}
            // `LC_ALL=C exec` and `>file exec` still run `exec`.
            word if word.contains(&b'<') || word.contains(&b'>') => return true,
            word if word.contains(&b'=') => {}
            _ => return false,
        }
    }
    false
}
