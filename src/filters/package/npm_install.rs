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
    let (mut added, mut removed) = (Vec::new(), Vec::new());
    for input in [stdout, stderr] {
        for raw in input.split(is_newline) {
            let clean = strip_ansi(raw);
            let line = trim_ascii(&clean);
            // Composer lists a package when it changes the lock file, when it
            // downloads it and when it installs it. An installation from an
            // unchanged lock file lists only the packages that are in there.
            if let Some(package) = line.strip_prefix(b"- Locking ") {
                added.push(package.to_vec());
            } else if let Some(package) = line.strip_prefix(b"- Removing ") {
                if !removed.iter().any(|known| known == package) {
                    removed.push(package.to_vec());
                }
            } else if !line.is_empty() && should_keep_install_line(line) {
                append_line(&mut output, kept_text(&clean));
            }
        }
    }
    write_name_summary(&mut output, b"deps", b'-', &removed);
    write_name_summary(&mut output, b"deps", b'+', &added);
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
use super::npm::{compact_npm, kept_text, should_keep_install_line, write_name_summary};
use super::pnpm::{self, looks_like_bun_yarn};
use super::{append_line, find_subslice, strip_ansi};
