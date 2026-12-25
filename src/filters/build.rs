use super::{
    EvidenceClass, FilterError, StreamFilterDecision, StreamFilterInput, StreamFilterOutput,
    append_line, byte_after_lines, command_basename, contains_any, contains_ignore_ascii_case,
    find_subslice, memchr, trim_ascii_end_space as trim_ascii_end,
};

pub(crate) fn handles_argv(argv: &[&[u8]]) -> bool {
    crate::catalog::family_handles!(argv, crate::catalog::BUILD_FILTER_COMMANDS)
}

pub fn dispatch_streams_argv(
    argv: &[&[u8]],
    stdout: &[u8],
    stderr: &[u8],
    exit_code: i32,
    lossless: bool,
) -> Result<StreamFilterOutput, FilterError> {
    dispatch_streams_decision(StreamFilterInput::new(
        argv, stdout, stderr, exit_code, lossless,
    ))
    .map(|decision| decision.into_output(stdout, stderr))
}

pub(crate) fn dispatch_streams_decision(
    input: StreamFilterInput<'_>,
) -> Result<StreamFilterDecision, FilterError> {
    let StreamFilterInput {
        argv,
        stdout,
        stderr,
        exit_code,
        lossless,
    } = input;
    if argv.is_empty() {
        return Err(FilterError::InvalidInput);
    }
    if lossless
        || std::str::from_utf8(stdout).is_err()
        || std::str::from_utf8(stderr).is_err()
        || crate::invocation_policy::requests_passthrough(argv)
    {
        return Ok(StreamFilterDecision::Unchanged);
    }

    let command = command_basename(argv[0]);
    let arg1 = argv.get(1).copied().unwrap_or_default();
    if is_task_runner(command)
        || runs_in_container(command, argv)
        || matches!(
            command,
            b"bundle" | b"deno" | b"lerna" | b"nx" | b"pdm" | b"poetry" | b"sphinx-build"
        )
        || command == b"cmake" && arg1 == b"--build"
    {
        let reports = [stdout, stderr].map(super::diagnostics::compact_compiler_reports);
        let found = reports.iter().any(Option::is_some);
        let [out, err] = [(&reports[0], stdout), (&reports[1], stderr)]
            .map(|(report, output)| report.as_deref().unwrap_or(output));
        // A target can run the tests or checks of any tool.
        let tools = super::test_tools::compact_script_streams(out, err);
        let chunks = (exit_code == 0 && command != b"turbo")
            .then(|| {
                let [out, err] = tools.as_ref().map_or([out, err], |[out, err]| [out, err]);
                sum_up_script_chunks(out, err)
            })
            .flatten();
        let tools = chunks.or(tools);
        if found || tools.is_some() {
            let [out, err] = tools.unwrap_or_else(|| [out.to_vec(), err.to_vec()]);
            let rest = dispatch_known(argv, &out, &err, exit_code)?;
            return Ok(match rest {
                StreamFilterDecision::Applied(_) => rest,
                _ => StreamFilterDecision::Applied(StreamFilterOutput::new(
                    out,
                    err,
                    compact_evidence(exit_code),
                )),
            });
        }
    }
    dispatch_known(argv, stdout, stderr, exit_code)
}

/// `docker compose exec api sh -c "cd app && pytest"`
fn runs_in_container(command: &[u8], argv: &[&[u8]]) -> bool {
    let starts = |words: &[&[u8]]| {
        words
            .iter()
            .any(|word| crate::catalog::is_word(b"exec run", word))
    };
    match argv.get(1) {
        Some(&b"exec") => matches!(command, b"docker" | b"docker-compose"),
        Some(&b"compose") => command == b"docker" && starts(&argv[2..]),
        _ => command == b"docker-compose" && starts(&argv[1..]),
    }
}

fn is_task_runner(command: &[u8]) -> bool {
    matches!(command, b"make" | b"ninja" | b"just" | b"nox" | b"tox")
}

