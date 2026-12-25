use crate::filters::{append_line, find_subslice, is_newline};

/// Shortens the log of a Dependabot job: requests that succeeded, helper
/// processes that exited with 0, times and the padding of the error table go.
pub(crate) fn compact_in_script(input: &[u8]) -> Option<Vec<u8>> {
    find_subslice(input, b"updater | ")?;
    find_subslice(input, b" INFO <job_")?;
    let exited: Vec<(&[u8], bool)> = input
        .split(is_newline)
        .filter_map(|line| exited_process(message(line)?.1))
        .collect();
    // A process that never ended was still running when the job stopped.
    let succeeded = |pid| exited.contains(&(pid, true)) && !exited.contains(&(pid, false));
    let mut output = Vec::with_capacity(input.len() / 4);
    let text = input.strip_suffix(b"\n").unwrap_or(input);
    for line in text.split(is_newline) {
        if line.starts_with(b"+-") && line.iter().all(|byte| b"+-".contains(byte)) {
            continue;
        }
        if line.starts_with(b"|") {
            append_squeezed(&mut output, line);
            continue;
        }
        let Some((level, text)) = message(line) else {
            append_line(&mut output, line);
            continue;
        };
        let started = text
            .strip_prefix(b"Started process PID: ")
            .map(|rest| rest.split(|byte| *byte == b' ').next().unwrap_or(rest));
        if is_succeeded_request(text)
            || started.is_some_and(succeeded)
            || exited_process(text).is_some_and(|(_, succeeded)| succeeded)
            || text.starts_with(b"Total execution time: ")
            || text.starts_with(b"DEBUG filter_excluded: ")
        {
            continue;
        }
        if level != b"INFO" {
            output.extend_from_slice(level);
            output.push(b' ');
        }
        if text.starts_with(b"Job definition: ") {
            append_job(&mut output, text);
        } else {
            append_line(&mut output, text);
        }
    }
    Some(output)
}

/// Splits `updater | 2026/12/24 23:41:33 INFO <job_18> Finished` into its level
/// and message. A row of the proxy has no level.
fn message(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let line = line
        .strip_prefix(b"updater | ")
        .or_else(|| line.strip_prefix(b"  proxy | "))
        .unwrap_or(line);
    let (time, rest) = line.split_at_checked(b"2026/12/24 23:41:33 ".len())?;
    let is_time = time
        .iter()
        .zip(b"0000/00/00 00:00:00 ")
        .all(|(byte, kind)| {
            if *kind == b'0' {
                byte.is_ascii_digit()
            } else {
                byte == kind
            }
        });
    if !is_time {
        return None;
    }
    let level = rest.iter().take_while(|byte| byte.is_ascii_uppercase());
    let (level, text) = rest.split_at(level.count());
    let Some(job) = text.strip_prefix(b" <job_") else {
        return Some((b"INFO", rest.strip_prefix(b"INFO ").unwrap_or(rest)));
    };
    let end = find_subslice(job, b"> ")?;
    Some((level, &job[end + 2..]))
}

/// `[002] GET https://…`, `[002] 200 https://…` and the login before them.
fn is_succeeded_request(text: &[u8]) -> bool {
    let Some(rest) = text.strip_prefix(b"[") else {
        return false;
    };
    let digits = rest.iter().take_while(|byte| byte.is_ascii_digit()).count();
    let Some(rest) = rest[digits..].strip_prefix(b"] ") else {
        return false;
    };
    let word = rest.split(|byte| *byte == b' ').next().unwrap_or(rest);
    rest.starts_with(b"* authenticating ")
        || matches!(
            word,
            b"GET" | b"HEAD" | b"POST" | b"PUT" | b"PATCH" | b"DELETE" | b"CONNECT"
        )
        || word.len() == 3 && matches!(word[0], b'2' | b'3')
}

/// `Process PID: 1300 completed with status: pid 1300 exit 1`
fn exited_process(text: &[u8]) -> Option<(&[u8], bool)> {
    let rest = text.strip_prefix(b"Process PID: ")?;
    let end = find_subslice(rest, b" completed with status: ")?;
    Some((&rest[..end], rest.ends_with(b" exit 0")))
}

/// Leaves out the open pull requests and the switches of Dependabot itself.
fn append_job(output: &mut Vec<u8>, mut text: &[u8]) {
    for key in [&b"\"existing-pull-requests\":"[..], b"\"experiments\":"] {
        let Some(start) = find_subslice(text, key).map(|start| start + key.len()) else {
            continue;
        };
        if !text[start..].starts_with(b"[") && !text[start..].starts_with(b"{") {
            continue;
        }
        let mut depth = 0usize;
        let Some(length) = text[start..].iter().position(|byte| {
            match byte {
                b'[' | b'{' => depth += 1,
                b']' | b'}' => depth = depth.saturating_sub(1),
                _ => {}
            }
            depth == 0
        }) else {
            continue;
        };
        output.extend_from_slice(&text[..start]);
        output.extend_from_slice("…".as_bytes());
        text = &text[start + length + 1..];
    }
    append_line(output, text);
}

fn append_squeezed(output: &mut Vec<u8>, line: &[u8]) {
    let mut previous = 0;
    for byte in line {
        if !(*byte == b' ' && previous == b' ') {
            output.push(*byte);
        }
        previous = *byte;
    }
    output.push(b'\n');
}
