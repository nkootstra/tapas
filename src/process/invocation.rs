use std::ffi::OsString;

use crate::invocation_policy::{
    COMPOSE_BOOLEAN_OPTIONS, COMPOSE_VALUE_OPTIONS, KUBECTL_BOOLEAN_OPTIONS, KUBECTL_VALUE_OPTIONS,
    option_consumption,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PassthroughReason {
    Query,
    MachineOutput,
    AmbiguousRunner,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Invocation<'a> {
    pub logical_argv: &'a [OsString],
    pub passthrough_reason: Option<PassthroughReason>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StreamDecision {
    Capture,
    Inherit,
    StreamFilter,
}

pub fn classify(argv: &[OsString]) -> Invocation<'_> {
    if argv.is_empty() {
        return Invocation {
            logical_argv: argv,
            passthrough_reason: None,
        };
    }

    let mut logical = argv;
    for _ in 0..MAX_RUNNER_LAYERS {
        match unwrap_runner(logical) {
            RunnerStep::NotRunner => break,
            RunnerStep::Unwrapped(inner) => logical = inner,
            RunnerStep::Ambiguous => return ambiguous_invocation(argv),
        }
    }
    if !matches!(unwrap_runner(logical), RunnerStep::NotRunner) {
        return ambiguous_invocation(argv);
    }

    Invocation {
        logical_argv: logical,
        passthrough_reason: exact_output_reason(basename(&logical[0]), logical),
    }
}

pub fn is_supported(argv: &[OsString]) -> bool {
    let classified = classify(argv);
    classified.passthrough_reason != Some(PassthroughReason::AmbiguousRunner)
        && classified
            .logical_argv
            .first()
            .is_some_and(|command| crate::catalog::should_auto_wrap(command))
}

const MAX_RUNNER_LAYERS: usize = 4;

const PNPM_VALUE: &[u8] = b"-C --dir -F --filter --workspace-concurrency";
const PNPM_BOOLEAN: &[u8] =
    b"-r --recursive -w --workspace-root --parallel --stream --aggregate-output --use-stderr";

enum RunnerStep<'a> {
    NotRunner,
    Unwrapped(&'a [OsString]),
    Ambiguous,
}

fn ambiguous_invocation(argv: &[OsString]) -> Invocation<'_> {
    Invocation {
        logical_argv: argv,
        passthrough_reason: Some(PassthroughReason::AmbiguousRunner),
    }
}

