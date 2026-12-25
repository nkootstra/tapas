use crate::catalog::{is_word, words};

const QUERY_SHORT_FLAG_COMMANDS: &[u8] =
    b"make ninja just nox tox cargo go zig npm pnpm yarn bun webpack turbo next dotnet gradle gradlew mvn \
    mvnw swift xcodebuild uv uvx vite esbuild cmake ctest playwright poetry npx composer \
    pip pip3 mypy ruff eslint biome pre-commit prek prettier terraform tofu curl docker \
    docker-compose kubectl gh acli helm pytest jq";

pub(crate) const COMPOSE_VALUE_OPTIONS: &[u8] =
    b"--ansi --env-file -f --file --parallel --profile --progress --project-directory -p \
    --project-name";
pub(crate) const COMPOSE_BOOLEAN_OPTIONS: &[u8] = b"--all-resources --compatibility --dry-run";

/// kubectl global flags that take a value and can precede the subcommand.
pub(crate) const KUBECTL_VALUE_OPTIONS: &[u8] =
    b"--as --as-group --as-uid --cache-dir --certificate-authority --client-certificate \
    --client-key --cluster --context --kubeconfig -n --namespace --password --profile \
    --profile-output --request-timeout -s --server --tls-server-name --token --user \
    --username -v --v --vmodule";
pub(crate) const KUBECTL_BOOLEAN_OPTIONS: &[u8] =
    b"--disable-compression --insecure-skip-tls-verify --match-server-version \
    --warnings-as-errors";

pub(crate) fn option_consumption(argument: &[u8], options: &[u8]) -> Option<usize> {
    words(options).find_map(|option| {
        if argument == option {
            Some(2)
        } else if option.len() > 2
            && argument
                .strip_prefix(option)
                .is_some_and(|rest| rest.starts_with(b"="))
            || option.len() == 2 && argument.len() > 2 && argument.starts_with(option)
        {
            Some(1)
        } else {
            None
        }
    })
}

pub(crate) fn requests_passthrough(argv: &[&[u8]]) -> bool {
    requests_query(argv) || requests_machine_output(argv) || requests_exact_output(argv)
}

pub(crate) fn requests_query(argv: &[&[u8]]) -> bool {
    let Some(command) = command(argv) else {
        return false;
    };
    let arguments = options(argv);
    if arguments.iter().any(|argument| {
        matches!(*argument, b"--help" | b"--version")
            || matches!(*argument, b"-h" | b"-V") && is_word(QUERY_SHORT_FLAG_COMMANDS, command)
    }) || matches!(argv.get(1), Some(&b"help") | Some(&b"version"))
    {
        return true;
    }

    command == b"pytest"
        && has_any(
            arguments,
            b"--collect-only --co --fixtures --fixtures-per-test --markers \
                --trace-config",
        )
        || command == b"ruff"
            && argv.get(1).is_some_and(|argument| {
                matches!(
                    *argument,
                    b"rule" | b"config" | b"linter" | b"help" | b"version"
                )
            })
        || command == b"prettier"
            && has_any(
                arguments,
                b"--support-info --find-config-path --file-info",
            )
        || matches!(command, b"tsc" | b"vue-tsc") && has_any(arguments, b"--showConfig --listFilesOnly")
        || is_diagnostics(command)
            && has_long(arguments, b"--format --output --json")
        // eslint's short forms: `-f json` / `-fjson` and `-o report.txt`.
        || command == b"eslint"
            && (has_option(arguments, b"", b"-f") || has_option(arguments, b"", b"-o"))
        || command == b"dotnet" && arguments.iter().any(|argument| is_dotnet_query(argument))
}

