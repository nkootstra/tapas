use crate::filters::is_newline;

pub(super) fn is_logs_invocation(command: &[u8], argv: &[&[u8]]) -> bool {
    command == b"kubectl" && argv.get(1).copied() == Some(b"logs")
        || command == b"docker" && argv.get(1).copied() == Some(b"logs")
        || command == b"docker-compose" && argv.get(1).copied() == Some(b"logs")
        || command == b"docker"
            && argv.get(1).copied() == Some(b"compose")
            && argv.get(2).copied() == Some(b"logs")
}

pub(super) fn compact_logs(stdout: &[u8], stderr: &[u8], compose: bool) -> Vec<u8> {
    let mut output = Vec::with_capacity(stdout.len() + stderr.len());
    scan_logs(stdout, &mut output, compose);
    scan_logs(stderr, &mut output, compose);
    output
}

fn scan_logs(input: &[u8], output: &mut Vec<u8>, compose: bool) {
    let mut run = LogRun::new(compose);
    for raw in input.split(is_newline) {
        let clean = strip_ansi(raw);
        let line = clean.trim_ascii_end();
        if line.is_empty() {
            run.finish(output);
        } else {
            run.push(line, output);
        }
    }
    run.finish(output);
}

use super::{LogRun, strip_ansi};