fn unwrap_runner(argv: &[OsString]) -> RunnerStep<'_> {
    let command = basename(&argv[0]);
    let inner = if command == b"uv" && equals_at(argv, 1, b"run") {
        unwrap_direct(argv, 2, UV_VALUE, UV_BOOLEAN, b"")
    } else if is_python(command)
        && let Some(module) = unwrap_subcommand(argv, 1, b"-m", PYTHON_VALUE, PYTHON_BOOLEAN)
    {
        Some(module)
    } else if is_any(command, b"pdm hatch pipenv rye") && equals_at(argv, 1, b"run") {
        unwrap_direct(argv, 2, b"-p --project", b"-s --site-packages", b"")
    } else if is_any(command, b"conda mamba micromamba") && equals_at(argv, 1, b"run") {
        unwrap_direct(
            argv,
            2,
            b"-n --name -p --prefix --cwd",
            b"--no-capture-output --live-stream -s -v",
            b"",
        )
    } else if command == b"corepack"
        && argv
            .get(1)
            .is_some_and(|manager| is_any(bytes(manager), b"npm pnpm yarn"))
    {
        Some(&argv[1..])
    } else if command == b"xvfb-run" {
        unwrap_direct(
            argv,
            1,
            b"-e --error-file -f --auth-file -n --server-num -s --server-args -w --wait",
            b"-a --auto-servernum -l --listen-tcp",
            b"",
        )
    } else if command == b"mise" && is_any(bytes_at(argv, 1), b"exec x") {
        after_word(argv, b"--")
    } else if command == b"nix" && equals_at(argv, 1, b"develop") {
        after_word(argv, b"-c --command")
    } else if let Some(inner) = container_tool(argv) {
        Some(inner)
    } else if command == b"coverage" && equals_at(argv, 1, b"run") {
        unwrap_subcommand(&argv[1..], 1, b"-m", COVERAGE_VALUE, COVERAGE_BOOLEAN)
    } else if is_any(command, b"c8 nyc") {
        unwrap_direct(
            argv,
            1,
            b"-r --reporter -x --exclude -n --include -e --extension -o --reports-dir \
                --report-dir --temp-directory -t --temp-dir --src --cwd",
            b"--all -a --check-coverage --clean --silent -s --source-map --cache",
            b"",
        )
    } else if command == b"uvx" {
        unwrap_direct(argv, 1, UVX_VALUE, UV_BOOLEAN, b"")
    } else if command == b"poetry" && has_any_arg(argv, b"run") {
        unwrap_subcommand(
            argv,
            1,
            b"run",
            b"-C --directory -P --project",
            b"--no-interaction --no-ansi -q --quiet",
        )
    } else if command == b"bundle" && equals_at(argv, 1, b"exec") {
        unwrap_direct(argv, 2, b"--gemfile", b"--keep-file-descriptors", b"")
    } else if command == b"php"
        && let Some(script) = unwrap_direct(argv, 1, PHP_VALUE, PHP_BOOLEAN, b"")
        && (is_any(basename(&script[0]), b"composer phpunit phpstan pest")
            || basename(&script[0]) == b"artisan" && equals_at(script, 1, b"test"))
    {
        Some(script)
    } else if command == b"pnpm" && pnpm_exec_candidate(argv) {
        unwrap_subcommand(argv, 1, b"exec", PNPM_VALUE, PNPM_BOOLEAN)
    } else if command == b"npx" {
        unwrap_direct(
            argv,
            1,
            b"-p --package -w --workspace --allow-scripts",
            b"-y --yes --no --workspaces --include-workspace-root --strict-allow-scripts \
                --dangerously-allow-all-scripts",
            b"-c --call",
        )
    } else if command == b"bunx" {
        unwrap_direct(
            argv,
            1,
            b"--package --cwd",
            b"--bun --no-install --silent --help --version",
            b"",
        )
    } else if is_any(command, b"timeout gtimeout") {
        unwrap_timeout(argv)
    } else {
        return RunnerStep::NotRunner;
    };
    inner.map_or(RunnerStep::Ambiguous, RunnerStep::Unwrapped)
}

/// The tool that a command starts inside a container, as in
/// `docker compose exec api pytest`. Only for programs Tapas knows, because an
/// image can also treat these words as arguments of its own program, and only
/// without `-t`, which asks for a terminal.
fn container_tool(argv: &[OsString]) -> Option<&[OsString]> {
    let command = basename(&argv[0]);
    let inner = if command == b"kubectl" {
        let scan = scan_subcommand(argv, 1, KUBECTL_VALUE_OPTIONS, KUBECTL_BOOLEAN_OPTIONS);
        let SubcommandScan::Found(index) = scan else {
            return None;
        };
        let inner = after_word(&argv[index..], b"--")?;
        let options = &argv[index..argv.len() - inner.len()];
        let wants_terminal = options.iter().map(bytes).any(|option| {
            option.starts_with(b"--tty")
                || option.starts_with(b"-") && !option.starts_with(b"--") && option.contains(&b't')
        });
        if !equals_at(argv, index, b"exec") || wants_terminal {
            return None;
        }
        inner
    } else {
        let start = match command {
            b"docker" if equals_at(argv, 1, b"compose") => 2,
            b"docker" | b"docker-compose" => 1,
            _ => return None,
        };
        let scan = scan_subcommand(argv, start, COMPOSE_VALUE_OPTIONS, COMPOSE_BOOLEAN_OPTIONS);
        let SubcommandScan::Found(index) = scan else {
            return None;
        };
        if !is_any(bytes(&argv[index]), b"exec run") {
            return None;
        }
        let container = unwrap_direct(
            argv,
            index + 1,
            b"-e --env --env-file --env-from-file -u --user -w --workdir --index --name -v \
                --volume -p --publish --network --platform --mount",
            b"-i --interactive --init --rm -T --no-tty --no-TTY --no-deps --build --privileged \
                -q --quiet --quiet-pull --read-only",
            b"",
        )?;
        // A program that reads its input or opens a port can keep running.
        if equals_at(argv, index, b"run")
            && argv[index..argv.len() - container.len()]
                .iter()
                .any(|option| {
                    option_consumption(bytes(option), b"-i --interactive -p --publish").is_some()
                })
        {
            return None;
        }
        container.get(1..).filter(|inner| !inner.is_empty())?
    };
    (crate::catalog::should_auto_wrap(&inner[0])
        || matches!(unwrap_runner(inner), RunnerStep::Unwrapped(_)))
    .then_some(inner)
}