fn rg_machine_output(arguments: &[&[u8]]) -> bool {
    const OUTPUT_FLAGS: &[u8] = b"--json --vimgrep --count --count-matches --files-with-matches \
        --files-without-match --files --type-list --null --null-data --only-matching \
        --passthru --stats";

    // These options can consume a flag-shaped value, including a literal --.
    const VALUE_FLAGS: &[u8] = b"--regexp --glob --glob-not --file --iglob --context-separator \
        --field-context-separator --field-match-separator --path-separator --pre-glob \
        --ignore-file";

    let mut args = arguments.iter().copied();
    while let Some(arg) = args.next() {
        match arg {
            b"--" => break,
            [b'-', b'-', ..] => {
                if is_word(VALUE_FLAGS, arg) {
                    args.next();
                } else if long_option(arg, b"--replace") || is_word(OUTPUT_FLAGS, arg) {
                    return true;
                }
            }
            [b'-', flags @ ..] => {
                for (index, flag) in flags.iter().enumerate() {
                    if b"cl0or".contains(flag) {
                        return true;
                    }
                    // A value ends the bundle. In -iecolor, color is the pattern.
                    if b"efEmjgGdtTABCM".contains(flag) {
                        if index + 1 == flags.len() {
                            args.next();
                        }
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    false
}

pub(crate) fn requests_machine_output(argv: &[&[u8]]) -> bool {
    let Some(command) = command(argv) else {
        return false;
    };
    let arguments = options(argv);
    match command {
        b"rg" => rg_machine_output(&argv[1..]),
        b"kubectl" => {
            has_option(arguments, b"--output", b"-o")
                || has_option(arguments, b"--label-columns", b"-L")
                || has_long(arguments, b"--template --sort-by")
                || has_any(
                    arguments,
                    b"--raw --no-headers --show-labels --output-watch-events \
                        --timestamps --prefix --json --jq",
                )
        }
        b"helm" => {
            has_option(arguments, b"--output", b"-o")
                || argv.get(1).is_some_and(|subcommand| *subcommand == b"get")
        }
        b"docker" | b"docker-compose" => {
            has_long(arguments, b"--format")
                || arguments
                    .iter()
                    .any(|argument| *argument == b"--progress=rawjson")
                || arguments
                    .windows(2)
                    .any(|pair| pair[0] == b"--progress" && pair[1] == b"rawjson")
                || has_any(arguments, b"-q --quiet --no-trunc")
                || command == b"docker-compose" && equals_at(argv, 1, b"config")
                || command == b"docker" && equals_at(argv, 1, b"inspect")
                || command == b"docker"
                    && equals_at(argv, 2, b"inspect")
                    && argv.get(1).is_some_and(|object| {
                        is_word(
                            b"container image network node plugin secret service volume \
                            manifest context",
                            object,
                        )
                    })
                || command == b"docker"
                    && equals_at(argv, 1, b"compose")
                    && equals_at(argv, 2, b"config")
        }
        b"aws" => has_long(
            arguments,
            b"--output --query --cli-binary-format --generate-cli-skeleton",
        ),
        b"jq" => true,
        b"ps" => {
            has_option(arguments, b"--format", b"-o")
                || has_option(arguments, b"", b"-O")
                || has_long(arguments, b"--cols --columns --width")
                || has_any(arguments, b"--headers --no-headers -w -ww")
        }
        b"psql" => {
            has_any(
                arguments,
                b"-A --no-align -t --tuples-only -z --field-separator-zero -0 \
                    --record-separator-zero --csv -H --html -x --expanded",
            ) || short_bundle_contains(arguments, b"Atz0Hx")
                || has_option(arguments, b"--field-separator", b"-F")
                || has_option(arguments, b"--record-separator", b"-R")
                || has_option(arguments, b"--pset", b"-P")
        }
        b"systemctl" => {
            argv.get(1).is_some_and(|subcommand| {
                matches!(
                    *subcommand,
                    b"show" | b"is-active" | b"is-enabled" | b"is-failed"
                )
            }) || has_option(arguments, b"--property", b"-p")
                || has_any(
                    arguments,
                    b"--value --no-legend --plain --full --show-types",
                )
                || has_option(arguments, b"--output", b"-o")
        }
        b"npm" | b"pnpm" | b"yarn" | b"bun" | b"composer" | b"pip" | b"pip3" | b"uv" | b"uvx" => {
            has_any(arguments, b"--ndjson --parseable --porcelain --json-stream")
                || has_long(arguments, b"--json --format --reporter")
        }
        // `gh --jq` and `gh --template` emit caller-shaped output that must
        // stay byte-exact; plain `--json` is compacted by the gh filter.
        b"gh" => has_long(arguments, b"--jq --template"),
        b"sqlite3" => {
            has_any(
                arguments,
                b"-csv -html -json -line -list -markdown -noheader -nullvalue -quote \
                    -separator -tabs",
            ) || has_long(arguments, b"-separator -nullvalue")
        }
        _ => false,
    }
}

pub(crate) fn log_metadata_option(arg: &[u8]) -> bool {
    arg == b"-t"
        || short_bundle_contains(&[arg], b"t")
        || words(b"--timestamps --details --no-log-prefix --prefix")
            .any(|option| long_option(arg, option))
}

pub(crate) fn requests_exact_output(argv: &[&[u8]]) -> bool {
    let Some(command) = command(argv) else {
        return false;
    };
    let arguments = options(argv);
    match command {
        b"docker" | b"docker-compose" => arguments
            .iter()
            .skip_while(|arg| **arg != b"logs")
            .any(|arg| log_metadata_option(arg)),
        b"cargo" => {
            has_any(arguments, b"--json")
                || option_values(arguments, b"--message-format", b"")
                    .any(|value| value.starts_with(b"json") || value.starts_with(b"libtest-json"))
        }
        b"nextest" => option_values(arguments, b"--message-format", b"")
            .any(|value| value.starts_with(b"json") || value.starts_with(b"libtest-json")),
        b"go" => {
            has_any(arguments, b"-json")
                || option_values(arguments, b"-json", b"").any(|value| value != b"false")
        }
        b"jest" | b"vitest" => {
            has_any(arguments, b"--json")
                || has_long(arguments, b"--outputFile")
                || option_values(arguments, b"--reporter", b"")
                    .chain(option_values(arguments, b"--reporters", b""))
                    .any(is_custom_reporter)
        }
        b"pip" | b"pip3" => argv.get(1).is_some_and(|subcommand| {
            matches!(*subcommand, b"freeze" | b"show" | b"check" | b"inspect")
        }),
        b"ctest" => {
            has_any(arguments, b"-N --print-labels -D -M -T -S")
                || has_long(arguments, b"--show-only --output-junit")
        }
        b"playwright" => {
            has_any(options(argv), b"--list")
                || option_values(arguments, b"--reporter", b"").any(is_custom_reporter)
                || has_long(arguments, b"--output")
        }
        b"prisma" => {
            arguments.contains(&b"migrate".as_slice())
                && (has_any(arguments, b"--script") || has_option(arguments, b"--output", b"-o"))
        }
        b"phpunit" | b"pest" | b"artisan" => arguments
            .iter()
            .any(|argument| matches!(*argument, b"--teamcity" | b"php://stdout")),
        b"rspec" => {
            has_any(arguments, b"--dry-run")
                || option_values(arguments, b"--format", b"-f").any(|format| !is_rspec_text(format))
                || has_option(arguments, b"--out", b"-o")
        }
        b"rubocop" => {
            // `clang` is the default format without the progress line.
            option_values(arguments, b"--format", b"-f")
                .any(|format| !matches!(format, b"p" | b"progress" | b"c" | b"clang"))
                || has_option(arguments, b"--out", b"-o")
        }
        b"golangci-lint" => arguments.iter().any(|argument| {
            long_option(argument, b"--out-format") || argument.starts_with(b"--output.")
        }),
        b"dotnet" => {
            has_option(arguments, b"--logger", b"-l")
                || has_option(arguments, b"--output", b"-o")
                || has_long(
                    arguments,
                    b"--results-directory --artifacts-path --report --report-formats",
                )
        }
        b"gt" | b"graphite" => has_any(arguments, b"--json") || has_long(arguments, b"--format"),
        b"diff" => diff_requests_exact(arguments),
        b"head" | b"tail" => {
            has_any(
                arguments,
                b"-q --quiet --silent -v --verbose -z --zero-terminated",
            ) || has_option(arguments, b"--bytes", b"-c")
                || has_option(arguments, b"--lines", b"-n")
        }
        b"psql" => {
            has_option(arguments, b"--output", b"-o")
                || has_option(arguments, b"--log-file", b"-L")
                || has_any(
                    arguments,
                    b"--echo-all --echo-errors --echo-hidden --single-line",
                )
                || option_values(arguments, b"--command", b"-c").any(psql_copy_command)
                || requests_machine_output(argv)
        }
        b"curl" => {
            repeated_curl_verbose(arguments)
                || has_long(arguments, b"--trace --trace-ascii --trace-config --stderr")
                || has_option(arguments, b"--write-out", b"-w")
                || has_option(arguments, b"--config", b"-K")
        }
        b"cat" | b"bat" | b"batcat" => arguments.iter().any(|argument| argument.starts_with(b"-")),
        b"grep" => grep_requests_exact(argv, arguments),
        b"find" => has_any(
            arguments,
            b"-ls -fls -printf -fprintf -print0 -fprint0 -exec -execdir -ok -okdir \
                -delete -D",
        ),
        b"tree" => arguments.iter().any(|argument| {
            const SUPPORTED: &[u8] = b"-a -d -L -I -P --dirsfirst --noreport --prune";
            argument.len() >= 2 && argument[0] == b'-' && !is_word(SUPPORTED, argument)
        }),
        b"ls" => ls_requests_exact(arguments),
        b"make" => {
            has_any(
                arguments,
                b"--dry-run --just-print --recon --trace V=1 V=2 VERBOSE=1",
            ) || has_flag(arguments, b"n", b"CEIOWfjlo")
        }
        // `ninja -t commands` lists what a build would run.
        b"ninja" => has_any(arguments, b"--verbose") || has_flag(arguments, b"nvt", b"Cdfjklw"),
        b"just" => has_any(arguments, b"-n --dry-run"),
        // The source lines below each finding.
        b"flake8" => has_any(arguments, b"--show-source"),
        b"composer" | b"gradle" | b"gradlew" | b"mocha" | b"poetry" => {
            has_any(arguments, b"--dry-run")
        }
        b"pre-commit" | b"prek" => has_any(arguments, b"-v --verbose --dry-run"),
        b"swift" => equals_at(argv, 1, b"build") && has_any(arguments, b"-v --verbose -vv"),
        b"git" => arguments.iter().any(|argument| {
            matches!(*argument, b"--format" | b"--pretty")
                || argument.starts_with(b"--format=")
                || argument.starts_with(b"--pretty=")
        }),
        _ => false,
    }
}

pub(crate) fn options<'a>(argv: &'a [&'a [u8]]) -> &'a [&'a [u8]] {
    let arguments = argv.get(1..).unwrap_or_default();
    &arguments[..arguments
        .iter()
        .position(|argument| *argument == b"--")
        .unwrap_or(arguments.len())]
}

fn command<'a>(argv: &'a [&'a [u8]]) -> Option<&'a [u8]> {
    argv.first()
        .map(|command| crate::catalog::command_basename_bytes(command))
}

fn has_any(arguments: &[&[u8]], needles: &[u8]) -> bool {
    arguments.iter().any(|argument| is_word(needles, argument))
}

/// Whether any of the long options in `options` is present, with or without
/// an `=value`.
fn has_long(arguments: &[&[u8]], options: &[u8]) -> bool {
    words(options).any(|option| {
        arguments
            .iter()
            .any(|argument| long_option(argument, option))
    })
}

/// Whether an argument is the long option, with or without `=value`, or starts
/// with the short one, so that a joined value such as `-ofile` counts. Use
/// [`has_long`] for an option without a short form.
fn has_option(arguments: &[&[u8]], long: &[u8], short: &[u8]) -> bool {
    debug_assert!(!short.is_empty());
    arguments.iter().any(|argument| {
        !long.is_empty() && long_option(argument, long) || argument.starts_with(short)
    })
}

fn option_values<'a>(
    arguments: &'a [&'a [u8]],
    long: &'a [u8],
    short: &'a [u8],
) -> impl Iterator<Item = &'a [u8]> + 'a {
    arguments
        .iter()
        .enumerate()
        .filter_map(move |(index, argument)| {
            if *argument == long || !short.is_empty() && *argument == short {
                return arguments.get(index + 1).copied();
            }
            if !long.is_empty()
                && let Some(value) = argument
                    .strip_prefix(long)
                    .and_then(|rest| rest.strip_prefix(b"="))
            {
                return Some(value);
            }
            if !short.is_empty() && short.len() == 2 && argument.starts_with(short) {
                return argument
                    .get(short.len()..)
                    .filter(|value| !value.is_empty());
            }
            None
        })
}

fn is_custom_reporter(reporter: &[u8]) -> bool {
    !matches!(reporter, b"list" | b"line" | b"dot")
}

/// The formats that RSpec writes for people, by every name it knows them.
pub(crate) fn is_rspec_text(format: &[u8]) -> bool {
    matches!(
        format,
        b"p" | b"progress" | b"d" | b"doc" | b"documentation"
    )
}

fn short_option_joined(argument: &[u8], option: &[u8]) -> bool {
    argument.starts_with(option) && argument.len() > option.len()
}

fn grep_requests_exact(argv: &[&[u8]], arguments: &[&[u8]]) -> bool {
    const GREP_FLAGS: &[u8] =
        b"-c --count -l --files-with-matches -L --files-without-match -o --only-matching -q \
        --quiet -b --byte-offset -z --null-data -Z --null -a --text -I --binary-files";

    arguments.iter().any(|argument| {
        if !argument.starts_with(b"-") {
            return false;
        }
        is_word(GREP_FLAGS, argument)
            || words(b"-A -B -C --after-context --before-context --context")
                .any(|prefix| argument.starts_with(prefix))
                && !crate::filters::listing::groups_grep_hits(argv)
    })
}

fn diff_requests_exact(arguments: &[&[u8]]) -> bool {
    const DIFF_FLAGS: &[u8] =
        b"-c --context -C -u --unified -U -e --ed -f --forward-ed -n --rcs -y --side-by-side \
        --left-column --suppress-common-lines -q --brief --normal --color --expand-tabs -t \
        --initial-tab -T --strip-trailing-cr -D --ifdef";
    arguments.iter().any(|argument| {
        if !argument.starts_with(b"-") {
            return false;
        }
        is_word(DIFF_FLAGS, argument)
            || words(
                b"--context --unified --color --palette --tabsize --line-format \
                --old-line-format --new-line-format --unchanged-line-format",
            )
            .any(|option| long_option(argument, option))
            || short_option_joined(argument, b"-C")
            || short_option_joined(argument, b"-U")
            || short_option_joined(argument, b"-D")
    })
}

fn repeated_curl_verbose(arguments: &[&[u8]]) -> bool {
    curl_verbosity(arguments) > 1
}

pub(crate) fn curl_verbosity(arguments: &[&[u8]]) -> usize {
    let mut verbosity = 0usize;
    for argument in arguments.iter().take_while(|argument| **argument != b"--") {
        if *argument == b"--no-verbose" {
            return 0;
        }
        if *argument == b"--verbose" {
            verbosity += 1;
        } else if argument.starts_with(b"-") && !argument.starts_with(b"--") {
            verbosity += argument[1..].iter().filter(|byte| **byte == b'v').count();
        }
    }
    verbosity
}

fn psql_copy_command(command: &[u8]) -> bool {
    let command = command.trim_ascii_start();
    command.starts_with(b"\\copy")
        || command
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"copy"))
}

fn long_option(argument: &[u8], option: &[u8]) -> bool {
    argument == option
        || argument
            .strip_prefix(option)
            .is_some_and(|rest| rest.starts_with(b"="))
}

fn short_bundle_contains(arguments: &[&[u8]], needles: &[u8]) -> bool {
    arguments.iter().any(|argument| {
        argument.len() >= 3
            && argument[0] == b'-'
            && argument[1] != b'-'
            && argument[1..].iter().any(|byte| needles.contains(byte))
    })
}

/// Whether one of the short `flags` is present, alone or in a bundle such as
/// `-Bn`. The rest of an argument after one of `with_value` is its value.
fn has_flag(arguments: &[&[u8]], flags: &[u8], with_value: &[u8]) -> bool {
    arguments.iter().any(|argument| {
        argument.strip_prefix(b"-").is_some_and(|bundle| {
            bundle
                .iter()
                .take_while(|byte| **byte != b'-' && !with_value.contains(byte))
                .any(|byte| flags.contains(byte))
        })
    })
}

fn equals_at(argv: &[&[u8]], index: usize, expected: &[u8]) -> bool {
    argv.get(index)
        .is_some_and(|argument| *argument == expected)
}

fn is_diagnostics(command: &[u8]) -> bool {
    is_word(
        b"mypy ruff eslint biome pre-commit prek prettier terraform tofu flake8 pylint pyright \
            basedpyright oxlint shellcheck stylelint yamllint markdownlint markdownlint-cli2 ty \
            cc c++ gcc g++ clang clang++ ansible-playbook",
        command,
    )
}

fn is_dotnet_query(argument: &[u8]) -> bool {
    let rest = if let Some(rest) = argument.strip_prefix(b"--") {
        rest
    } else if matches!(argument.first(), Some(b'-' | b'/')) {
        &argument[1..]
    } else {
        return false;
    };
    [b"getproperty".as_slice(), b"getitem", b"gettargetresult"]
        .iter()
        .any(|query| {
            rest.get(..query.len())
                .is_some_and(|name| name.eq_ignore_ascii_case(query))
                && rest.get(query.len()) == Some(&b':')
        })
}

fn ls_requests_exact(arguments: &[&[u8]]) -> bool {
    for argument in arguments {
        if argument.len() < 2 || argument[0] != b'-' {
            continue;
        }
        if argument[1] == b'-' {
            if matches!(
                *argument,
                b"--all" | b"--almost-all" | b"--directory" | b"--recursive" | b"--classify"
            ) || argument.starts_with(b"--classify=")
                || argument.starts_with(b"--indicator-style=")
                || argument.strip_prefix(b"--format=").is_some_and(|format| {
                    matches!(
                        format,
                        b"across" | b"commas" | b"horizontal" | b"single-column" | b"vertical"
                    )
                })
            {
                continue;
            }
            return true;
        }
        if argument[1..]
            .iter()
            .any(|flag| !b"1ACFRadmpx".contains(flag))
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::requests_passthrough;

    #[test]
    fn eslint_format_and_output_options_bypass_compaction() {
        for argv in [
            &[b"eslint".as_slice(), b"--format", b"json", b"."][..],
            &[b"eslint", b"--format=json", b"."],
            &[b"eslint", b"-f", b"json", b"."],
            &[b"eslint", b"-fjson", b"."],
            &[b"eslint", b"-o", b"report.txt", b"."],
        ] {
            assert!(requests_passthrough(argv), "{argv:?}");
        }
        assert!(!requests_passthrough(&[b"eslint", b"--fix", b"."]));
        assert!(!requests_passthrough(&[b"eslint", b"."]));
    }
}
