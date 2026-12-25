use super::super::{append_line, find_subslice, is_newline, strip_ansi_csi as strip_ansi};
use super::RecognizedStream;
use crate::filters::starts_with_any;

/// Shortens an `ansible-playbook` run. Hosts with the same result share a line,
/// and everything Ansible says about a failure stays.
pub(super) fn classify_ansible(input: &[u8]) -> Option<RecognizedStream> {
    let input = strip_ansi(input);
    if !input.starts_with(b"PLAY [") && find_subslice(&input, b"\nPLAY [").is_none() {
        return None;
    }
    let mut output = Vec::with_capacity(input.len() / 2);
    let mut results = Results::default();
    let mut in_recap = false;
    let mut blank_lines = 0;
    let mut lines = input.split(is_newline).peekable();
    while let Some(line) = lines.next() {
        if line.is_empty() {
            blank_lines += 1;
            continue;
        }
        let blank_lines = std::mem::take(&mut blank_lines);
        if blank_lines > 0 && line.starts_with(b" ") {
            // Part of a value that is shown over several lines.
            results.finish(&mut output);
            output.resize(output.len() + blank_lines, b'\n');
        }
        if starts_with_any(
            line,
            &[
                b"PLAY [".as_slice(),
                b"TASK [",
                b"RUNNING HANDLER [",
                b"PLAY RECAP ",
            ],
        ) && line.ends_with(b"*")
        {
            results.finish(&mut output);
            in_recap = line.starts_with(b"PLAY RECAP ");
            let stars = line.iter().rev().take_while(|byte| **byte == b'*').count();
            append_line(&mut output, line[..line.len() - stars].trim_ascii_end());
            continue;
        }
        // Callback plugins can print timings below the recap.
        if in_recap && find_subslice(line, b" : ok=").is_some() {
            append_recap(&mut output, line);
            continue;
        }
        if let Some((status, host, rest)) = result(line) {
            let mut rest = rest.to_vec();
            if rest.ends_with(b" => {") {
                // A line break cannot be inside a JSON string.
                for line in lines.by_ref() {
                    rest.extend_from_slice(line.trim_ascii_start());
                    if line == b"}" {
                        break;
                    }
                }
            }
            if find_subslice(&rest, b"\"stdout\": ").is_some() {
                drop_list(&mut rest, b"\"stdout_lines\": [");
            }
            if find_subslice(&rest, b"\"stderr\": ").is_some() {
                drop_list(&mut rest, b"\"stderr_lines\": [");
            }
            results.add(&mut output, status, host, &rest);
            continue;
        }
        results.finish(&mut output);
        append_line(&mut output, line);
        if line.starts_with(b"Origin: ") {
            // The lines around that place, then `^ column 7`.
            lines.next_if(|line| line.is_empty());
            while lines.next_if(|line| is_quoted_source(line)).is_some() {}
        }
    }
    results.finish(&mut output);
    Some(RecognizedStream::Diagnostics(output))
}

/// Results waiting for another host that ended the same way.
#[derive(Default)]
struct Results {
    status: Vec<u8>,
    hosts: Vec<u8>,
    last_host: Vec<u8>,
    rest: Vec<u8>,
}

impl Results {
    fn add(&mut self, output: &mut Vec<u8>, status: &[u8], host: &[u8], rest: &[u8]) {
        let same_status = !self.hosts.is_empty() && self.status == status;
        if same_status && self.rest == rest && self.last_host != host {
            self.hosts.extend_from_slice(b", ");
            self.hosts.extend_from_slice(host);
        } else if same_status
            && self.hosts == host
            && let Some(item) = rest.strip_prefix(b" => ")
            && item.starts_with(b"(item=")
            && item.ends_with(b")")
        {
            self.rest.extend_from_slice(b", ");
            self.rest.extend_from_slice(item);
        } else {
            self.finish(output);
            self.status = status.to_vec();
            self.hosts = host.to_vec();
            self.rest = rest.to_vec();
        }
        self.last_host = host.to_vec();
    }

    fn finish(&mut self, output: &mut Vec<u8>) {
        if !self.hosts.is_empty() {
            for part in [&self.status, &b": "[..], &self.hosts, &self.rest, b"\n"] {
                output.extend_from_slice(part);
            }
            self.hosts.clear();
        }
    }
}

/// Splits `changed: [web1] => (item=a)` into its status, host and the rest.
fn result(line: &[u8]) -> Option<(&[u8], &[u8], &[u8])> {
    let start = find_subslice(line, b": [")?;
    let status = &line[..start];
    if !matches!(
        status,
        b"ok" | b"changed" | b"skipping" | b"fatal" | b"failed" | b"unreachable"
    ) {
        return None;
    }
    let end = start + 2 + line[start..].iter().position(|byte| *byte == b']')? - 1;
    Some((status, &line[start + 2..end], &line[end..]))
}

/// Removes a list of strings that repeats another field line by line.
fn drop_list(text: &mut Vec<u8>, name: &[u8]) {
    let Some(start) = find_subslice(text, name) else {
        return;
    };
    let mut in_string = false;
    let mut escaped = false;
    for index in start + name.len()..text.len() {
        match text[index] {
            _ if escaped => escaped = false,
            b'\\' => escaped = in_string,
            b'"' => in_string = !in_string,
            b']' if !in_string => {
                let mut end = index + 1;
                let mut start = start;
                if text[end..].starts_with(b", ") {
                    end += 2;
                } else if text[end..].starts_with(b",") {
                    end += 1;
                } else {
                    start -= text[..start]
                        .iter()
                        .rev()
                        .take_while(|byte| b", ".contains(byte))
                        .count();
                }
                text.drain(start..end);
                return;
            }
            _ => {}
        }
    }
}

/// `10     - name: Check service` or `         ^ column 7`.
fn is_quoted_source(line: &[u8]) -> bool {
    let line = line.trim_ascii_start();
    let digits = line.iter().take_while(|byte| byte.is_ascii_digit()).count();
    line.starts_with(b"^ column ")
        || digits > 0 && line.get(digits).is_none_or(|byte| *byte == b' ')
}

/// `web1 : ok=5 changed=3 failed=0` without the padding and the zeros that
/// mean nothing happened. `failed=0` stays.
fn append_recap(output: &mut Vec<u8>, line: &[u8]) {
    let mut words = line
        .split(|byte| *byte == b' ')
        .filter(|word| !word.is_empty());
    output.extend_from_slice(words.next().unwrap_or_default());
    for word in words {
        let count = word.contains(&b'=');
        if !count || !word.ends_with(b"=0") || word == b"failed=0" {
            output.push(b' ');
            output.extend_from_slice(word);
        }
    }
    output.push(b'\n');
}