// `php vendor/bin/phpunit` runs PHPUnit and `php artisan test` Laravel's tests. Any other script is a plain program.
const PHP_VALUE: &[u8] = b"-c -d";
const PHP_BOOLEAN: &[u8] = b"-n -q";

// `python -m <module> ...` runs `<module>` as the tool. `python script.py` and
// unknown options before `-m` are plain programs.
fn is_python(command: &[u8]) -> bool {
    command == b"python"
        || command.strip_prefix(b"python3").is_some_and(|minor| {
            minor.is_empty()
                || minor
                    .strip_prefix(b".")
                    .is_some_and(|n| !n.is_empty() && n.iter().all(u8::is_ascii_digit))
        })
}

pub fn classify_stream(argv: &[OsString]) -> StreamDecision {
    let Some(command) = argv.first() else {
        return StreamDecision::Capture;
    };
    let command = basename(command);
    if let Some(decision) = compose_stream_decision(command, argv) {
        return decision;
    }
    if let Some(decision) = kubectl_logs_decision(command, argv) {
        return decision;
    }
    if is_follow_logs(command, argv)
        || (is_any(command, b"tsc vue-tsc") && has_any_arg(argv, b"--watch -w"))
        || (is_any(command, b"jest vitest") && has_any_arg(argv, b"--watch --watchAll -w"))
        || (command == b"gh" && equals_at(argv, 1, b"run") && equals_at(argv, 2, b"watch"))
    {
        return StreamDecision::StreamFilter;
    }

    if inherits_lifecycle(command, argv) {
        return StreamDecision::Inherit;
    }

    let watch_capable = is_any(
        command,
        b"jest vitest tsc vue-tsc svelte-check webpack nodemon pyright basedpyright",
    );
    let js_runner = is_any(command, b"npm pnpm yarn bun bunx deno");
    let dev_server = is_any(command, b"vite next nuxt webpack");
    if has_any_arg(argv, b"--watch --watchAll") && (watch_capable || js_runner || dev_server)
        || (has_arg(argv, b"-w") && watch_capable)
    {
        return StreamDecision::Inherit;
    }
    if let Some(subcommand) = argv.get(1).map(bytes) {
        if subcommand == b"watch" && (js_runner || command == b"cargo" || command == b"gh") {
            return StreamDecision::Inherit;
        }
        if command == b"go" && subcommand == b"run" {
            return StreamDecision::Inherit;
        }
        if is_any(subcommand, b"dev serve start") && (js_runner || dev_server) {
            return StreamDecision::Inherit;
        }
    }
    if command == b"bunx"
        && argv
            .iter()
            .skip(1)
            .map(bytes)
            .any(|argument| is_any(argument, b"dev serve start watch"))
    {
        return StreamDecision::Inherit;
    }
    if argv.len() >= 3
        && js_runner
        && is_any(bytes(&argv[1]), b"run exec task")
        && is_any(bytes(&argv[2]), b"dev serve start watch")
    {
        return StreamDecision::Inherit;
    }
    if is_any(command, b"nodemon watchman") {
        StreamDecision::Inherit
    } else {
        StreamDecision::Capture
    }
}

