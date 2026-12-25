use crate::filters::is_newline;

pub(super) fn compact_npm_install(stdout: &[u8], stderr: &[u8]) -> Vec<u8> {
    if (looks_like_pnpm(stdout) || looks_like_pnpm(stderr))
        && let Some(output) = pnpm::compact_install(stdout, stderr)
    {
        return output;
    }
    if looks_like_npm(stdout) || looks_like_npm(stderr) {
        return compact_npm(stdout, stderr);
    }
    if (looks_like_bun_yarn(stdout) || looks_like_bun_yarn(stderr))
        && let Some(output) = compact_bun_yarn(stdout, stderr)
    {
        return output;
    }
    let mut output = Vec::new();
    for input in [stdout, stderr] {
        for raw in input.split(is_newline) {
            let clean = strip_ansi(raw);
            let line = trim_ascii(&clean);
            if !line.is_empty() && should_keep_install_line(line) {
                append_line(&mut output, kept_text(&clean));
            }
        }
    }
    if output.is_empty() {
        output.extend_from_slice(b"up to date\n");
    }
    output
}

fn looks_like_pnpm(input: &[u8]) -> bool {
    [
        b"Packages: +".as_slice(),
        b"Packages: -",
        b"Progress: ",
        b"Lockfile is up to date",
        b"\ndependencies:\n",
        b"\ndevDependencies:\n",
    ]
    .iter()
    .any(|needle| find_subslice(input, needle).is_some())
}
use super::bun_yarn::{compact_bun_yarn, looks_like_npm};
use super::exact::trim_ascii;
use super::npm::{compact_npm, kept_text, should_keep_install_line};
use super::pnpm::{self, looks_like_bun_yarn};
use super::{append_line, find_subslice, strip_ansi};
