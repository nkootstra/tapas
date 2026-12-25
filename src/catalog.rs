use std::ffi::OsStr;
use std::path::Path;

/// The tapas command catalog.
///
/// Tapas owns this catalog directly. It is no longer derived from the archived
/// smll project; new commands are added here together with their filter
/// implementation, fixtures, and regression cases (enforced by
/// `scripts/audit_catalog.py`).
pub const AUTO_WRAP_COMMANDS: &[&str] = &[
    "acli",
    "ansible-playbook",
    "artisan",
    "astro",
    "aws",
    "basedpyright",
    "bat",
    "batcat",
    "biome",
    "brew",
    "bun",
    "bundle",
    "bunx",
    "c++",
    "cargo",
    "cc",
    "clang",
    "clang++",
    "cmake",
    "composer",
    "ctest",
    "curl",
    "deno",
    "df",
    "diff",
    "docker",
    "docker-compose",
    "dotnet",
    "du",
    "esbuild",
    "eslint",
    "find",
    "flake8",
    "g++",
    "gcc",
    "gh",
    "git",
    "go",
    "golangci-lint",
    "gradle",
    "gradlew",
    "grep",
    "gt",
    "helm",
    "jest",
    "jq",
    "just",
    "kubectl",
    "lerna",
    "ls",
    "lsof",
    "make",
    "markdownlint",
    "markdownlint-cli2",
    "mocha",
    "mvn",
    "mvnw",
    "mypy",
    "next",
    "ninja",
    "nox",
    "npm",
    "nx",
    "oxlint",
    "pdm",
    "pest",
    "phpstan",
    "phpunit",
    "pip",
    "pip3",
    "playwright",
    "pnpm",
    "poetry",
    "pre-commit",
    "prek",
    "prisma",
    "ps",
    "psql",
    "pup",
    "pylint",
    "pyright",
    "pytest",
    "rails",
    "rake",
    "rg",
    "rspec",
    "rubocop",
    "ruff",
    "shellcheck",
    "sphinx-build",
    "sqlite3",
    "stylelint",
    "svelte-check",
    "swift",
    "systemctl",
    "terraform",
    "tofu",
    "tox",
    "tree",
    "tsc",
    "turbo",
    "ty",
    "unittest",
    "uv",
    "uvx",
    "vite",
    "vitest",
    "vue-tsc",
    "webpack",
    "xcodebuild",
    "yamllint",
    "yarn",
    "zig",
];
pub const WRAPPER_COMMANDS: &[&str] = &[
    "acli",
    "ansible-playbook",
    "artisan",
    "astro",
    "aws",
    "basedpyright",
    "bash",
    "bat",
    "batcat",
    "biome",
    "brew",
    "bun",
    "bundle",
    "bunx",
    "c++",
    "cargo",
    "cat",
    "cc",
    "clang",
    "clang++",
    "cmake",
    "composer",
    "ctest",
    "curl",
    "deno",
    "df",
    "diff",
    "docker",
    "docker-compose",
    "dotnet",
    "du",
    "env",
    "esbuild",
    "eslint",
    "find",
    "flake8",
    "g++",
    "gcc",
    "gh",
    "git",
    "go",
    "golangci-lint",
    "gradle",
    "gradlew",
    "grep",
    "gt",
    "head",
    "helm",
    "jest",
    "jq",
    "just",
    "kubectl",
    "lerna",
    "ls",
    "lsof",
    "make",
    "markdownlint",
    "markdownlint-cli2",
    "mocha",
    "mvn",
    "mvnw",
    "mypy",
    "next",
    "ninja",
    "nox",
    "node",
    "npm",
    "nx",
    "oxlint",
    "pdm",
    "pest",
    "phpstan",
    "phpunit",
    "pip",
    "pip3",
    "playwright",
    "pnpm",
    "poetry",
    "pre-commit",
    "prek",
    "prettier",
    "prisma",
    "ps",
    "psql",
    "pup",
    "pylint",
    "pyright",
    "pytest",
    "rails",
    "rake",
    "rg",
    "rspec",
    "rubocop",
    "ruff",
    "sh",
    "shellcheck",
    "sphinx-build",
    "sqlite3",
    "stylelint",
    "svelte-check",
    "swift",
    "systemctl",
    "tail",
    "terraform",
    "tofu",
    "tox",
    "tree",
    "tsc",
    "turbo",
    "ty",
    "unittest",
    "uv",
    "uvx",
    "vite",
    "vitest",
    "vue-tsc",
    "wc",
    "webpack",
    "xcodebuild",
    "yamllint",
    "yarn",
    "zig",
    "zsh",
];
pub const GIT_SUBCOMMANDS: &[&str] = &[
    "add", "blame", "branch", "checkout", "commit", "config", "diff", "fetch", "grep", "log",
    "merge", "pull", "push", "remote", "rebase", "reflog", "shortlog", "show", "stash", "status",
    "switch", "tag", "worktree",
];
pub const PIPE_DETECTORS: &[&str] = &[
    "git_status",
    "git_branch",
    "git_reflog",
    "git_show",
    "GitDiffPipe",
    "GitLogCompact",
    "git_commit",
    "git_merge",
    "git_blame",
    "cargo_test",
    "jest",
    "js_test",
    "tsc",
    "go_test",
    "pytest",
    "kubectl_compact",
    "docker_compact",
    "npm_install",
    "tree",
    "ls_compact",
    "FindCompactPipe",
    "DuCompactPipe",
    "CurlCompactPipe",
    "GenericCompactPipe",
];
pub const TRANSPARENT_RUNNERS: &[&str] = &[
    "bundle exec",
    "bunx",
    "c8",
    "conda run",
    "corepack",
    "coverage run -m",
    "docker compose exec",
    "docker compose run",
    "docker exec",
    "docker run",
    "hatch run",
    "kubectl exec",
    "mise exec",
    "nix develop -c",
    "npx",
    "nyc",
    "pdm run",
    "pipenv run",
    "pnpm exec",
    "poetry run",
    "python -m",
    "rye run",
    "timeout",
    "uv run",
    "uvx",
    "xvfb-run",
];
pub const COMPACT_ROUTES: &[&str] = &[
    "pip/pip3:pip_table",
    "uv:uv_project",
    "uv:uv_pip_list",
    "uv:uv_pip",
    "vite:vite_build",
    "esbuild:esbuild_file_build",
    "cmake:cmake_configure",
    "cmake:cmake_build",
    "ctest:ctest_finite",
    "helm:helm_read",
    "grep:grep_multifile",
    "docker/docker-compose:docker_buildkit",
    "docker/docker-compose:docker_stats_finite",
    "docker:docker_container_stats_finite",
    "git:git_status",
    "git:git_log",
    "git:git_diff",
    "git:git_show",
    "git:git_stash_list",
    "gh:gh_pr_view",
    "gh:gh_pr_checks",
    "gh:gh_run_list",
    "gh:gh_issue_view",
    "gt:gt_log",
    "gt:gt_status",
    "cargo:cargo_test",
    "cargo:cargo_nextest",
    "cargo:cargo_build",
    "cargo:cargo_check",
    "cargo:cargo_clippy",
    "jest:jest",
    "vitest:vitest",
    "tsc/vue-tsc:tsc",
    "eslint:eslint",
    "biome:biome",
    "pnpm:pnpm_list",
    "pnpm:pnpm_outdated",
    "next:next_build",
    "prisma:prisma_migrate",
    "playwright:playwright_test",
    "pytest:pytest",
    "unittest:unittest",
    "ruff:ruff",
    "mypy:mypy",
    "pip/pip3:pip_install",
    "go:go_test",
    "golangci-lint:golangci_lint",
    "go:go_build",
    "phpunit/pest/artisan:phpunit",
    "rspec:rspec",
    "rubocop:rubocop",
    "flake8/pylint/oxlint:concise_lint",
    "pyright/basedpyright:pyright",
    "shellcheck:shellcheck",
    "stylelint:stylelint",
    "yamllint:yamllint",
    "markdownlint/markdownlint-cli2:markdownlint",
    "ty:ty",
    "cc/c++/gcc/g++/clang/clang++:compiler",
    "ansible-playbook:ansible",
    "rails:rails_test",
    "rake:rake",
    "bundle/deno/just/lerna/nox/nx/pdm/poetry/sphinx-build/tox:task_runner",
    "dotnet:dotnet_build",
    "dotnet:dotnet_test",
    "dotnet:dotnet_format",
    "docker:docker_ps",
    "docker:docker_images",
    "docker:docker_logs",
    "docker/docker-compose:docker_compose_up",
    "kubectl:kubectl_get_pods",
    "kubectl:kubectl_logs",
    "ls:ls",
    "find:find",
    "grep:grep",
    "diff:diff",
    "wc:wc",
    "cat/bat/batcat:cat_outline",
    "aws:aws",
    "psql:psql",
    "curl:curl",
];
pub const EXACT_OUTPUT_BYPASSES: &[&str] = &[
    "ambiguous_runner",
    "bat_output_shaping_exact",
    "cmake_special_mode_exact",
    "ctest_discovery_dashboard_exact",
    "docker_machine_exact",
    "expanded_output_shaping_exact",
    "file_reader_exact",
    "find_exact_output",
    "frontend_machine_exact",
    "git_alternate_format",
    "grep_output_shaping_exact",
    "helm_machine_mutation_exact",
    "lossless_or_raw",
    "ls_exact_output",
    "machine_output",
    "pip_query_or_machine_exact",
    "playwright_machine_custom_list_exact",
    "query",
    "tree_exact_output",
    "uv_query_or_machine_exact",
];
pub const STREAM_WATCH_POLICIES: &[&str] = &[
    "bat_forced_paging_inherit",
    "ctest_repeat_inherit",
    "docker_compose_up_stream",
    "docker_compose_logs_follow",
    "docker_logs_follow",
    "docker_run_inherit",
    "docker_stats_stream_inherit",
    "docker_container_stats_stream_inherit",
    "esbuild_watch_serve_inherit",
    "gh_run_watch",
    "jest_watch",
    "journalctl_follow",
    "kubectl_logs_follow",
    "legacy_stream_environment_opt_out",
    "live_stream_default",
    "playwright_interactive_inherit",
    "swift_program_inherit",
    "tail_follow",
    "tsc_watch",
    "turbo_persistent_inherit",
    "unsupported_watch_inherit",
    "vite_lifecycle_inherit",
    "vitest_watch",
];