fn dispatch_known(
    argv: &[&[u8]],
    stdout: &[u8],
    stderr: &[u8],
    exit_code: i32,
) -> Result<StreamFilterDecision, FilterError> {
    let command = command_basename(argv[0]);
    let arg1 = argv.get(1).copied().unwrap_or_default();
    if command == b"prisma" {
        let Some(route) = prisma::route(argv) else {
            return Ok(StreamFilterDecision::Passthrough);
        };
        if prisma::matches(route, stdout) || prisma::matches(route, stderr) {
            return Ok(StreamFilterDecision::compact_single_stream(
                stdout,
                stderr,
                compact_evidence(exit_code),
                &prisma::compact,
            ));
        }
        return Ok(StreamFilterDecision::Passthrough);
    }
    if command == b"rake" {
        if rake::is_metadata_route(argv) {
            if rake::matches(argv, stdout) || rake::matches(argv, stderr) {
                return Ok(StreamFilterDecision::compact_single_stream(
                    stdout,
                    stderr,
                    compact_evidence(exit_code),
                    &|stdout, stderr| {
                        let mut output = Vec::with_capacity(stdout.len() + stderr.len());
                        output.extend_from_slice(stdout);
                        output.extend_from_slice(stderr);
                        output
                    },
                ));
            }
            return Ok(StreamFilterDecision::Passthrough);
        }
        return Ok(super::test_tools::compact_ruby_tests(stdout, stderr));
    }
    if command == b"cargo"
        && arg1 == b"tree"
        && let Some(tree) = super::package::tree::compact_tree(stdout)
    {
        return StreamFilterDecision::compacted(tree, stderr, EvidenceClass::FactComplete);
    }
    if apple::is_apple_build(argv, stdout, stderr) {
        let output = StreamFilterOutput::new(
            apple::compact_apple_build(stdout),
            apple::compact_apple_build(stderr),
            compact_evidence(exit_code),
        );
        return Ok(if output.stdout.is_empty() && output.stderr.is_empty() {
            StreamFilterDecision::Unchanged
        } else {
            StreamFilterDecision::Applied(output)
        });
    }
    // The reason of a failure can be in lines that no filter knows, so these
    // reports lose only what is known to be routine.
    if exit_code != 0
        && (docker::route(command, argv)
            || docker::pull_route(command, argv)
            || matches!(command, b"gradle" | b"gradlew" | b"mvn" | b"mvnw"))
    {
        return Ok(
            match super::test_tools::compact_script_streams(stdout, stderr) {
                Some([stdout, stderr]) => StreamFilterDecision::Applied(StreamFilterOutput::new(
                    stdout,
                    stderr,
                    compact_evidence(exit_code),
                )),
                None => StreamFilterDecision::Unchanged,
            },
        );
    }
    if exit_code != 0
        && !stderr.is_empty()
        && !(has_recognized_failure(&exact::strip_ansi(stdout))
            || has_recognized_failure(&exact::strip_ansi(stderr)))
    {
        return Ok(StreamFilterDecision::Unchanged);
    }
    if matches!(command, b"docker" | b"docker-compose")
        && exit_code == 0
        && (stdout.is_empty() != stderr.is_empty())
        && let output = if stdout.is_empty() { stderr } else { stdout }
        && let Some(compact) = if docker::route(command, argv) {
            // Docker can print its own lines below the build, such as warnings.
            docker::compact(output).or_else(|| docker::compact_in_script(output))
        } else if docker::pull_route(command, argv) {
            docker::compact_pull(output)
        } else {
            None
        }
    {
        let (stdout, stderr) = if stdout.is_empty() {
            (Vec::new(), compact)
        } else {
            (compact, Vec::new())
        };
        return Ok(StreamFilterDecision::Applied(StreamFilterOutput::new(
            stdout,
            stderr,
            EvidenceClass::PotentiallyLossy,
        )));
    }
    if exit_code == 0 {
        if command == b"vite"
            && catalog_routes::vite_route(argv)
            && catalog_routes::matches_vite(stdout, stderr)
        {
            return Ok(StreamFilterDecision::compact_report(
                stdout,
                stderr,
                exit_code,
                &|input| catalog_routes::matches_vite(input, b""),
                &compact_build_output,
            ));
        }
        if command == b"esbuild"
            && catalog_routes::esbuild_route(argv)
            && catalog_routes::matches_esbuild(stdout, stderr)
        {
            return Ok(StreamFilterDecision::compact_report(
                stdout,
                stderr,
                exit_code,
                &|input| catalog_routes::matches_esbuild(input, b""),
                &catalog_routes::compact_esbuild,
            ));
        }
        if command == b"cmake"
            && catalog_routes::cmake_route(argv)
            && catalog_routes::matches_cmake(stdout, stderr)
        {
            return Ok(StreamFilterDecision::compact_report(
                stdout,
                stderr,
                exit_code,
                &|input| catalog_routes::matches_cmake(input, b""),
                &catalog_routes::compact_cmake,
            ));
        }
    }
    let generic_build_route = is_task_runner(command)
        || command == b"cargo" && matches!(arg1, b"build" | b"check" | b"clippy" | b"install")
        || command == b"go" && arg1 == b"build"
        || command == b"zig" && arg1 == b"build";
    if generic_build_route && matches_build_compact(stdout, stderr) {
        return Ok(StreamFilterDecision::compact_report(
            stdout,
            stderr,
            exit_code,
            &|input| matches_build_compact(input, b""),
            &compact_build,
        ));
    }

    let frontend_build_route = command == b"webpack"
        || command == b"turbo"
        || command == b"next" && arg1 == b"build"
        || is_js_build(argv);
    if frontend_build_route && (matches_build_output(stdout) || matches_build_output(stderr)) {
        return Ok(StreamFilterDecision::compact_report(
            stdout,
            stderr,
            exit_code,
            &matches_build_output,
            &compact_build_output,
        ));
    }

    if command == b"dotnet"
        && matches!(arg1, b"build" | b"test" | b"format" | b"restore")
        && (!matches!(arg1, b"build" | b"format")
            || dotnet::matches_command_output(arg1, stdout)
            || dotnet::matches_command_output(arg1, stderr))
    {
        return Ok(StreamFilterDecision::compact_single_stream(
            stdout,
            stderr,
            compact_evidence(exit_code),
            &compact_dotnet,
        ));
    }
    if matches!(command, b"gradle" | b"gradlew")
        && (matches_gradle(stdout) || matches_gradle(stderr))
    {
        return Ok(StreamFilterDecision::compact_report(
            stdout,
            stderr,
            exit_code,
            &matches_gradle,
            &compact_gradle,
        ));
    }
    if matches!(command, b"mvn" | b"mvnw") && (matches_maven(stdout) || matches_maven(stderr)) {
        return Ok(StreamFilterDecision::compact_report(
            stdout,
            stderr,
            exit_code,
            &matches_maven,
            &compact_maven,
        ));
    }
    if matches!(command, b"pnpm" | b"npx" | b"bunx")
        && (has_package_prelude(stdout) || has_package_prelude(stderr))
    {
        return Ok(StreamFilterDecision::compact_single_stream(
            stdout,
            stderr,
            compact_evidence(exit_code),
            &compact_package_tool,
        ));
    }

    Ok(StreamFilterDecision::Unchanged)
}

