# Tapas

Tapas reduces the tokens consumed by command-line output before that output reaches a coding agent. It is the maintained Rust successor to the archived [smll](https://github.com/nkootstra/smll) project, and it owns its command catalog and regression corpus directly.

Tapas intentionally has no `smll` executable alias, `SMLL_` environment aliases, or automatic `~/.smll` migration.

## Results

Tapas is validated against a static regression corpus of representative Git, test, build, package, listing, infrastructure, and log output (`tests/regression/`). Every filter is required to keep exit status and actionable facts intact, and to leave the output readable for an agent; compaction that would drop a fact falls open to the raw output instead. Intentional divergences from the historical smll behavior are documented in `tests/regression/intentional-differences.json`.

This is a deterministic regression guarantee, not a claim about every model, prompt, or billing tokenizer. Exit status and actionable facts are the primary compatibility gates.

Output sizes in bytes from single real runs. Your sizes depend on the project:

| Command | Without Tapas | With Tapas |
| --- | ---: | ---: |
| `biome ci` | 70,497 | 1,917 |
| `xcodebuild test`, failing | 35,053 | 1,869 |
| `pnpm audit` | 27,098 | 2,887 |
| `turbo` | 22,134 | 5,931 |
| `flake8` | 34,649 | 12,224 |
| `pyright` | 46,771 | 23,282 |
| `git status` | 575 | 179 |
| `docker images` | 2,919 | 1,282 |
| `jest`, failing | 3,367 | 1,601 |
| `git blame` | 31,229 | 16,541 |
| `ps aux` | 158,491 | 130,302 |

File contents, such as from `cat` or `sed`, are mostly kept exact, so they save little.

`git log` shows one line per commit, below a line with its author and day, such as
`by Ada Lovelace, Dec 10 2026`, when these change. Up to five commits also show their
full messages. A longer log counts the message lines that it leaves out, such as
`(+2 lines)`. Use `tapas --raw -- git log` for the full text.

Linters name each file once, and findings with the same text share a row:

```text
app/a.py
  1:1 F401 'os' imported but unused
  6:1, 9:1, 13:1 E302 expected 2 blank lines, found 1
```

The quoted source line and suggested edit are left out when the column is known.

`terraform` and `tofu` keep every change, error and script line. New attributes
without a value yet share one line, and a step shows only its last state:

```text
+ resource "aws_instance" "web" {
 + known after apply: arn, id, public_ip
 + instance_type = "t3.micro"
}
Plan: 1 to add, 0 to change, 0 to destroy.
aws_instance.web: Creation complete after 12s [id=i-1]
```

## Usage

Wrap a command:

```sh
tapas git status
tapas npm install
tapas cargo test
```

Filter existing output:

```sh
git status | tapas
```

Inspect the static command and runner catalogs:

```sh
tapas --filters
```

The default catalog includes dedicated coverage for common Git, GitHub,
Graphite, Rust, JavaScript/TypeScript, Python, Go, Ruby, .NET, container,
Kubernetes, file, cloud, and database workflows, alongside the existing
package, build, test, Helm, and Docker routes. This includes common
human-readable forms such as Cargo and nextest runs, package and build
summaries, diagnostics, test reports, repository details, container state,
aligned tables, and text diffs.
`tapas --filters` reports the compact routes as well as exact-output and
inherited/stream policies from the same catalog used at runtime.

These routes are deliberately conservative. Machine formats, custom or
ambiguous output, dry runs and verbose builds that print commands, malformed
data, and unsupported option combinations remain
byte-exact. Interactive and paged commands inherit the terminal. Recognized
line-oriented watches and logs use bounded incremental filtering when their
output is redirected; other unbounded commands inherit the terminal.

Force exact output when needed:

```sh
tapas --raw -- git diff
TAPAS_LOSSLESS=1 tapas git diff
```

For `pip list`, `pip3 list` and `python -m pip list`, Tapas removes padding
from successful package/version tables and four-column `--outdated` tables.
Only the `--outdated` table keeps its column names. A package named `package` keeps its row. Editable
project locations and unfamiliar tables pass through unchanged.

For successful `tapas uv pip list` runs, Tapas removes the header and padding
from two-column package tables. This also works with `--system`,
`--python .venv`, `--python=.venv`, `-p .venv` and `--exclude-editable`.
Tapas keeps every name and version in order and leaves stderr intact.
Extra columns, other options (including `--format json`), and failures
pass through unchanged.

File readers are always byte-exact. `tapas cat`, `tapas bat`, `tapas head`
and `tapas tail` print file content unchanged, and the agent hooks no longer
rewrite `cat`, `head`, `tail` or `wc`. To get an outline of a source file with
function bodies replaced by `// ... (N lines)` markers, opt in explicitly:

```sh
TAPAS_CAT_OUTLINE=1 tapas cat src/lib.rs
```

The outline applies only to plain `cat`, `bat` and `batcat` reads of
recognized source files over 512 bytes; Markdown, data and unknown files still
pass through unchanged.

Explain the selected filter and reduction for one command:

```sh
tapas --explain git status
```

`tapas docker stats --no-stream` keeps every column and removes only the padding
between them. Live stats, `--format` and `--no-trunc` output
pass through unchanged. For these snapshots and Compose stats snapshots,
Tapas also skips generic whitespace folding if the table parser declines
the output, the command fails or it writes to stderr.

Recognized continuous logs, supported watch modes, and attached `docker compose up`
use bounded live compaction by default when Tapas output is redirected or piped:

```sh
tapas docker logs --follow api
tapas tsc --watch
tapas docker compose up
```

`docker logs`, `docker compose logs` and `kubectl logs` show the date and time zone on the
first line of each day, and only the time after that. Equal lines that follow each other become
one line with a count and the time of the last one: `10:00:05 WARN retrying ×3 until 13:59:59`.
Postgres names a process in each line. Lines that differ only in that process count as equal.

`gh run view --log` names the job, the step and its start time once above the lines
of that step. With `--log-failed`, `gh` often labels every step `UNKNOWN STEP` and prints
the whole job. Tapas then shows only the steps that end with an error, and says how many lines
it left out. Passed tests and build progress in the failed steps are left out too. `--raw` shows
them. A path in the runner's checkout, `/home/runner/work/app/app/src/main.rs`, becomes
`./src/main.rs`. When several jobs fail with the same text, the later ones show its first line
and `[then the same 33 lines as above]`. A server log inside the job log gets the same counts as
`docker logs`.

Interactive terminal runs still inherit the terminal. Use `--raw` or
`TAPAS_LOSSLESS=1` for byte-exact redirected output. An explicit
`TAPAS_STREAM=0` (or `false`, `no`, or `off`) also preserves the previous raw
streaming behavior; other values use the default. Metadata requested with flags
such as `--timestamps`, `--details`, or `--prefix` is preserved.

Live filtering is necessarily incremental: if a command fails after already
emitting compacted output, Tapas cannot reconstruct bytes it has already
displayed. Unrecognized live frames fail open independently on stdout and
stderr from the point they are observed.

Tapas never invokes a shell to run a wrapped command. Shell execution happens only when the caller explicitly requests a shell, such as `tapas sh -c '...'`.

## Recover test output

Ordinary Tapas runs never archive raw output. To opt in for a single test run,
install the companion from a trusted checkout. Use a private, trusted home
directory. Test logs may include secrets and are stored **in plaintext**.

```sh
cargo install --locked --path . --features recall --bin tapas-recall
tapas-recall failures pytest -q
tapas-recall list
# Replace the placeholder with an ID from the listing
id=YOUR_CAPTURE_ID
tapas-recall show "$id"
tapas-recall search "$id" 'AssertionError'
tapas-recall stdout "$id" > original.out
tapas-recall stderr "$id" > original.err
tapas-recall delete "$id"
```

Run `tapas-recall --hint failures pytest -q` to print a `tapas-recall show ID`
command after a successful capture. The hint appears only when standard error
is a terminal. Omit `--hint` to keep both streams free of retrieval hints.

Use `failures` for nonzero exits or `changed` when filtering changed the
output, including successful runs. Supported commands are `cargo test` and `pytest`. For pytest, you can add
`-q` or `-v` and optionally `--color=no` in either order.
Tapas buffers output until exit. It skips live,
lossless, plugin-processed, interrupted and incomplete runs. Capture is best
effort. When the store is busy, a writer retries the lock up to 24 times,
requesting a 1 ms pause between attempts. Scheduling can make the wait longer.
If the store remains busy, is unavailable or either stream exceeds 1 MiB,
Tapas silently skips recording to preserve command output and status.

`list` shows IDs, exit codes and stream sizes, newest first. To locate an
older failure, try `tapas-recall list --contains 'test_worker'`. This searches
stdout and stderr separately using the same literal rules as `search`.
It prints matching metadata and flags damaged records it could not check.
Use the returned ID with `search` to see matching lines.

To see the newest matching run in one step, use
`tapas-recall search --latest-match 'test_worker'`. This searches the entire
local history across projects, newest first. It prints the first matching
capture ID and bounded excerpts from that run only. If it encounters a damaged
record before a match, it stops with an error. Use an explicit ID to restrict
the search to a known run.

`show` escapes control characters and previews up to 1 KiB per stream.
Use `search ID LITERAL` to scan both complete streams for a case-sensitive
literal of 1–128 bytes without a newline. Search shows the first four matching
lines per stream, with line numbers, escaped bytes and up to 48 bytes on each
side of the first match. It reports additional matching line counts. Tapas
does not save the query, but your shell history may.

Redirect raw streams to files because they can contain terminal commands. Retrieval never reruns
the child. The private directory `$HOME/.tapas-recall` retains up to eight
records (16 MiB of output plus headers and one temporary record). Records
expire after 24 hours and are removed on the next store access. Looking up
an ID during that cleanup reports it as expired. Later lookups report an
unknown ID because Tapas keeps no deletion history.

`list` marks incomplete, corrupt or unavailable records and still shows the
others. These checks cover record headers and lengths, not changes that
preserve the payload size. Delete a damaged record with `tapas-recall delete ID`
or remove every record with `tapas-recall purge`.

## Process-filter plugins

Local process-filter plugins can compact commands outside Tapas's static catalog. Check an executable without persisting anything, trust it by path (optionally pinned to a SHA-256), bind one or more user or approved-project command prefixes, and inspect routing before execution:

```sh
tapas --plugin check -- /absolute/path/to/filter
tapas --plugin trust my-filter -- /absolute/path/to/filter
tapas --plugin bind --user my-filter -- my-tool test
tapas --plugin resolve --json -- my-tool test
tapas --plugin test my-filter
tapas my-tool test
```

See [`examples/plugins/README.md`](examples/plugins/README.md) for the v1 JSON-lines/base64 author protocol, Node and Python examples, multiple bindings, project approval, pinning, updating, and removal. Plugins reduce decoded bytes sent to agents; exact tokenizer reductions are model-dependent.

## Filter rule files

For routine line filtering you do not need a program. A file whose name ends in
`.rules` describes the filter, with tests:

```text
version 1
command acme build
drop COMPILE *
collapse
empty acme build: no diagnostics

test
< COMPILE core
< WARN deprecated flag
< WARN deprecated flag
> WARN deprecated flag
> (tapas: omitted lines: 2)
```

```sh
tapas --plugin check -- /absolute/path/to/acme.rules    # run the inline tests
tapas --plugin trust acme -- /absolute/path/to/acme.rules
tapas --plugin bind --user acme -- acme build
tapas acme build
tapas --plugin test acme                                 # run the tests of the trusted file
tapas --plugin trust acme --replace -- /absolute/path/to/acme.rules   # after an edit
```

The first line must be `version 1`. Blank lines and lines starting with `#` are
ignored. Any other line that is not listed here is rejected with its line number.

| Line | Meaning |
| --- | --- |
| `command <words>` | Required, once. The rule applies only to commands that start with these words, whatever prefix it is bound to. Words are split on spaces without quoting, and the first one must be the program's file name without a directory. |
| `keep <pattern>` | Keep only lines that match one of the `keep` patterns. Repeatable. |
| `drop <pattern>` | Remove matching lines, after `keep`. Repeatable. |
| `collapse` | Show a run of identical lines once, after `keep` and `drop`. |
| `head <n>`, `tail <n>` | Then keep the first and last `n` lines. |
| `empty <text>` | Print this when a successful command has no text left. |
| `filter-failures` | Also filter the output of a failed command. |
| `test` | Start a test. `< ` lines are its input and `> ` lines the expected output. |

A pattern matches the whole line, ignoring trailing whitespace. `*` stands for
any run of characters and there is no escape, so `error*` is a prefix,
`*failed` a suffix and `*warning*` a substring. When a program redraws a line with
carriage returns, `keep` needs one version of it to match and `drop` needs all of
them, so progress can go without taking an error along.

- Stdout and stderr are filtered separately, each with its own limits and its
  own `(tapas: omitted lines: N)` count. The count sits where `head` and `tail`
  cut, and otherwise at the end.
- A failed command's output passes through unchanged. With `filter-failures` it
  is filtered, but it still passes through unchanged if no text would remain.
- Output that is not UTF-8, or larger than 16 MiB, passes through unchanged.
- A rule file is always pinned. After any edit the original output is shown
  until you trust the file again. A file over 1 MiB is rejected.
- Rules follow plugin precedence: built-in filters come first, then approved
  project bindings, then user bindings, longest prefix first. `tapas --plugin
  resolve -- <cmd...>` shows the outcome.

For a rule file in a repository, each user trusts the file, then `tapas --plugin
bind --project <id> -- <prefix...>` and `tapas --plugin approve-project`
activate it there.
Use an executable plugin when lines must be rewritten, counted or read in
context. A rule can only remove whole lines. [`acme-build.rules`](examples/plugins/acme-build.rules)
is the rule form of one reducer in the Node example.

Invalid Tapas options print an explanation followed by the complete help text. Options that appear after a wrapped command belong to that command and pass through unchanged.

## Versions

Within a major version, these stay compatible:

- Tapas options and the exit status of the wrapped command
- the plugin protocol v1 and rule files with `version 1`
- hooks that `tapas --setup` has written, and removing them with `--unsetup`

The shortened text is written for agents and can change in any release. A script
that reads command output should use `tapas --raw --` or `TAPAS_LOSSLESS=1`.

### Upgrading from 0.34 to 1.0

No option, setting or hook has to change. Run `tapas --check-setup` after the
update. The shortened text of these commands looks different:

- **Linters** (`ruff`, `mypy`, `rubocop`) name each file once and leave out quoted source.
- **`terraform` and `tofu`** plans have less indentation, and `apply`, `destroy`, `init` and `show` are shortened too.
- **Logs** of containers and CI runs show the date once, and only the time after that.
- **`biome`, `tsc`, `jest`, `vitest`, `pytest` and `xcodebuild`** print one block for each problem.
- **`turbo` and `pnpm -r`** print the lines of each task together, below its name. Tasks that ran at the same time are no longer mixed, and each tool's own filter applies.
- **Tables** such as `docker ps`, `kubectl get` and `ps` keep every column. Version 0.34 left some out, so these can be longer than before.
- **Exact text**: lists from `gh pr list`, file contents and quoted text in a report keep their spacing.

## Shell completions

Tapas generates completions for its own options, modes, setup targets, and shell names. It stops offering Tapas-specific candidates once a wrapped command begins and never edits shell configuration automatically.

Load completions for the current shell session:

```sh
# Bash
source <(tapas --completions bash)

# Zsh (after compinit)
source <(tapas --completions zsh)

# Fish
tapas --completions fish | source
```

To enable them permanently, add the relevant command to the shell's startup file. Fish users can instead save the generated script at `~/.config/fish/completions/tapas.fish`.

## Agent setup

Install a user-level integration for a supported coding agent:

```sh
tapas --setup claude
tapas --setup codex
tapas --setup copilot
tapas --setup cursor
tapas --setup droid
tapas --setup gemini
tapas --setup opencode
```

Preview or remove it:

```sh
tapas --setup claude --dry-run
tapas --unsetup claude
tapas --setup codex --dry-run
tapas --unsetup codex
tapas --setup copilot --dry-run
tapas --unsetup copilot
tapas --setup cursor --dry-run
tapas --unsetup cursor
tapas --setup droid --dry-run
tapas --unsetup droid
tapas --setup gemini --dry-run
tapas --unsetup gemini
tapas --setup opencode --dry-run
tapas --unsetup opencode
```

Check that each agent still runs its hook:

```sh
tapas --check-setup
```

It prints one line for each agent, with the problem and what to do about it, and
exits with 1 when it finds one. It finds a hook that was changed or removed, a
program that is gone, a different Tapas version behind the hook, an agent folder that
moved after setup, settings that turn all hooks off, and a Codex hook that you have
not trusted yet. It changes nothing.

It reads user settings and, for Claude and Droid, the project settings in the current
folder, but not settings that an organization manages. It sees that Codex has a trust entry for the
hook, but cannot tell whether that entry is still valid after the hook changed; `/hooks`
in Codex shows that. A session that was already open when you ran setup may need a restart.

Custom Codex homes are supported. Ownership records the absolute hook path, so removal still targets the installed profile if `CODEX_HOME` later changes. Running setup with a different `CODEX_HOME` safely relocates an unmodified Tapas-owned hook:

```sh
CODEX_HOME=/path/to/codex-home tapas --setup codex
CODEX_HOME=/another/codex-home tapas --setup codex
```

Setup preserves the original bytes, ordering, formatting, number spellings, escapes, unrelated settings, and unrelated handlers in Claude, Codex, Copilot, Cursor, Droid and Gemini JSON files. It rejects ambiguous JSON, symbolic links, non-regular managed files, duplicate keys, and unowned Tapas-looking hooks. Changes are written atomically with non-overwriting private backups and path-bound ownership under `~/.tapas/setup`. Unsetup restores the exact pre-install file when it is unchanged apart from Tapas; after unrelated user edits it removes only the uniquely owned hook.

Running `--setup codex` from a development build points Codex at that exact executable. If it replaces a different Tapas-owned hook, Tapas prints a warning naming the active development version and executable path.

The Claude integration writes `~/.claude/settings.json`, or `settings.json` under `CLAUDE_CONFIG_DIR` when that is set, and provides rewrite guidance without granting command permission. Git commands run from a Claude Code worktree under `.claude/worktrees/` are left untouched, because Claude Code refuses git behind a launcher in a worktree-isolated session. Calls made with `run_in_background` are also left untouched, so a background server's output reaches its task output file as it is printed rather than at exit. When the hook event reports `permission_mode` `auto`, Tapas rewrites only read-only command forms: `grep`, `rg`, `find` without `-delete` or `-exec`, `ls`, `tree`, `du`, `df`, `diff`, `jq`, `ps`, `lsof`, `git status/diff/log/show/blame`, `gh` view, list, status, checks, diff and search commands, `gh api` without a method or fields, `curl` without output, upload, data or method options, and `docker`/`docker compose` inspection commands such as `ps` and `logs`. Everything else, including `cat`, `git push`, `git commit`, `gh pr create`, `curl -o` and `docker run`, runs unchanged, because the auto-mode classifier denies such commands when they arrive behind the Tapas launcher. Other permission modes keep the full catalog. The Codex integration writes `${CODEX_HOME:-$HOME/.codex}/hooks.json`; after setup, open `/hooks` to review and trust the exact hook that was added. Review other matching hooks from every active user, project, profile, and plugin layer at the same time. Codex requires an allow decision when a hook supplies updated input, so Tapas limits Codex rewrites to unqualified, local read-only command forms resolved through absolute executable search paths outside the session workspace. The executable and all its path ancestors must not be group- or world-writable; unsafe candidates are skipped in favor of a later trusted candidate. Tapas disables supported tools' configuration-driven helper execution before running them. Mutating flags, commands that run project code, network tools, shell operators, substitutions, multiline commands, unsupported commands, and already wrapped commands are left untouched.

The Copilot CLI integration works on output instead of commands. It adds a
`postToolUse` hook in its own file, `~/.copilot/hooks/tapas.json`, or
`hooks/tapas.json` under `COPILOT_HOME`. Copilot runs every command exactly as the
agent wrote it, after its own permission checks. The hook then shortens the text the
agent reads, so tests, builds and network commands are covered as well. The hook does
not run anything itself.

Copilot reports one result for a whole shell call. Tapas shortens it when the call ends
in one supported command, optionally after `cd`, `true` or variable assignments, or in
`grep -n … | head`. It leaves other lists and pipelines, commands that still run in the
background, and output that Copilot has already saved to a file. The result holds both
stdout and stderr, so Tapas also leaves it alone when shortening would drop a line that
looks like a warning or error, and when a command other than `cargo test` or a
read-only one fails. Plugins do not run for Copilot. VS Code reads the same hook files
but uses other tool names, so Tapas does nothing there.

The Gemini CLI integration adds a `BeforeTool` hook to `~/.gemini/settings.json`, or
to `.gemini/settings.json` under `GEMINI_CLI_HOME`. It needs a Gemini CLI release
with hooks. Setup refuses a settings file that contains comments.

Gemini CLI checks its allow and deny rules after the hook has run, so they see the
rewritten command. Tapas therefore rewrites only commands that read local files:
`grep`, `rg`, `find`, `ls`, `tree`, `du`, `df`, `diff`, `jq`, `ps` and
`git status/diff/log/show/blame`, without options that write files or run other
programs. Everything else, including tests, builds and network commands, reaches
Gemini CLI as written. Prefix such a command with `tapas` yourself to compact it.

The rewritten commands start with `~/.tapas/bin/tapas-read`, a link that setup creates
and `--unsetup` removes. Under that name Tapas refuses to run anything but the commands
above, so approving it once does not approve anything else. What this means for your
own rules:

- A rule that allows `git status` does not match the rewritten command. Gemini CLI asks
  for approval once more, and denies the command when it runs without a terminal to
  ask in. Choose to always allow it, or allow the full path of `tapas-read` in your
  Gemini CLI policy. Tapas never answers that question for you.
- A rule that denies one of the commands above, such as `git log`, does not match the
  rewritten command. Do not set up Tapas for Gemini CLI if you depend on such a rule.

The Factory Droid integration adds a `PreToolUse` hook to `~/.factory/hooks.json`. Like
the Gemini CLI integration, it rewrites only the commands above that read local files,
and runs them through `tapas-read`. Droid checks the rewritten command against your
permission rules, so the same two limits apply to rules for commands such as
`git status` and `git log`. The hook keeps the risk level that the model gave the
command, and never approves a command.

Droid ignores hooks for an event in `settings.json` when `hooks.json` in the same
directory has that event, and ignores `hooks/hooks.json` when `hooks.json` exists. Setup
refuses to add its hook when that would turn off yours, and tells you how to move them.

The Cursor integration adds a `preToolUse` hook to `~/.cursor/hooks.json`. It also
rewrites only the commands that read local files, through `tapas-read`, and never
approves a command. If you let Cursor run `git status` or `grep` without asking, add the
full path of `tapas-read` to that list as well. Cursor's terminal UI reads its hooks from
another place, so Tapas does nothing there. Cursor can also run the hooks in
`~/.claude/settings.json`. With Tapas set up for Claude Code, that hook then rewrites
other supported commands in Cursor too. Turn off the import of third-party
configuration in Cursor's settings if you do not want that.

Claude, Cursor, Droid, Gemini and OpenCode also wrap each supported command in a list joined with
`&&`, `||`, `;` or newlines. In `cd web && cargo test; git status`, Tapas wraps
`cargo test` and `git status` for Claude and OpenCode, and only `git status` for
Cursor, Droid and Gemini. It leaves the rest byte-for-byte as written, so
the operators still decide what runs. A supported command may end in `2>&1` or
`2>/dev/null`. With `2>&1`, stderr text follows stdout instead of interleaving
with it. `2>/dev/null` also hides Tapas's own diagnostics. Commands with other
redirects stay unwrapped, and so do pipelines, with two exceptions. When `grep -n`
or `rg -n` feeds `head` or `tail`, as in `grep -rn foo src | head -50`, Tapas adds
`| tapas --group-hits` at the end (`tapas-read` for Cursor, Droid and Gemini CLI). Plain `grep`
filters may stand in between, as in `grep -rn foo src | grep -v test | head -50`.
`head` still picks the same lines and the search can still stop early; only paths that repeat the previous line's path are
dropped. `--stats` does not count these calls.
The second exception is for Claude and OpenCode. When a test, build, lint or package command
or `gh run view --log-failed` feeds `head` or `tail`, as in `cargo test 2>&1 | tail -40`, Tapas adds
`| tapas --filter-output cargo test`. That stage does not run the command. It shortens the lines
that `tail` picked with the filter for that command, and treats them as a failed run, because a
pipeline hides how the command ended.
A supported command may follow `NAME=value`, `env NAME=value` or `time`, as in
`CI=1 npm test`, and Tapas goes right before the command itself. In Cursor, Droid, Gemini
and Claude's auto mode such a command stays as written, because a variable can make a
command that only reads run another program.
Arguments the shell expands, such as `src/*.rs`, `--include=*.rs`, `~/src`,
`src/{lib,main}.rs`, `$DIR/a.rs` and `${DIR}/a.rs`, are kept as written and expand as usual. A command is left unwrapped
when an argument starts with a wildcard, as in `grep -n foo *.rs`, because a file
name could then act as an option. A variable that starts an argument needs a `/`
after it, and a command that starts with a variable or has one inside an option is
left unwrapped. Codex does not rewrite commands with variables, lists in braces,
unquoted wildcards or `~`.
Tapas stops at `${NAME:-value}` and similar forms, a heredoc, a group, a comment, a loop, a conditional, `exec`
or `eval`: it still wraps the commands before it, and leaves the rest of the call
alone. A background `&` leaves the whole call alone. A heredoc with a quoted marker,
such as `<<'EOF'`, is fine: its text stays as written and commands after it are
wrapped. So is a one-line `$(...)`; the command that contains it stays as written.
In auto mode, a call with any syntax that stops Tapas is left alone, and every command in the list must be a read-only form
or plain `cd`, `echo`, `pwd`, `true` or `NAME=value`. Plain uses of `cat`, `cut`,
`head`, `sed -n` with line numbers, `sort`, `tail`, `tr`, `uniq` and `wc`, and
pipelines of read-only commands, may stand in the list too, and stay as written.
Of the read-only forms, only `diff`, `du`, `grep`, `jq` and `ls` may use variables
there. Codex does not rewrite lists.

Claude and OpenCode can recognize supported commands through as many as four
declared transparent runner layers (for example `npx`, `pnpm exec`, `bundle exec`, `uv run`,
`uvx`, `timeout 60`, or `python -m` for supported tools such as `pytest`, `unittest`, `ruff` and `mypy`).
A tool inside a container counts too, as in `docker compose exec api pytest`,
`docker run --rm IMAGE npm test` and `kubectl exec POD -- pytest`, unless `-t` asks for a terminal.
In `docker compose exec api sh -c "..."` Tapas recognizes the reports by their content, as it does for `make`.
Ambiguous chains and a fifth runner layer are left unchanged.
Codex keeps its narrower read-only allowlist.

The OpenCode integration installs a dependency-free plugin at `${XDG_CONFIG_HOME:-$HOME/.config}/opencode/plugins/tapas.js`. The plugin invokes the absolute Tapas executable without a shell, changes only eligible Bash command text, preserves every other tool argument, and fails open to the original command if evaluation fails. OpenCode V1 and V2 both discover this one directory, so a single `tapas --setup opencode` covers both. The default export carries both entrypoints: `server()` for V1's `tool.execute.before` hook and `id`/`setup(ctx)` for V2's `ctx.tool.hook("execute.before", ...)`, sharing one rewrite core. `opencode` (V1) and `opencode2` (V2) load it independently. The V2 plugin API is beta, so the V2 entrypoint targets the current beta contract and may need to track it.

Tapas detects recognized `smll` and `rtk` OpenCode integrations before installation. Without `--force`, setup warns and changes nothing. `tapas --setup opencode --force` removes only recognized user-level OpenCode plugin files, exact strict-JSON registration entries, and matching OpenCode ownership before installing Tapas in the same operation. Project, custom, inline, JSONC, modified, ambiguous, and symlinked conflicts remain hard blockers; Tapas never removes predecessor binaries, packages, caches, unrelated files, or non-empty directories. `--force` is intentionally invalid for Claude, Codex, and every unsetup command.

## Build

The toolchain is locked in `rust-toolchain.toml`:

```sh
cargo build --locked --profile z
cargo test --locked
```

Published binaries also rebuild Rust's standard library without the code that names functions in a crash backtrace, which makes them about a quarter smaller. The build flags are unstable, so `RUSTC_BOOTSTRAP=1` allows them on the pinned compiler. The repository's Cargo configuration also turns off the compiler's function outlining, which made filters slower without making the download smaller. To build the same way, use your own target:

```sh
rustup component add rust-src
RUSTC_BOOTSTRAP=1 cargo build --locked --profile z --target aarch64-apple-darwin \
  -Zbuild-std=std,panic_abort -Zbuild-std-features=
```

Runtime crates are limited to `libc` at the Unix process boundary and vetted `sha2` for plugin integrity. Tapas makes no telemetry or network calls at runtime; the compaction metrics described under "Verification" stay in a local file and are never sent anywhere.

CI produces checksummed release-profile artifacts for:

- Apple Silicon macOS (`aarch64-apple-darwin`)
- Linux x86_64 musl (`x86_64-unknown-linux-musl`)
- Linux arm64 musl (`aarch64-unknown-linux-musl`)

Each Actions artifact contains the platform binary, `SHA256SUMS`, and `BUILD-METADATA.json` at its root.

## Install releases and PR builds

Stable releases are published for Apple Silicon macOS, Linux x86_64 musl, and Linux arm64 musl. Install the latest stable release on Unix with:

```sh
curl -fsSL https://github.com/nkootstra/tapas/raw/refs/heads/main/install.sh | sh
```

Windows stable binaries are not published yet because the current runtime uses Unix-specific process and filesystem APIs. The PowerShell script currently supports development-build cleanup only.

Use `--version X.Y.Z` to install a specific tagged Unix release.

Stable releases are prepared from pull request titles; the [release automation runbook](docs/github-app-release-automation.md#release-title-policy) defines the policy. Release-plz opens or updates a release pull request containing `Cargo.toml`, `Cargo.lock`, and `CHANGELOG.md`. After review and required checks, a maintainer squash-merges the PR to trigger signed tagging and publication.

The signed tag triggers the existing checked-artifact pipeline. It verifies the tag and package version, builds each supported target, and publishes the GitHub Release only after CI succeeds. See [GitHub App release automation](docs/github-app-release-automation.md) for setup, credential rotation, and recovery.

Ordinary merges accumulate until a maintainer starts [Release automation](docs/github-app-release-automation.md#start-a-release) on `main`. The highest pending title prefix (`major:`, `minor:` or `patch:`) determines one version bump for the batch. Use `skip:` to omit a change from the changelog.

To test a pull request before it is merged, install the exact build for its current head commit:

```sh
curl -fsSL https://github.com/nkootstra/tapas/raw/refs/heads/main/install-pr.sh | sh -s -- 123
```

The installer verifies the release checksum and source commit, then places the development binary at `~/.local/bin/tapas-pr-<commit>`. A PR build reports `tapas <package-version>-dev.<commit>` using the version from its verified build metadata, so it is distinguishable from a stable build. For branches in this repository, merging the PR triggers cleanup of the preview for its final commit. A weekly job removes previews older than 30 days, including builds from forks and earlier commits.

Remove local PR builds without affecting the stable `tapas` executable:

```sh
curl -fsSL https://github.com/nkootstra/tapas/raw/refs/heads/main/install.sh | sh -s -- --clean-dev-builds --dry-run
curl -fsSL https://github.com/nkootstra/tapas/raw/refs/heads/main/install.sh | sh -s -- --clean-dev-builds
```

If the branch URL is temporarily cached and prints the old usage text, use a commit-pinned copy of `install.sh` from the latest `main` commit.

The PR workflow posts both the install and local cleanup commands to the pull request.

On Windows, run the PowerShell cleanup script as follows:

```powershell
$script = Invoke-RestMethod 'https://github.com/nkootstra/tapas/raw/refs/heads/main/install.ps1'
& ([scriptblock]::Create($script)) -CleanDevBuilds -DryRun
& ([scriptblock]::Create($script)) -CleanDevBuilds
```

Use `-InstallDir C:\path\to\bin` when development builds are stored outside the default directory. The script only removes `tapas-pr-*` files and leaves `tapas.exe` untouched.

## Discover missed commands

`tapas --discover` ranks the programs in your local agent history by how much
output their shell calls produced. It reads Claude Code
(`~/.claude/projects`) and Codex (`~/.codex/sessions`) history only when you run
it, or the same folders under `CLAUDE_CONFIG_DIR` and `CODEX_HOME`. It works offline and
writes nothing.

```sh
tapas --discover
tapas --discover --since 2026-01-01 --json
```

Each program shows:

- `calls` and `output_bytes`: the output recorded in history.
- `hook_wraps_calls` and `hook_wraps_bytes`: calls where today's hook would
  rewrite at least one command, decided by the hook's own code. In a list, that
  command need not be the one the call is counted under. Your installed hooks
  and settings are not read.
- `via_tapas_calls`: calls the agent already wrote with `tapas`.
- `supported`: whether the program is in Tapas's auto-wrap catalog.

The sizes are not savings, and no tokens are estimated. History keeps commands
as the agent wrote them, so output that a hook already shortened looks like any
other. Only catalog programs and a short list of common ones are named. The
rest are `other`, and arguments, paths, output and project names are never
printed.

A command list or pipeline counts once, under its first program other than
`cd`, `echo`, `export`, `pwd`, `set`, `source` or `true`. OpenCode history
(SQLite) is not read. The report also counts unparsable or
oversized lines, unreadable files and symlinks, calls without output, and Codex
script calls (`codex_scripts`), whose commands it cannot attribute. Codex
sessions that run commands through scripts are therefore mostly missing. Output
that Codex collects later from a long-running command, and calls in Codex's older
`local_shell_call` format, are not counted. `--since`
takes a UTC date and leaves out calls without a timestamp.

### Detailed report

For filter matching and OpenCode history, a separate report needs Python 3.10+
with SQLite. It runs offline and packages history readers and the matching
catalog together. This keeps Python and SQLite out of the Tapas binary.

On macOS or Linux, set `ref` to a full commit SHA or release tag containing the
installer. Match your installed Tapas version so the catalog agrees. Only the
download needs a network connection. Installation does not open histories.

```sh
(
  set -eu
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  curl -fsSL "https://github.com/nkootstra/tapas/archive/${ref:?set ref first}.tar.gz" -o "$tmp/tapas.tar.gz"
  tar -xzf "$tmp/tapas.tar.gz" -C "$tmp" --strip-components=1
  python3 -I "$tmp/scripts/install_usage_report.py" "$HOME/.local/bin/tapas-discover.pyz"
)
```

Repeat to upgrade or use an earlier compatible ref to roll back. Remove only
`~/.local/bin/tapas-discover.pyz` to uninstall. The installed copy requires
at least one `--source`. Choose `codex` (`~/.codex/sessions`), `claude`
(`~/.claude/projects`) or `opencode` (`~/.local/share/opencode/opencode.db`).
Reports can include private command names. Review them before sharing.

Try a synthetic session without reading real history. This reports two invocations
and lists `mystery-tool` as unlisted. Neither command runs.

```sh
(
  set -eu
  sample=$(mktemp -d)
  trap 'rm -rf "$sample"' EXIT
  echo '{"type":"tool_use","name":"Bash","input":{"command":"git status && mystery-tool"}}' > "$sample/demo.jsonl"
  python3 -I ~/.local/bin/tapas-discover.pyz --source claude --claude-root "$sample" --format json
)
```

## Verification

Run the regression parity harness against a built binary:

```sh
cargo build --locked
python3 scripts/parity.py --binary target/debug/tapas --tool tapas
```

Exercise supported tools against live output in disposable temporary projects:

```sh
cargo build --locked
python3 scripts/smoke-supported-commands.py \
  --binary target/debug/tapas \
  --require-all
```

The live smoke suite verifies that compact routes reduce output while retaining
named facts, and that machine-readable and failed-command routes remain
byte-exact. Tool groups whose dependencies are unavailable are skipped unless
`--require-all` is set. Docker and Helm cases require a running Docker daemon;
the Helm case creates and removes a temporary Kind cluster.

Run the pinned real-harness contracts with Node.js 22 or newer. These tests use
aimock locally and do not require provider credentials:

```sh
cargo build --locked
npm --prefix tests/harness-e2e ci
for harness in claude codex copilot gemini opencode opencode2; do
  TAPAS_HARNESS="$harness" npm --prefix tests/harness-e2e test
done
```

Inspect command usage against the catalog:

```sh
python3 scripts/usage_report.py --format json --minimum 5
python3 scripts/usage_report.py --source codex --source claude
```

By default the repository script reads OpenCode, Codex and Claude histories. Repeat
`--source` to select one or more histories. Only selected histories are opened.
A zero means no recognized invocations were read, including when a source
was unavailable.
Path overrides such as `--codex-root` change the location of a source.
An explicit `--compaction-metrics` file is independent of session selection.
Its totals cover every run in the file and its rotated copy.

The usage report reads session history without modifying it and highlights
commands or Git subcommands that are used but not covered by the catalog. Its
additive effective-command fields distinguish runtime routing coverage from a
declared compact route, and report transparent runner chains up to the same
four-layer runtime limit. A catalogued command without a declared compact
route is reported separately from an unlisted command.

The **Unwrapped candidates** ranking counts plain standalone commands in
history with no visible wrapper. It checks declared compact routes for bare
`git status/log/diff/show`, `git stash list`, `cargo test/build/check/clippy`,
`go test`, `uv pip list`, `pytest` and `ls`. Plain transparent runners count
once toward the inner command. For example, synthetic calls `pytest`, `uv run pytest`
and `tapas pytest` give two candidates for `pytest` and one unranked call.
Hooks may have rewritten either candidate after logging. Actual execution
and potential savings are unknown. Recorder totals stay separate.

JSON lists `unwrapped_candidates` by descending count, then alphabetically.
Their counts plus `unranked_invocations` equal `total_invocations`. Unranked
includes wrapped calls, flags, compound commands, other forms and counts
below `--minimum`. Totals count normalized invocations. Each recognized segment
of a pipeline or chain counts separately.

Measure how many bytes compaction actually saved. Commands that an agent hook
handled (Claude Code, Codex, Copilot CLI, Cursor, Factory Droid, Gemini CLI, or OpenCode) are recorded by default to
`~/.tapas/metrics.jsonl`:

```sh
python3 scripts/usage_report.py --compaction-metrics ~/.tapas/metrics.jsonl
```

The file is local, created with owner-only permissions, and never sent
anywhere; Tapas still makes no network calls. Once it reaches 8 MiB it is
renamed to `metrics.jsonl.1`, replacing any earlier one, so the two files
together stay under about 16 MiB; the report reads both. Tapas recognises a hook rewrite
by the absolute executable path the hook writes in front of the command, so a
`tapas` command typed by a person or an agent is not recorded by default. Set
`TAPAS_COMPACTION_METRICS=0` to turn the default off. To record every run,
including typed ones, name a file explicitly; an explicit path always wins
over the default and the opt-out:

```sh
export TAPAS_COMPACTION_METRICS_PATH="$HOME/.local/share/tapas/metrics.jsonl"
tapas git status      # one JSON line appended per wrapped command
python3 scripts/usage_report.py --compaction-metrics "$TAPAS_COMPACTION_METRICS_PATH"
```

Read the recorded totals without Python:

```sh
tapas --stats          # runs, bytes and estimated tokens saved, top commands
tapas --stats --json   # recorded totals for scripts
tapas --stats --since 2026-03-01 --until 2026-03-31
```

Use `tapas --stats --by-filter` to rank the ten filters with the most
positive net bytes saved. Tapas groups by the recorded `filter_name`.
For example, in synthetic data where `build` saves 60 bytes on one command
and adds 30 on another, it ranks below `test-tools` saving 40. The label
`plugin` combines all plugins. Missing or invalid labels (empty or containing
anything outside ASCII letters, digits and `-_.:`) count toward totals
and appear separately as unknown runs, outside the ranking.

Combine `--by-filter` with date bounds or an export format. JSON replaces
`commands` with ranked `filters` using `net_bytes` and adds
`unknown_filter_runs`. CSV includes all groups, even those with no savings,
and labels unknowns `<unknown>`.

Add `--daily`, `--weekly` or `--monthly` to group dated runs by UTC day,
Monday-starting week or calendar month. For example, `tapas --stats --weekly`
lists each observed week, including weeks when output grew. The start date
labels the calendar period. Rotation or filtering can leave a period incomplete.
Grouping excludes undated runs from the period rows, totals and command
rankings. Both report formats show how many runs were excluded.
Empty periods are omitted. The JSON `periods` array reports raw and displayed
bytes and their signed difference (`net_bytes`). Negative values mean growth.

Export all commands with `tapas --stats --csv`, or add a grouping flag to
export periods instead. For example, `tapas --stats --monthly --csv > months.csv`
writes one row per observed month. The CSV includes signed net bytes and
prints any exclusion counts to stderr. Empty selections yield only the header.
Command names may be sensitive. Tapas prefixes formula-like names with an
apostrophe for spreadsheet import. Choose either CSV or JSON.

To compare filters over time, combine a calendar flag with `--by-filter`
and `--csv`. For example, `tapas --stats --weekly --by-filter --csv`
writes one row per observed week and filter, sorted by `start_utc` then
`filter_name`. A filter that saves 60 bytes and adds 30 in the same week
shows 30 net bytes for that week. The same filter adding 10 bytes the
next week shows `-10` on a separate row. Text and JSON accept only one
grouping at a time.

Use either date or both. Each boundary includes the entire UTC day. Dates
use `YYYY-MM-DD` from 1970 through 9999. A date filter excludes undated runs
and reports their count (`excluded_undated` in JSON). Unreadable lines are
counted across both files regardless of date.

`--stats` reads the file named by `TAPAS_COMPACTION_METRICS_PATH`, or
`~/.tapas/metrics.jsonl`, plus the chosen file's rotated `.1` copy, and never
writes. The text report shows the earliest and latest recorded times in UTC
and how many runs have usable timestamps. Runs with missing, invalid, zero
or post-9999 timestamps still count toward totals. Rotation can remove older records and
there may be gaps between the dates. Tapas infers hook launches from how the
executable was invoked. The text report subtracts output
growth from savings before estimating tokens and ranking commands. If output
grew overall, it reports bytes added. For compatibility, JSON `saved_bytes`
and its token estimate still count positive reductions only. To get the net
reduction from JSON, subtract `displayed_bytes` from `raw_bytes`.

Token figures are bytes divided by four. Use them to compare commands,
not to predict a bill. The totals cover only the output Tapas handled, which is a
fraction of an agent session, and `--stats` flags changed runs that used a
filter able to omit facts.

Recording never changes the wrapped command's output or exit status, and a file
that cannot be written is skipped silently. Each run appends one line with the
time of the run in Unix seconds, the command name (not its arguments), filter, evidence class, raw and displayed
byte counts, net lines dropped from the output, whether the output changed,
and whether a hook launched the run. The report aggregates those lines into
per-command savings and a ranked candidate list. Token counts are a coarse
estimate from the byte total, meant for ranking rather than billing.

The command catalog in `src/catalog.rs` is tapas-owned and audited for internal consistency: every auto-wrap command must be backed by a filter family and behavior test, every git subcommand must have a dispatch arm and behavior coverage, and every declared compact, exact-output, and inherited/stream policy must point to meaningful test or regression coverage. The regression corpus under `tests/regression/` is static test data, grown alongside new filters.

## Current scope

Tapas covers command, pipe, process, streaming, and user-level integrations for Claude, Codex, Copilot CLI, Cursor, Factory Droid, Gemini CLI, and OpenCode (V1 and the V2 beta). `--discover` reads Claude Code and Codex history. Failure tee storage and other agent integrations are intentionally deferred to later Tapas versions.

## License

Apache-2.0.