// Coarse command ownership for argv-aware stream filters. Commands can belong
// to more than one family; the process registry preserves the dispatch order.
pub(crate) const GIT_FILTER_COMMANDS: &[&[u8]] = &[b"git", b"gt"];
pub(crate) const TEST_TOOLS_FILTER_COMMANDS: &[&[u8]] = &[
    b"pytest",
    b"jest",
    b"vitest",
    b"mocha",
    b"ctest",
    b"playwright",
    b"tsc",
    b"vue-tsc",
    b"svelte-check",
    b"astro",
    b"cargo",
    b"go",
    b"phpunit",
    b"phpstan",
    b"pest",
    b"artisan",
    b"composer",
    b"rails",
    b"rspec",
    b"dotnet",
    b"node",
    b"npm",
    b"pnpm",
    b"yarn",
    b"bun",
    b"turbo",
    b"unittest",
];
pub(crate) const LISTING_FILTER_COMMANDS: &[&[u8]] = &[
    b"find", b"tree", b"ls", b"du", b"wc", b"env", b"rg", b"grep", b"bat", b"batcat", b"diff",
    b"head", b"tail",
];
pub(crate) const BUILD_FILTER_COMMANDS: &[&[u8]] = &[
    b"make",
    b"ninja",
    b"just",
    b"nox",
    b"tox",
    b"bundle",
    b"deno",
    b"sphinx-build",
    b"lerna",
    b"nx",
    b"pdm",
    b"cargo",
    b"go",
    b"zig",
    b"npm",
    b"pnpm",
    b"yarn",
    b"bun",
    b"webpack",
    b"vite",
    b"esbuild",
    b"cmake",
    b"docker",
    b"docker-compose",
    b"turbo",
    b"next",
    b"dotnet",
    b"prisma",
    b"rake",
    b"gradle",
    b"gradlew",
    b"mvn",
    b"mvnw",
    b"swift",
    b"xcodebuild",
    b"uv",
    b"uvx",
    b"poetry",
    b"npx",
    b"bunx",
];
pub(crate) const PACKAGE_FILTER_COMMANDS: &[&[u8]] = &[
    b"npm",
    b"pnpm",
    b"yarn",
    b"bun",
    b"composer",
    b"pip",
    b"pip3",
    b"uv",
    b"uvx",
];
pub(crate) const INFRA_FILTER_COMMANDS: &[&[u8]] = &[
    b"curl",
    b"docker",
    b"docker-compose",
    b"kubectl",
    b"helm",
    b"gh",
    b"acli",
];
pub(crate) const DATA_FILTER_COMMANDS: &[&[u8]] = &[
    b"aws",
    b"jq",
    b"pup",
    b"acli",
    b"gh",
    b"sqlite3",
    b"cat",
    b"docker",
    b"docker-compose",
    b"kubectl",
    b"ps",
    b"df",
    b"psql",
    b"systemctl",
    b"lsof",
    b"npm",
    b"pnpm",
    b"yarn",
    b"brew",
    b"bun",
    b"bat",
    b"batcat",
];
pub(crate) const DIAGNOSTICS_FILTER_COMMANDS: &[&[u8]] = &[
    b"mypy",
    b"ruff",
    b"golangci-lint",
    b"rubocop",
    b"flake8",
    b"pylint",
    b"pyright",
    b"basedpyright",
    b"oxlint",
    b"shellcheck",
    b"stylelint",
    b"ansible-playbook",
    b"c++",
    b"cc",
    b"clang",
    b"clang++",
    b"g++",
    b"gcc",
    b"markdownlint",
    b"markdownlint-cli2",
    b"ty",
    b"yamllint",
    b"eslint",
    b"biome",
    b"pre-commit",
    b"prek",
    b"prettier",
    b"terraform",
    b"tofu",
];
#[expect(dead_code, reason = "consumed by scripts/audit_catalog.py")]
pub(crate) const FILTER_FAMILY_EXEMPTIONS: &[&[u8]] = &[b"bash", b"sh", b"zsh", b"env"];