fn inherits_lifecycle(command: &[u8], argv: &[OsString]) -> bool {
    if command == b"prisma" {
        return argv
            .windows(2)
            .take_while(|pair| bytes(&pair[0]) != b"--")
            .any(|pair| bytes(&pair[0]) == b"migrate" && is_any(bytes(&pair[1]), b"dev reset"));
    }
    if command == b"rspec" {
        return long_option_enabled(argv, b"--bisect");
    }
    if command == b"rails" {
        // The console, the server and generators that ask before overwriting.
        return !argv.get(1).map(bytes).is_some_and(is_rails_test);
    }
    let subcommand = argv.get(1).map(bytes).unwrap_or_default();
    if command == b"artisan" {
        // The server, the console and generators that ask questions.
        return subcommand != b"test";
    }
    if command == b"phpstan" {
        // Opens a page in the browser and keeps watching.
        return has_any_arg(argv, b"--pro --fix --watch");
    }
    if command == b"pest" {
        return has_any_arg(argv, b"--watch --init");
    }
    if command == b"bundle" {
        // The console, an editor and gems that Bundler starts. The program after
        // `exec` has its own rule.
        return !is_any(
            subcommand,
            b"exec install update add check --version --help",
        );
    }
    if command == b"poetry" && is_any(subcommand, b"init new shell publish self")
        || command == b"pdm"
            && !is_any(
                subcommand,
                b"install sync add update remove lock run list outdated --version --help",
            )
    {
        // Commands that ask questions, and the project's own `pdm NAME`.
        return true;
    }
    if command == b"deno" && !is_any(subcommand, b"test task --version --help") {
        // Anything else can be a program or the REPL.
        return true;
    }
    if command == b"astro" {
        // The servers and commands that ask questions.
        return !is_any(subcommand, b"check build sync --version --help")
            || has_any_arg(argv, b"--watch");
    }
    if command == b"rubocop" {
        return has_enabled_option(argv, b"--lsp --mcp --server");
    }
    if command == b"psql" {
        return !psql_is_non_interactive(argv);
    }
    if command == b"nextest" || command == b"cargo" && equals_at(argv, 1, b"nextest") {
        return has_enabled_option(argv, b"--debugger --no-capture --nocapture")
            || option_value(argv, b"--stress-count").is_some_and(|value| value == b"infinite");
    }
    if is_any(command, b"gt graphite") {
        return long_option_enabled(argv, b"--interactive");
    }
    if command == b"vite" {
        if has_any_arg(argv, b"--help -h --version -v") {
            return false;
        }
        return match scan_subcommand(
            argv,
            1,
            b"--host --port --open -c --config --base -l --logLevel --configLoader -d \
                --debug -f --filter -m --mode",
            b"--https --cors --strictPort --force --clearScreen",
        ) {
            SubcommandScan::Found(index) => match bytes(&argv[index]) {
                b"build" => long_option_enabled(argv, b"--watch"),
                b"optimize" => false,
                _ => true,
            },
            _ => true,
        };
    }
    if command == b"esbuild" {
        return long_option_enabled(argv, b"--watch") || long_option_enabled(argv, b"--serve");
    }
    if command == b"playwright" {
        return has_enabled_option(argv, b"--ui --debug --headed")
            || argv
                .get(1)
                .map(bytes)
                .is_some_and(|subcommand| is_any(subcommand, b"show-report show-trace codegen"));
    }
    if command == b"docker" {
        if equals_at(argv, 1, b"run") {
            return container_tool(argv).is_none();
        }
        if equals_at(argv, 1, b"stats")
            || (equals_at(argv, 1, b"container") && equals_at(argv, 2, b"stats"))
        {
            // Docker also accepts Go's single-letter false spellings.
            return has_any_arg(argv, b"--no-stream=f --no-stream=F")
                || !boolean_option_enabled(argv, b"--no-stream", None).unwrap_or(false);
        }
    }
    if command == b"swift" {
        // Anything else runs a program: `swift run`, `swift a.swift` or the REPL.
        return !argv.get(1).map(bytes).is_some_and(|argument| {
            is_any(
                argument,
                b"build test package format sdk --version -version --help -h",
            )
        });
    }
    if command == b"just" && has_any_arg(argv, b"--choose --edit -e --init") {
        return true;
    }
    if command == b"lerna" && subcommand != b"run" {
        // Versioning and publishing ask questions.
        return true;
    }
    if command == b"nx"
        && !is_any(
            subcommand,
            b"run run-many affected build test lint typecheck e2e --version --help",
        )
    {
        // Generators and migrations ask questions, `nx graph` starts a server
        // and any other word can be a task of the user's own.
        return true;
    }
    if is_any(command, b"nx lerna") && has_any_arg(argv, b"--watch --ui --tui") {
        return true;
    }
    if is_any(command, b"turbo just nx lerna") {
        return argv
            .iter()
            .skip(1)
            .map(bytes)
            .take_while(|argument| *argument != b"--")
            .any(|argument| {
                let persistent =
                    |task| is_any(task, b"dev serve start watch login link gen generate");
                if command == b"nx" {
                    // `web:serve:production` or `--targets=build,serve`
                    let tasks = argument.rsplit(|byte| *byte == b'=').next();
                    let tasks = tasks.unwrap_or_default();
                    return match tasks.split(|byte| *byte == b':').nth(1) {
                        Some(task) => persistent(task),
                        None => tasks.split(|byte| *byte == b',').any(persistent),
                    };
                }
                let task = argument.rsplit(|byte| *byte == b'#').next();
                task.is_some_and(persistent)
            });
    }
    if is_any(command, b"bat batcat") {
        return option_value(argv, b"--paging").is_some_and(|value| value == b"always");
    }
    command == b"ctest" && option_value(argv, b"--repeat").is_some()
}