/// Tells whether a package manager runs the script `build`. Its output is
/// shortened as that of one build.
pub(crate) fn is_js_build(argv: &[&[u8]]) -> bool {
    matches!(
        command_basename(argv[0]),
        b"npm" | b"pnpm" | b"yarn" | b"bun"
    ) && matches!(argv[1..], [b"build", ..] | [b"run", b"build", ..])
}

/// Sums up the chunks of a build in both streams of a script that passed.
pub(crate) fn sum_up_script_chunks(stdout: &[u8], stderr: &[u8]) -> Option<[Vec<u8>; 2]> {
    let found = [stdout, stderr].map(frontend::sum_up_vite_chunks);
    found.iter().any(Option::is_some).then(|| {
        let [out, err] = found;
        [
            out.unwrap_or_else(|| stdout.to_vec()),
            err.unwrap_or_else(|| stderr.to_vec()),
        ]
    })
}

/// Reports whether a line, after leading spaces, tabs or carriage returns,
/// starts with one of `PACKAGE_PRELUDE_PREFIXES` and goes on to mention
/// ` package`. Searches the whole input for each prefix and checks only the
/// lines that hold one.
pub(crate) fn has_package_prelude(input: &[u8]) -> bool {
    PACKAGE_PRELUDE_PREFIXES.iter().any(|prefix| {
        let mut from = 0;
        while let Some(found) = find_subslice(&input[from..], prefix) {
            let at = from + found;
            let indent = input[..at]
                .iter()
                .rev()
                .take_while(|byte| matches!(byte, b' ' | b'\t' | b'\r'))
                .count();
            let line_start = at - indent;
            if line_start == 0 || input[line_start - 1] == b'\n' {
                let rest_start = at + prefix.len();
                let line_end =
                    memchr(b'\n', &input[rest_start..]).map_or(input.len(), |end| rest_start + end);
                if find_subslice(&input[rest_start..line_end], b" package").is_some() {
                    return true;
                }
            }
            from = at + 1;
        }
        false
    })
}