pub fn command_basename(command: &OsStr) -> Option<&OsStr> {
    Path::new(command).file_name()
}

pub(crate) fn command_basename_bytes(command: &[u8]) -> &[u8] {
    command
        .iter()
        .rposition(|byte| matches!(byte, b'/' | b'\\'))
        .map_or(command, |separator| &command[separator + 1..])
}

/// The entries of a list written as one space-separated byte string, which
/// takes a fraction of the space a slice of slices does in the binary.
pub(crate) fn words(list: &[u8]) -> impl Iterator<Item = &[u8]> {
    list.split(crate::filters::is_space)
        .filter(|word| !word.is_empty())
}

#[inline(never)]
pub(crate) fn is_word(list: &[u8], word: &[u8]) -> bool {
    words(list).any(|entry| entry == word)
}

/// Joins one of the lists above into a single string while compiling, so the
/// binary holds neither a pointer nor a length per entry. `$bytes` reads an
/// entry as bytes.
macro_rules! joined {
    ($list:path, $bytes:path, $separator:literal) => {{
        const LENGTH: usize = {
            let (mut entry, mut length) = (0, 0);
            while entry < $list.len() {
                length += $bytes($list[entry]).len() + 1;
                entry += 1;
            }
            length - 1
        };
        const JOINED: [u8; LENGTH] = {
            let mut joined = [$separator; LENGTH];
            let (mut entry, mut at) = (0, 0);
            while entry < $list.len() {
                let bytes = $bytes($list[entry]);
                let mut index = 0;
                while index < bytes.len() {
                    joined[at] = bytes[index];
                    index += 1;
                    at += 1;
                }
                entry += 1;
                at += 1;
            }
            joined
        };
        &JOINED
    }};
}

