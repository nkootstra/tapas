# Manual wrapper comparison

Run from the checkout with Python 3.11+, Git 2.28+ and a Unix host.

```sh
cargo build --locked
python3 scripts/compare_output.py --binary target/debug/tapas > report.json
```

Add `--candidate /absolute/path/to/wrapper` to run a second trusted executable
with the same argument list. Verify its digest before running. For an executable
requiring offline settings, supply a local launcher that sets them and uses
`exec` with `"$@"`. The report hashes the launcher in that case. Record the
underlying executable digest separately. The runner replaces the environment,
uses disposable homes and repositories, disables Git transports and provides
only the traced command on PATH. This does not sandbox arbitrary executables.

[Workloads](workloads.json) define required literal facts per stream, forbidden
substrings across both streams and expected exits. The Git shim records arguments
and executes real Git. The pytest and Docker substitutes accept only the listed
arguments. The Docker substitute waits for the reader to see `worker ready`
on stdout before sending its warning and final message. If the reader fails
to acknowledge readiness within five seconds, the producer exits with an
error. This catches wrappers that buffer output until exit. No daemon is contacted.
A missing call, extra call, or argument change makes that row incomparable.
An exit of 1 after a complete report means at least one check failed or a call
differed. Inspect the trace before attributing a difference to a filter.
The 10-second per-invocation timeout aborts the run.

With `--candidate`, use the `paired` section for a direct comparison. The
individual summaries can cover different workloads. The paired totals include
a workload only if all three runs pass their fact, exit and argument checks.
Inspect `included` and `excluded` before drawing conclusions. A negative
reduction means output grew. Both reductions are null if the common workloads
have zero total native bytes. The report still exits 1 on any failed check.

## Real pytest comparison

Supply the path to a trusted pytest console script to add three real runs.
The six default workloads, including the controlled pytest substitute, stay
unchanged. You can combine this option with `--uv` and `--candidate`.

```sh
python3 scripts/compare_output.py --binary target/debug/tapas --pytest "$(command -v pytest)" > report.json
```

The runner copies one test module into each disposable project and disables
third-party plugin autoload. It checks a mapping assertion with differing
values, a missing fixture with its source line, and a passing test with a
warning alongside a skipped test. The last case must keep both diagnostics
even though pytest exits successfully. The shim rejects extra arguments.
The report hashes the console script. Record the installed pytest version
separately because the script can load different versions of the module.

These cases were exercised with pytest 8.4.2. Paths, timings and available
fixtures can change output sizes. Treat byte counts as observations for the
reported environment.

## Offline package comparison

To add three real package listing workloads, supply a trusted uv executable.
The default six workloads still run without uv.

```sh
python3 scripts/compare_output.py --binary target/debug/tapas --uv "$(command -v uv)" > report.json
```

Each invocation gets a fresh virtual environment containing only synthetic
metadata for 60 distributions. No packages are installed. The shim traces
arguments and passes only the three listed forms to uv with network access
and interpreter downloads disabled. The report includes the uv executable
digest. Environment creation happens outside the measured interval.

The table check verifies the native names and versions, then accepts unchanged
output or the same ordered rows without headings and padding. It requires exact
stderr. The JSON and freeze checks require byte-exact output on both streams.
On macOS arm64 with uv 0.8.23 and Tapas at `7ad937d`, the plain table went
from 2,302 to 677 stdout bytes. JSON stayed at 2,059 bytes and freeze at 737.
All three had empty stderr. These sizes depend on the fixture and tool version.

## Version 1 sample

One manual run on macOS arm64 with Git 2.50.1 and a debug build at
`1f5a6d6`. Counts are stdout + stderr bytes. Every row matched its required
facts, child arguments and exit. The porcelain and follow streams matched
byte for byte.

| Workload | Native | Tapas | Saved | Exit |
| --- | ---: | ---: | ---: | ---: |
| Clean | 53 + 0 | 15 + 0 | 38 | 0 |
| Dirty | 271 + 0 | 21 + 0 | 250 | 0 |
| Rename | 135 + 0 | 38 + 0 | 97 | 0 |
| Porcelain with NUL | 15 + 0 | 15 + 0 | 0 | 0 |
| Assertion substitute | 416 + 0 | 280 + 0 | 136 | 1 |
| Follow substitute | 28 + 15 | 28 + 15 | 0 | 0 |

The [report schema](report.schema.json) describes the JSON output. Reduction
is signed bytes saved divided by total native bytes across comparable cases
for each wrapper (521 / 933 here). A zero denominator gives null. Compare
wrappers only on common cases. This sample measures neither tokens nor cost.

Times include shim startup, use pipes, and have one observation per invocation.
First byte can come from either stream. The five-second readiness limit only applies to the follow substitute. This check
cannot establish sustained streaming, terminal behavior, actual pytest or
Docker compatibility, automatic routing, memory use, truncation or recovery.
Fact lists only detect the specified omissions and contradictions.