/// `rails test`, `rails test:system`
pub(crate) fn is_rails_test(subcommand: &[u8]) -> bool {
    subcommand == b"test" || subcommand.starts_with(b"test:")
}

fn psql_is_non_interactive(argv: &[OsString]) -> bool {
    for argument in argv
        .iter()
        .skip(1)
        .take_while(|argument| bytes(argument) != b"--")
    {
        let argument = bytes(argument);
        if matches!(
            argument,
            b"--command" | b"--file" | b"--list" | b"--help" | b"--version"
        ) || argument.starts_with(b"--command=")
            || argument.starts_with(b"--file=")
        {
            return true;
        }
        if let Some(options) = argument
            .strip_prefix(b"-")
            .filter(|value| !value.is_empty())
            && !argument.starts_with(b"--")
            && options
                .iter()
                .any(|option| matches!(option, b'c' | b'f' | b'l' | b'?' | b'V'))
        {
            return true;
        }
    }
    false
}

fn pnpm_exec_candidate(argv: &[OsString]) -> bool {
    let mut index = 1;
    while index < argv.len() {
        let argument = bytes(&argv[index]);
        if argument == b"--" {
            return false;
        }
        if !argument.starts_with(b"-") {
            return argument == b"exec";
        }
        if is_any(argument, PNPM_BOOLEAN) {
            index += 1;
        } else if let Some(consumed) = option_consumption(argument, PNPM_VALUE) {
            index += consumed;
        } else {
            return argv[index + 1..]
                .iter()
                .map(bytes)
                .take_while(|argument| *argument != b"--")
                .any(|argument| argument == b"exec");
        }
    }
    false
}

fn compose_stream_decision(command: &[u8], argv: &[OsString]) -> Option<StreamDecision> {
    let start = if command == b"docker" && equals_at(argv, 1, b"compose") {
        2
    } else if command == b"docker-compose" {
        1
    } else {
        return None;
    };
    match scan_subcommand(argv, start, COMPOSE_VALUE_OPTIONS, COMPOSE_BOOLEAN_OPTIONS) {
        SubcommandScan::Found(index) => match bytes(&argv[index]) {
            b"up" => {
                if boolean_option_enabled(argv, b"--detach", Some(b'd')).unwrap_or(false)
                    || long_option_enabled(argv, b"--wait")
                    || long_option_enabled(argv, b"--no-start")
                {
                    Some(StreamDecision::Capture)
                } else if long_option_enabled(argv, b"--watch")
                    || long_option_enabled(argv, b"--menu")
                {
                    Some(StreamDecision::Inherit)
                } else {
                    Some(StreamDecision::StreamFilter)
                }
            }
            b"logs" => Some(if has_follow_arg(&argv[index + 1..]) {
                StreamDecision::StreamFilter
            } else {
                StreamDecision::Capture
            }),
            _ => None,
        },
        SubcommandScan::Ambiguous => Some(StreamDecision::Inherit),
        SubcommandScan::Missing => None,
    }
}

