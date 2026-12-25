use std::borrow::Cow;
use std::io::{self, Read, Write};

use crate::filters::{FilterError, FilterOutput};
use crate::filters::{data, generic, git, infra, listing, package, test_tools};
use crate::signals::Signals;

pub const MAX_PIPE_INPUT_BYTES: usize = 16 * 1024 * 1024;
const READ_BUFFER_BYTES: usize = 32 * 1024;

pub type GateFn = fn(Signals) -> bool;
pub type MatchFn = fn(&[u8]) -> bool;
pub type ApplyFn = fn(&[u8]) -> Result<FilterOutput, FilterError>;
type TryApplyFn = fn(&[u8]) -> Result<Option<FilterOutput>, FilterError>;
type SignaledApplyFn = fn(&[u8], Signals) -> Result<Option<FilterOutput>, FilterError>;

#[derive(Clone, Copy)]
pub struct FilterSpec {
    pub name: &'static str,
    gate: Option<GateFn>,
    route: Route,
}

#[derive(Clone, Copy)]
enum Route {
    Matched {
        matches: MatchFn,
        apply: ApplyFn,
    },
    TryApply(TryApplyFn),
    /// Tries filters with the input's signals, which the gate has computed.
    Signaled(SignaledApplyFn),
}

impl FilterSpec {
    pub const fn new(name: &'static str, gate: GateFn, matches: MatchFn, apply: ApplyFn) -> Self {
        Self {
            name,
            gate: Some(gate),
            route: Route::Matched { matches, apply },
        }
    }

    pub const fn ungated(name: &'static str, matches: MatchFn, apply: ApplyFn) -> Self {
        Self {
            name,
            gate: None,
            route: Route::Matched { matches, apply },
        }
    }

    const fn routed(name: &'static str, gate: Option<GateFn>, try_apply: TryApplyFn) -> Self {
        Self {
            name,
            gate,
            route: Route::TryApply(try_apply),
        }
    }
}

const DEFAULT_FILTERS: &[FilterSpec] = &[
    FilterSpec::routed("git", None, git::try_apply_matched),
    FilterSpec {
        name: "test-tools",
        gate: Some(test_tools_gate),
        route: Route::Signaled(test_tools::try_apply_signaled),
    },
    FilterSpec::ungated(
        "container",
        data::matches_container_pipe,
        data::apply_container_pipe,
    ),
    FilterSpec::new(
        "package",
        package_gate,
        package::matches_pipe,
        package::apply_pipe,
    ),
    FilterSpec::routed("listing", None, listing::try_apply_matched),
    FilterSpec::ungated("curl", infra::matches_curl_pipe, infra::apply_curl_pipe),
    FilterSpec::ungated("generic", generic::matches, generic::apply_matched),
];

// Every input the package pipe matcher accepts contains an npm-install signal needle.
fn package_gate(signals: Signals) -> bool {
    signals.npm_install()
}

fn test_tools_gate(signals: Signals) -> bool {
    signals.cargo_test()
        || signals.jest()
        || signals.js_test()
        || signals.tsc()
        || signals.go_test()
        || signals.pytest()
}

#[derive(Debug)]
pub struct DispatchResult<'a> {
    pub bytes: Cow<'a, [u8]>,
    pub filter_name: &'static str,
    pub evidence: crate::filters::EvidenceClass,
}

pub fn run(reader: &mut dyn Read, writer: &mut dyn Write) -> io::Result<()> {
    let mut retained = Vec::with_capacity(READ_BUFFER_BYTES);
    let mut chunk = [0_u8; READ_BUFFER_BYTES];
    loop {
        let read = reader.read(&mut chunk)?;
        if read == 0 {
            writer.write_all(&filter_bytes(&retained))?;
            return Ok(());
        }
        if retained.len() + read >= MAX_PIPE_INPUT_BYTES {
            writer.write_all(&retained)?;
            writer.write_all(&chunk[..read])?;
            // Release the retained input before streaming the remainder.
            drop(retained);
            io::copy(reader, writer)?;
            return Ok(());
        }
        retained.extend_from_slice(&chunk[..read]);
    }
}

pub fn filter_bytes(input: &[u8]) -> Vec<u8> {
    filter(input).bytes.into_owned()
}

pub fn filter(input: &[u8]) -> DispatchResult<'_> {
    dispatch(input, DEFAULT_FILTERS)
}

pub fn dispatch_with_filters(input: &[u8], filters: &[FilterSpec]) -> Vec<u8> {
    dispatch(input, filters).bytes.into_owned()
}

fn dispatch<'a>(input: &'a [u8], filters: &[FilterSpec]) -> DispatchResult<'a> {
    let mut signals = None;
    for filter in filters {
        if filter
            .gate
            .is_some_and(|gate| !gate(*signals.get_or_insert_with(|| Signals::compute(input))))
        {
            continue;
        }
        let candidate = match filter.route {
            Route::TryApply(try_apply) => match try_apply(input) {
                Ok(Some(candidate)) => candidate,
                Ok(None) => continue,
                Err(_) => return passthrough(input),
            },
            Route::Signaled(try_apply) => {
                let signals = *signals.get_or_insert_with(|| Signals::compute(input));
                match try_apply(input, signals) {
                    Ok(Some(candidate)) => candidate,
                    Ok(None) => continue,
                    Err(_) => return passthrough(input),
                }
            }
            Route::Matched { matches, apply } => {
                if !matches(input) {
                    continue;
                }
                match apply(input) {
                    Ok(candidate) => candidate,
                    Err(_) => return passthrough(input),
                }
            }
        };
        return DispatchResult {
            bytes: Cow::Owned(candidate.bytes),
            filter_name: filter.name,
            evidence: candidate.evidence,
        };
    }
    passthrough(input)
}

fn passthrough(input: &[u8]) -> DispatchResult<'_> {
    DispatchResult {
        bytes: Cow::Borrowed(input),
        filter_name: "passthrough",
        evidence: crate::filters::EvidenceClass::ByteExact,
    }
}

#[cfg(test)]
mod tests {
    use super::{Signals, package, package_gate};

    #[test]
    fn package_gate_admits_every_npm_install_shape() {
        let inputs: &[&[u8]] = &[
            b"added 12 packages in 3s",
            b"\nup to date, audited 40 packages",
            b"x up to date packages",
            b"audited 40 packages",
            b"npm error code E404",
            b"npm ERR! missing script",
            b"npm WARN deprecated",
            b"npm warn deprecated",
            b"Packages: +12",
            b"Packages: -3",
            b"Already up to date",
            b"3 packages installed [1.2s]",
            b"success Saved 1 new dependency.",
            b"Package operations: 1 install",
            b"Lock file operations: 1 install",
            b"Nothing to install or update",
            b"No security vulnerability advisories found",
            b"Your requirements could not be resolved",
            b"Done in 1.5s.",
        ];
        for input in inputs {
            assert!(
                package::matches_pipe(input),
                "{}",
                String::from_utf8_lossy(input)
            );
            assert!(
                package_gate(Signals::compute(input)),
                "{}",
                String::from_utf8_lossy(input)
            );
        }
    }
}