const PACKAGE_PRELUDE_PREFIXES: &[&[u8]] =
    &[b"Installed ", b"Resolved ", b"Prepared ", b"Downloaded "];

pub(super) mod apple;
mod catalog_routes;
pub(super) mod docker;
pub(super) mod dotnet;
mod exact;
mod frontend;
pub(super) mod java;
pub(super) mod maven_script;
mod native;
mod package_tool;
mod prisma;
mod rake;
pub(super) mod sphinx;
mod warnings;

use dotnet::{compact_dotnet, compact_evidence, has_recognized_failure, matches_build_output};
use exact::trim_ascii_start;
use frontend::{compact_build_output, matches_build_compact};
use java::{compact_gradle, compact_maven, matches_maven};
use native::compact_build;
use package_tool::{compact_package_tool, matches_gradle};

#[cfg(test)]
mod tests {
    use super::exact::trim_ascii_start;
    use super::{find_subslice, has_package_prelude, trim_ascii_end};

    #[test]
    fn package_prelude_matches_per_line_scan() {
        fn per_line(input: &[u8]) -> bool {
            input.split(|byte| *byte == b'\n').any(|raw| {
                let line = trim_ascii_end(trim_ascii_start(raw));
                [
                    b"Installed ".as_slice(),
                    b"Resolved ",
                    b"Prepared ",
                    b"Downloaded ",
                ]
                .iter()
                .any(|prefix| {
                    line.strip_prefix(*prefix)
                        .is_some_and(|rest| find_subslice(rest, b" package").is_some())
                })
            })
        }
        const PIECES: [&[u8]; 9] = [
            b"Installed ",
            b"Resolved ",
            b" package",
            b"package",
            b"x",
            b" ",
            b"\t",
            b"\r",
            b"\n",
        ];
        let mut state = 0x2d1b_9a4f_u32;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        for _ in 0..20_000 {
            let input: Vec<u8> = (0..next() % 10)
                .flat_map(|_| PIECES[next() as usize % PIECES.len()].iter().copied())
                .collect();
            assert_eq!(
                has_package_prelude(&input),
                per_line(&input),
                "input {:?}",
                String::from_utf8_lossy(&input)
            );
        }
    }
}