fn kubectl_logs_decision(command: &[u8], argv: &[OsString]) -> Option<StreamDecision> {
    if command != b"kubectl" {
        return None;
    }
    match scan_subcommand(argv, 1, KUBECTL_VALUE_OPTIONS, KUBECTL_BOOLEAN_OPTIONS) {
        SubcommandScan::Found(index) if bytes(&argv[index]) == b"logs" => {
            Some(if has_follow_arg(&argv[index + 1..]) {
                StreamDecision::StreamFilter
            } else {
                StreamDecision::Capture
            })
        }
        SubcommandScan::Ambiguous if has_follow_arg(argv) => Some(StreamDecision::Inherit),
        _ => None,
    }
}

enum SubcommandScan {
    Found(usize),
    Missing,
    Ambiguous,
}

fn scan_subcommand(
    argv: &[OsString],
    mut index: usize,
    values: &[u8],
    booleans: &[u8],
) -> SubcommandScan {
    while index < argv.len() {
        let argument = bytes(&argv[index]);
        if argument == b"--" {
            return if index + 1 < argv.len() {
                SubcommandScan::Found(index + 1)
            } else {
                SubcommandScan::Missing
            };
        }
        if !argument.starts_with(b"-") {
            return SubcommandScan::Found(index);
        }
        if is_any(argument, booleans) {
            index += 1;
        } else if let Some(consumed) = option_consumption(argument, values) {
            index += consumed;
        } else {
            return SubcommandScan::Ambiguous;
        }
    }
    SubcommandScan::Missing
}

fn has_enabled_option(argv: &[OsString], options: &[u8]) -> bool {
    crate::catalog::words(options).any(|option| long_option_enabled(argv, option))
}

fn long_option_enabled(argv: &[OsString], option: &[u8]) -> bool {
    boolean_option_enabled(argv, option, None).unwrap_or(false)
}

fn boolean_option_enabled(argv: &[OsString], long: &[u8], short: Option<u8>) -> Option<bool> {
    let mut result = None;
    let mut index = 1;
    while index < argv.len() && bytes(&argv[index]) != b"--" {
        let argument = bytes(&argv[index]);
        if argument == long {
            result = Some(
                argv.get(index + 1)
                    .and_then(|value| boolean_value(bytes(value)))
                    .unwrap_or(true),
            );
        } else if let Some(value) = argument
            .strip_prefix(long)
            .and_then(|rest| rest.strip_prefix(b"="))
        {
            result = boolean_value(value).or(Some(true));
        } else if short.is_some_and(|short| {
            argument.starts_with(b"-")
                && !argument.starts_with(b"--")
                && argument[1..].contains(&short)
        }) {
            result = Some(true);
        }
        index += 1;
    }
    result
}

fn boolean_value(value: &[u8]) -> Option<bool> {
    if is_any_ascii_case(value, &[b"true".as_slice(), b"1", b"yes"]) {
        Some(true)
    } else if is_any_ascii_case(value, &[b"false".as_slice(), b"0", b"no"]) {
        Some(false)
    } else {
        None
    }
}

fn option_value<'a>(argv: &'a [OsString], option: &[u8]) -> Option<&'a [u8]> {
    for (index, argument) in argv.iter().enumerate().skip(1) {
        let argument = bytes(argument);
        if argument == b"--" {
            return None;
        }
        if argument == option {
            return argv.get(index + 1).map(bytes);
        }
        if let Some(value) = argument
            .strip_prefix(option)
            .and_then(|rest| rest.strip_prefix(b"="))
        {
            return Some(value);
        }
    }
    None
}

mod policy;
mod runners;

use policy::{exact_output_reason, has_follow_arg, is_follow_logs};
pub use policy::{is_raw_curl, requests_exact_output};
use runners::{
    COVERAGE_BOOLEAN, COVERAGE_VALUE, PYTHON_BOOLEAN, PYTHON_VALUE, UV_BOOLEAN, UV_VALUE,
    UVX_VALUE, after_word, basename, bytes, bytes_at, equals_at, has_any_arg, has_arg, is_any,
    is_any_ascii_case, unwrap_direct, unwrap_subcommand, unwrap_timeout,
};