/// A public list as `--filters` output prints it: its entries separated by `|`.
macro_rules! piped {
    ($list:path) => {
        const {
            match std::str::from_utf8(crate::catalog::joined!($list, str::as_bytes, b'|')) {
                Ok(text) => text,
                Err(_) => panic!("catalog entries are UTF-8"),
            }
        }
    };
}
pub(crate) use {joined, piped};

pub(crate) const fn as_is(bytes: &[u8]) -> &[u8] {
    bytes
}

/// Whether the basename of `argv[0]` is one of a `*_FILTER_COMMANDS` list.
macro_rules! family_handles {
    ($argv:expr, $commands:path) => {
        crate::catalog::filter_family_handles(
            $argv,
            crate::catalog::joined!($commands, crate::catalog::as_is, b' '),
        )
    };
}
pub(crate) use family_handles;

pub(crate) fn filter_family_handles(argv: &[&[u8]], commands: &[u8]) -> bool {
    argv.first()
        .is_some_and(|command| is_word(commands, command_basename_bytes(command)))
}

pub fn should_auto_wrap(command: &OsStr) -> bool {
    let Some(basename) = command_basename(command) else {
        return false;
    };
    piped!(AUTO_WRAP_COMMANDS)
        .split('|')
        .any(|candidate| basename == OsStr::new(candidate))
}
