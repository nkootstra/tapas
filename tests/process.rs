#![cfg(unix)]

use std::ffi::OsString;
use std::io::Write;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::time::{Duration, Instant};

use tapas::process::invocation::{
    PassthroughReason, StreamDecision, classify, classify_stream, requests_exact_output,
};
use tapas::process::{RunOptions, run};

mod common;

struct FakeCommand {
    directory: PathBuf,
    path: PathBuf,
}

impl FakeCommand {
    fn new(name: &str, script: &[u8]) -> Self {
        let directory = common::unique_temp_dir(&std::env::temp_dir(), "tapas-process-test");
        let path = directory.join(name);
        let staging_path = directory.join(format!(".{name}.pending"));
        std::fs::write(&staging_path, script).expect("write staged fake command");
        let mut permissions = std::fs::metadata(&staging_path)
            .expect("read fake command metadata")
            .permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&staging_path, permissions)
            .expect("make staged fake command executable");
        std::fs::rename(&staging_path, &path).expect("publish fake command atomically");
        Self { directory, path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for FakeCommand {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.directory).expect("remove fake command directory");
    }
}

#[test]
fn fake_commands_are_executable_immediately_after_atomic_publication() {
    for _ in 0..32 {
        let command = FakeCommand::new("fixture", b"#!/bin/sh\nprintf ready\n");
        let output = execute_with_text_busy_retry(command.path());
        assert!(output.status.success());
        assert_eq!(output.stdout, b"ready");
    }
}

/// Executes a freshly published file, retrying the kernel's transient
/// `ETXTBSY` ("text file busy") state the same way the process boundary does.
fn execute_with_text_busy_retry(path: &Path) -> Output {
    for _ in 0..50 {
        match Command::new(path).output() {
            Err(error) if error.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(Duration::from_millis(2));
            }
            result => return result.expect("execute newly published fake command"),
        }
    }
    Command::new(path)
        .output()
        .expect("execute newly published fake command")
}

#[test]
fn transient_text_busy_errors_are_retried_at_the_process_boundary() {
    let command = FakeCommand::new("fixture", b"#!/bin/sh\nprintf ready\n");
    let writer = std::fs::OpenOptions::new()
        .write(true)
        .open(command.path())
        .expect("hold fake command open for writing");
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(25));
        drop(writer);
    });
    let args = [command.path().as_os_str().to_owned()];
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();

    let report = run(&args, &mut stdout, &mut stderr, RunOptions::default())
        .expect("retry transient text-busy spawn");
    release.join().expect("release fake command writer");

    assert_eq!(report.exit_code, 0);
    assert_eq!(stdout, b"ready");
    assert!(stderr.is_empty());
}

fn tapas(args: &[&str], stdin: &[u8], env: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tapas"));
    command
        .args(args)
        .env_remove("TAPAS_LOSSLESS")
        .env_remove("TAPAS_STREAM")
        .env_remove("TAPAS_RAW")
        .env_remove("TAPAS_CAT_OUTLINE")
        .envs(env.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().expect("spawn tapas");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(stdin)
        .expect("write tapas stdin");
    child.wait_with_output().expect("wait for tapas")
}

fn wait_for_file(path: &Path) -> String {
    let started = Instant::now();
    loop {
        if let Ok(contents) = std::fs::read_to_string(path)
            && !contents.is_empty()
        {
            return contents;
        }
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "timed out waiting for {}",
            path.display()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_for_child(child: &mut Child) -> ExitStatus {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().expect("poll child status") {
            return status;
        }
        if started.elapsed() >= Duration::from_secs(5) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("timed out waiting for child");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn child_arguments_and_stdin_are_forwarded_without_shell_parsing() {
    let literal = tapas(
        &["/usr/bin/printf", "%s\n", "$(not-executed)", "*.rs"],
        b"",
        &[],
    );
    assert!(literal.status.success());
    assert_eq!(literal.stdout, b"$(not-executed)\n*.rs\n");
    assert!(literal.stderr.is_empty());

    let piped = tapas(&["/bin/cat"], b"alpha\0beta\xff\n", &[]);
    assert!(piped.status.success());
    assert_eq!(piped.stdout, b"alpha\0beta\xff\n");
    assert!(piped.stderr.is_empty());
}

#[test]
fn stdout_stderr_and_nonzero_exit_status_remain_separate() {
    let output = tapas(
        &[
            "/bin/sh",
            "-c",
            "printf 'child-out\\n'; printf 'child-err\\n' >&2; exit 42",
        ],
        b"",
        &[],
    );

    assert_eq!(output.status.code(), Some(42));
    assert_eq!(output.stdout, b"child-out\n");
    assert_eq!(output.stderr, b"child-err\n");
}

#[test]
fn child_signal_uses_shell_compatible_exit_status_in_buffered_and_raw_modes() {
    for (prefix, expected_stdout) in [
        (
            &[][..],
            b"(tapas: sh exited 143 with no output)\n".as_slice(),
        ),
        (&["--raw", "--"][..], b"".as_slice()),
    ] {
        let mut args = prefix.to_vec();
        args.extend(["/bin/sh", "-c", "kill -TERM $$"]);
        let output = tapas(&args, b"", &[]);

        assert_eq!(output.status.code(), Some(143));
        assert_eq!(output.stdout, expected_stdout);
        assert!(output.stderr.is_empty());
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn child_can_handle_termination_before_a_blocked_write_returns() {
    struct WaitingWriter(PathBuf);
    impl Write for WaitingWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            // SAFETY: raise targets this thread during the child's live output
            // callback, while run owns the process-wide signal handlers.
            assert_eq!(unsafe { libc::raise(libc::SIGTERM) }, 0);
            let start = Instant::now();
            while !self.0.exists() {
                if start.elapsed() >= Duration::from_secs(3) {
                    return Err(std::io::ErrorKind::TimedOut.into());
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let child = FakeCommand::new(
        "producer",
        b"#!/bin/sh\ntrap ': > \"$1\"; exit 42' TERM\nprintf x\nwhile :; do sleep 0.05; done\n",
    );
    let marker = child.directory.join("stopped");
    let report = run(
        &[child.path().into(), marker.clone().into()],
        &mut WaitingWriter(marker),
        &mut Vec::new(),
        RunOptions {
            raw: true,
            explain: false,
        },
    )
    .expect("the child must see SIGTERM before the writer unblocks");
    assert_eq!(report.exit_code, 42);
}

#[test]
fn wrapper_forwards_termination_signals_and_maps_the_child_signal_status() {
    let command = FakeCommand::new(
        "signal-child",
        b"#!/bin/sh\nprintf '%s' \"$$\" > \"$1\"\nexec /bin/sleep 30\n",
    );
    let program = command.path().to_str().expect("UTF-8 fake command path");

    for (name, signal) in [
        ("int", libc::SIGINT),
        ("term", libc::SIGTERM),
        ("hup", libc::SIGHUP),
        ("quit", libc::SIGQUIT),
    ] {
        let pid_path = command.directory.join(format!("{name}.pid"));
        let mut tapas = Command::new(env!("CARGO_BIN_EXE_tapas"))
            .args(["--raw", "--", program])
            .arg(&pid_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn tapas");
        let child_pid: libc::pid_t = wait_for_file(&pid_path).parse().expect("parse child pid");

        // SAFETY: tapas.id() names the live wrapper process synchronized above.
        assert_eq!(unsafe { libc::kill(tapas.id() as libc::pid_t, signal) }, 0);
        let status = wait_for_child(&mut tapas);
        let expected = 128 + signal;
        if status.code() != Some(expected) {
            // The pre-fix wrapper dies without forwarding and leaves this child alive.
            // SAFETY: child_pid was written by that child immediately before exec.
            let _ = unsafe { libc::kill(child_pid, libc::SIGKILL) };
        }
        assert_eq!(status.code(), Some(expected), "signal {name}");
    }
}

#[test]
fn wrapper_forwards_signals_to_the_dedicated_child_process_group() {
    let descendant = FakeCommand::new(
        "signal-descendant",
        b"#!/bin/sh\ntrap 'printf received > \"$2\"; exit 0' TERM\nprintf '%s' \"$$\" > \"$1\"\nwhile :; do sleep 30; done\n",
    );
    let leader = FakeCommand::new(
        "signal-group",
        b"#!/bin/sh\n\"$1\" \"$2\" \"$3\" &\nwhile [ ! -s \"$2\" ]; do sleep 0.01; done\nprintf '%s' \"$$\" > \"$4\"\nwait\n",
    );
    let descendant_pid_path = leader.directory.join("descendant.pid");
    let receipt_path = leader.directory.join("received");
    let leader_pid_path = leader.directory.join("leader.pid");
    let mut tapas = Command::new(env!("CARGO_BIN_EXE_tapas"))
        .arg(leader.path())
        .arg(descendant.path())
        .arg(&descendant_pid_path)
        .arg(&receipt_path)
        .arg(&leader_pid_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn tapas");
    let descendant_pid: libc::pid_t = wait_for_file(&descendant_pid_path)
        .parse()
        .expect("parse descendant pid");
    let leader_pid: libc::pid_t = wait_for_file(&leader_pid_path)
        .parse()
        .expect("parse leader pid");

    // SAFETY: both PIDs name live children synchronized by their marker files.
    assert_eq!(unsafe { libc::getpgid(leader_pid) }, leader_pid);
    // SAFETY: descendant_pid names the live descendant synchronized above.
    assert_eq!(unsafe { libc::getpgid(descendant_pid) }, leader_pid);

    let started = Instant::now();
    // SAFETY: tapas.id() names the live wrapper process synchronized above.
    assert_eq!(
        unsafe { libc::kill(tapas.id() as libc::pid_t, libc::SIGTERM) },
        0
    );
    let status = wait_for_child(&mut tapas);
    // The descendant can still be writing when the wrapper has exited.
    let mut received = String::new();
    while received.is_empty() && started.elapsed() < Duration::from_secs(2) {
        received = std::fs::read_to_string(&receipt_path).unwrap_or_default();
        std::thread::sleep(Duration::from_millis(10));
    }
    if status.code() != Some(128 + libc::SIGTERM) || received != "received" {
        // SAFETY: on failure, stop the synchronized descendant so the test cannot leak it.
        let _ = unsafe { libc::kill(descendant_pid, libc::SIGKILL) };
    }

    assert_eq!(status.code(), Some(128 + libc::SIGTERM));
    assert_eq!(received, "received");
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn a_stopped_child_is_not_treated_as_terminal() {
    let output = tapas(
        &[
            "/bin/sh",
            "-c",
            "(sleep 0.1; kill -CONT $$) & kill -STOP $$; printf 'resumed\\n'",
        ],
        b"",
        &[],
    );

    assert!(output.status.success());
    assert_eq!(output.stdout, b"resumed\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn stdout_and_large_stderr_are_drained_concurrently() {
    let output = tapas(
        &[
            "/bin/sh",
            "-c",
            "i=0; while [ $i -lt 3000 ]; do printf 'xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx\\n' >&2; i=$((i + 1)); done; printf 'ok\\n'",
        ],
        b"",
        &[],
    );

    assert!(output.status.success());
    assert_eq!(output.stdout, b"ok\n");
    assert!(output.stderr.len() > 200 * 1024);
}

#[test]
fn descendant_held_pipes_stop_after_the_grace_period() {
    let started = Instant::now();
    let output = tapas(
        &[
            "/bin/sh",
            "-c",
            "(sleep 5) & printf 'direct output\\n'; exit 23",
        ],
        b"",
        &[],
    );
    let elapsed = started.elapsed();

    assert_eq!(output.status.code(), Some(23));
    assert_eq!(output.stdout, b"direct output\n");
    assert!(
        elapsed >= Duration::from_millis(400),
        "elapsed: {elapsed:?}"
    );
    assert!(elapsed < Duration::from_secs(3), "elapsed: {elapsed:?}");
    assert_eq!(
        output.stderr,
        b"(tapas: output incomplete; descendants kept stdout/stderr open after child exit)\n"
    );
}

#[test]
fn capture_overflow_falls_open_byte_exactly_and_preserves_status() {
    let output = tapas(
        &[
            "/bin/sh",
            "-c",
            "dd if=/dev/zero bs=1048576 count=17 2>/dev/null; exit 23",
        ],
        b"",
        &[],
    );

    assert_eq!(output.status.code(), Some(23));
    assert_eq!(output.stdout.len(), 17 * 1024 * 1024);
    assert!(output.stdout.iter().all(|byte| *byte == 0));
    assert!(output.stderr.is_empty());
}

#[test]
fn lossless_and_raw_modes_preserve_bytes_and_do_not_add_empty_hints() {
    let noisy = "same    line\n".repeat(400).into_bytes();
    let lossless = tapas(&["/bin/cat"], &noisy, &[("TAPAS_LOSSLESS", "1")]);
    assert!(lossless.status.success());
    assert_eq!(lossless.stdout, noisy);

    let raw = tapas(&["--raw", "--", "/bin/cat"], &noisy, &[]);
    assert!(raw.status.success());
    assert_eq!(raw.stdout, noisy);

    let empty = tapas(&["--raw", "/bin/sh", "-c", "true"], b"", &[]);
    assert!(empty.status.success());
    assert!(empty.stdout.is_empty());
    assert!(empty.stderr.is_empty());
}

#[test]
fn intentional_passthrough_is_not_reported_as_capture_overflow() {
    let args = ["/usr/bin/printf", "raw\\n"]
        .into_iter()
        .map(OsString::from)
        .collect::<Vec<_>>();
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let report = run(
        &args,
        &mut stdout,
        &mut stderr,
        RunOptions {
            raw: true,
            explain: false,
        },
    )
    .expect("run raw child");

    assert_eq!(stdout, b"raw\n");
    assert!(stderr.is_empty());
    assert!(!report.capture_overflowed);
    assert!(report.capture_complete);
}

#[test]
fn buffered_empty_commands_emit_exit_aware_tapas_hints() {
    let success = tapas(&["/bin/sh", "-c", "true"], b"", &[]);
    assert!(success.status.success());
    assert_eq!(success.stdout, b"(tapas: sh exited 0 with no output)\n");

    let failure = tapas(&["/bin/sh", "-c", "exit 7"], b"", &[]);
    assert_eq!(failure.status.code(), Some(7));
    assert_eq!(failure.stdout, b"(tapas: sh exited 7 with no output)\n");
}

#[test]
fn transparent_runners_and_streaming_commands_are_classified_conservatively() {
    let args: Vec<OsString> = [
        "uv",
        "run",
        "--project",
        "repo",
        "--offline",
        "--",
        "pytest",
        "-q",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    let invocation = classify(&args);
    assert_eq!(invocation.logical_argv, &args[6..]);
    assert_eq!(invocation.passthrough_reason, None);

    let ambiguous: Vec<OsString> = ["npx", "--future", "pytest"]
        .into_iter()
        .map(OsString::from)
        .collect();
    assert_eq!(
        classify(&ambiguous).passthrough_reason,
        Some(PassthroughReason::AmbiguousRunner)
    );

    let bunx: Vec<OsString> = ["bunx", "--no-install", "sample-cli", "usage"]
        .into_iter()
        .map(OsString::from)
        .collect();
    assert_eq!(classify(&bunx).logical_argv, &bunx[2..]);
    assert_eq!(classify(&bunx).passthrough_reason, None);

    let timeout: Vec<OsString> = "timeout -k 5 --signal=INT 1.5m cargo test"
        .split(' ')
        .map(OsString::from)
        .collect();
    assert_eq!(classify(&timeout).logical_argv, &timeout[5..]);

    let bunx_dev: Vec<OsString> = ["bunx", "--no-install", "sample-cli", "dev"]
        .into_iter()
        .map(OsString::from)
        .collect();
    assert_eq!(classify_stream(&bunx_dev), StreamDecision::Inherit);

    let docker: Vec<OsString> = ["docker", "logs", "--follow", "api"]
        .into_iter()
        .map(OsString::from)
        .collect();
    assert_eq!(classify_stream(&docker), StreamDecision::StreamFilter);

    let start: Vec<OsString> = ["docker", "start", "db"]
        .into_iter()
        .map(OsString::from)
        .collect();
    assert_eq!(classify_stream(&start), StreamDecision::Capture);
}

#[test]
fn transparent_runner_classification_supports_four_layers_and_fails_closed_after_that() {
    let four: Vec<OsString> = ["npx", "uvx", "bunx", "uv", "run", "pytest", "-q"]
        .into_iter()
        .map(OsString::from)
        .collect();
    let classified = classify(&four);
    assert_eq!(classified.logical_argv, &four[5..]);
    assert_eq!(classified.passthrough_reason, None);

    for exact in [
        &["npx", "--future", "vite", "dev"][..],
        &["timeout", "cargo", "test"][..],
        &["npx", "uvx", "bunx", "uv", "run", "npx", "pytest"][..],
    ] {
        let exact = exact.iter().map(OsString::from).collect::<Vec<OsString>>();
        let classified = classify(&exact);
        assert_eq!(classified.logical_argv, exact.as_slice());
        assert_eq!(
            classified.passthrough_reason,
            Some(PassthroughReason::AmbiguousRunner)
        );
    }
}

#[test]
fn commands_that_start_a_tool_run_the_tool_they_name() {
    for (line, logical) in [
        ("bundle exec rspec -fd", 2),
        ("bundle exec --keep-file-descriptors rubocop", 3),
        ("php vendor/bin/phpunit --filter Foo", 1),
        ("php vendor/bin/pest --parallel", 1),
        ("php vendor/bin/phpstan analyse", 1),
        ("php artisan test --filter Foo", 1),
        ("php -d memory_limit=-1 vendor/bin/phpunit", 3),
        ("coverage run --source=app -m pytest -q", 4),
        ("nyc --reporter text mocha", 3),
        ("c8 vitest run", 1),
        ("pdm run pytest", 2),
        ("hatch run ruff check", 2),
        ("pipenv run pytest", 2),
        ("conda run -n api pytest", 4),
        ("corepack pnpm test", 1),
        ("xvfb-run -a playwright test", 2),
        ("mise exec node@22 -- vitest run", 4),
        ("nix develop .#ci -c cargo test", 4),
        ("docker exec -w /app -e CI=1 api pytest", 7),
        ("docker compose -f dev.yml exec -T api python -m pytest", 9),
        ("docker-compose run --rm api npm test", 4),
        ("docker run --rm -v .:/app node:22 npm test", 6),
        ("kubectl -n dev exec deploy/api -c web -- pytest", 8),
        // Other subcommands and scripts are not runners.
        ("pdm install", 0),
        ("coverage report", 0),
        ("bundle install", 0),
        ("php -l phpunit", 0),
        ("php artisan migrate", 0),
        ("corepack enable", 0),
        // A terminal, an unknown program or an option that changes the program.
        ("docker exec -it api psql", 0),
        ("kubectl exec -it api -- psql", 0),
        ("docker run --rm api serve", 0),
        ("docker run --entrypoint npm node:22 test", 0),
        // A server or a program that asks questions.
        ("docker run -p80:80 api make serve", 0),
        ("docker run -i node:22 npm init", 0),
    ] {
        let argv: Vec<OsString> = line.split(' ').map(OsString::from).collect();
        let classified = classify(&argv);
        assert_eq!(classified.logical_argv, &argv[logical..], "{line}");
        assert_eq!(classified.passthrough_reason, None, "{line}");
    }
}

#[test]
fn pnpm_is_only_unwrapped_when_exec_is_the_subcommand() {
    for direct in [
        &["pnpm", "--version"][..],
        &["pnpm", "--filter", "app", "test"][..],
        &["pnpm", "--filter", "exec", "test"][..],
        &["pnpm", "--", "exec", "vite"][..],
        &["pnpm", "--future", "--", "exec", "vite"][..],
    ] {
        let direct = direct.iter().map(OsString::from).collect::<Vec<_>>();
        let classified = classify(&direct);
        assert_eq!(classified.logical_argv, direct.as_slice());
        assert_ne!(
            classified.passthrough_reason,
            Some(PassthroughReason::AmbiguousRunner)
        );
    }

    let exec = ["pnpm", "--filter", "app", "exec", "vite", "dev"]
        .into_iter()
        .map(OsString::from)
        .collect::<Vec<_>>();
    assert_eq!(classify(&exec).logical_argv, &exec[4..]);

    for malformed in [
        &["pnpm", "exec", "--future", "vite"][..],
        &["pnpm", "--future", "exec", "vite"][..],
    ] {
        let malformed = malformed.iter().map(OsString::from).collect::<Vec<_>>();
        assert_eq!(
            classify(&malformed).passthrough_reason,
            Some(PassthroughReason::AmbiguousRunner)
        );
    }
}

#[test]
fn lifecycle_policies_inherit_interactive_and_unbounded_commands() {
    for args in [
        &["vite"][..],
        &["vite", "dev"][..],
        &["vite", "serve"][..],
        &["vite", "preview"][..],
        &["vite", "--host", "0.0.0.0"][..],
        &["vite", "--config", "vite.config.ts", "preview"][..],
        &["vite", "build", "--watch"][..],
        &["vite", "--config", "vite.config.ts", "build", "--watch"][..],
        &["vite", "build", "--watch=true"][..],
        &["esbuild", "app.ts", "--watch"][..],
        &["esbuild", "app.ts", "--watch=forever"][..],
        &["esbuild", "app.ts", "--serve"][..],
        &["esbuild", "app.ts", "--serve=127.0.0.1:8000"][..],
        &["playwright", "test", "--ui"][..],
        &["playwright", "test", "--ui=true"][..],
        &["playwright", "test", "--debug"][..],
        &["playwright", "test", "--headed"][..],
        &["playwright", "show-report"][..],
        &["playwright", "show-trace", "trace.zip"][..],
        &["playwright", "codegen", "example.com"][..],
        &["docker", "run", "alpine"][..],
        &["docker", "compose", "--future", "value", "up"][..],
        &["docker", "compose", "up", "--watch"][..],
        &["docker", "compose", "up", "--menu"][..],
        &["docker", "compose", "up", "--menu=true"][..],
        &["docker", "stats"][..],
        &["docker", "stats", "--", "--no-stream"][..],
        &["docker", "container", "stats", "--no-stream=f"][..],
        &["docker", "container", "stats"][..],
        &["docker", "container", "stats", "--no-stream=false"][..],
        &["docker", "container", "stats", "--", "--no-stream"][..],
        &["docker", "stats", "--no-stream=false"][..],
        &["docker", "stats", "--no-stream", "false"][..],
        &["bat", "--paging=always", "README.md"][..],
        &["batcat", "--paging", "always", "README.md"][..],
        &["ctest", "--repeat=until-fail:3"][..],
        &["ctest", "--repeat", "until-fail:3"][..],
        &["swift"][..],
        &["swift", "run", "server"][..],
        &["swift", "script.swift"][..],
        &["turbo", "dev"][..],
        &["turbo", "run", "lint", "web#dev"][..],
        &["turbo", "watch", "build"][..],
    ] {
        let args = args.iter().map(OsString::from).collect::<Vec<_>>();
        assert_eq!(classify_stream(&args), StreamDecision::Inherit, "{args:?}");
    }

    for args in [
        &["vite", "build"][..],
        &["vite", "--config", "vite.config.ts", "build"][..],
        &["esbuild", "app.ts", "--outfile=app.js"][..],
        &["playwright", "test"][..],
        &["docker", "compose", "up", "-d"][..],
        &["docker", "compose", "-f", "compose.yml", "up", "-d"][..],
        &["docker", "compose", "-f", "compose.yml", "ps"][..],
        &["docker", "compose", "up", "--detach"][..],
        &["docker", "compose", "up", "--detach=true"][..],
        &["docker", "compose", "up", "--wait"][..],
        &["docker", "compose", "up", "--no-start"][..],
        &["docker", "stats", "--no-stream"][..],
        &["docker", "container", "stats", "--no-stream", "--all"][..],
        &["docker", "stats", "--no-stream=true"][..],
        &["bat", "--paging=auto", "README.md"][..],
        &["ctest", "--output-on-failure"][..],
        &["swift", "build"][..],
        &["swift", "test", "--filter", "A"][..],
        &["turbo", "run", "build", "--filter=web", "--", "dev"][..],
        &["xcodebuild", "test", "-scheme", "App"][..],
    ] {
        let args = args.iter().map(OsString::from).collect::<Vec<_>>();
        assert_eq!(classify_stream(&args), StreamDecision::Capture, "{args:?}");
    }

    for args in [
        &["docker", "compose", "up"][..],
        &["docker", "compose", "-f", "compose.yml", "up"][..],
        &["docker", "compose", "up", "--detach=false"][..],
        &["docker", "compose", "up", "--detach", "false"][..],
        &["docker", "compose", "up", "--watch=false"][..],
        &["docker", "compose", "up", "--menu=false"][..],
        &["docker-compose", "up"][..],
    ] {
        let args = args.iter().map(OsString::from).collect::<Vec<_>>();
        assert_eq!(
            classify_stream(&args),
            StreamDecision::StreamFilter,
            "{args:?}"
        );
    }

    for args in [
        &[
            "docker",
            "compose",
            "-f",
            "compose.yml",
            "logs",
            "-f",
            "api",
        ][..],
        &["docker", "compose", "-p", "demo", "logs", "-f"][..],
        &["docker", "compose", "--profile", "logs", "logs", "-f"][..],
        &["docker-compose", "-f", "compose.yml", "logs", "-f"][..],
        &["kubectl", "-n", "default", "logs", "-f", "pod"][..],
        &["kubectl", "--context", "logs", "logs", "-f", "pod"][..],
        &["kubectl", "--", "logs", "-f", "pod"][..],
    ] {
        let args = args.iter().map(OsString::from).collect::<Vec<_>>();
        assert_eq!(
            classify_stream(&args),
            StreamDecision::StreamFilter,
            "{args:?}"
        );
    }

    for args in [
        &["docker", "compose", "-f", "compose.yml", "logs", "api"][..],
        &["kubectl", "-n", "default", "logs", "pod"][..],
        &["kubectl", "--context", "logs", "get", "pods", "-f"][..],
    ] {
        let args = args.iter().map(OsString::from).collect::<Vec<_>>();
        assert_eq!(classify_stream(&args), StreamDecision::Capture, "{args:?}");
    }

    let ambiguous = ["kubectl", "--future", "value", "logs", "-f", "pod"]
        .into_iter()
        .map(OsString::from)
        .collect::<Vec<_>>();
    assert_eq!(
        classify_stream(&ambiguous),
        StreamDecision::Inherit,
        "{ambiguous:?}"
    );

    let nested = ["npx", "vite", "dev"]
        .into_iter()
        .map(OsString::from)
        .collect::<Vec<_>>();
    assert_eq!(
        classify_stream(classify(&nested).logical_argv),
        StreamDecision::Inherit
    );
}

#[test]
fn recognized_non_tty_streaming_compacts_by_default_with_a_legacy_opt_out() {
    let command = FakeCommand::new(
        "docker",
        b"#!/bin/sh\nprintf '2026-08-01 10:00:00 INFO ready\\n2026-08-01 10:00:01 INFO ready\\n'\nprintf '2026-08-01 10:00:00 WARN retry\\n2026-08-01 10:00:01 WARN retry\\n' >&2\nexit 42\n",
    );
    let program = command.path().to_str().expect("UTF-8 fake command path");
    let filtered = tapas(&[program, "logs", "-f", "api"], b"", &[]);
    assert_eq!(filtered.status.code(), Some(42));
    assert_eq!(
        filtered.stdout,
        "2026-08-01 10:00:00 INFO ready ×2 until 10:00:01\n".as_bytes()
    );
    assert_eq!(
        filtered.stderr,
        "2026-08-01 10:00:00 WARN retry ×2 until 10:00:01\n".as_bytes()
    );

    for legacy_value in ["1", "anything"] {
        let legacy = tapas(
            &[program, "logs", "-f", "api"],
            b"",
            &[("TAPAS_STREAM", legacy_value)],
        );
        assert_eq!(legacy.status.code(), Some(42));
        assert_eq!(legacy.stdout, filtered.stdout);
        assert_eq!(legacy.stderr, filtered.stderr);
    }

    let expected_stdout = b"2026-08-01 10:00:00 INFO ready\n2026-08-01 10:00:01 INFO ready\n";
    let expected_stderr = b"2026-08-01 10:00:00 WARN retry\n2026-08-01 10:00:01 WARN retry\n";
    for (prefix, env) in [
        (&["--raw", "--"][..], &[][..]),
        (&[][..], &[("TAPAS_LOSSLESS", "1")][..]),
        (&[][..], &[("TAPAS_STREAM", "0")][..]),
        (&[][..], &[("TAPAS_STREAM", "false")][..]),
    ] {
        let mut args = prefix.to_vec();
        args.extend([program, "logs", "-f", "api"]);
        let raw = tapas(&args, b"", env);
        assert_eq!(raw.status.code(), Some(42));
        assert_eq!(raw.stdout, expected_stdout);
        assert_eq!(raw.stderr, expected_stderr);
    }
}

#[test]
fn compose_up_streams_state_and_deduplicates_prefixed_logs_per_side() {
    let command = FakeCommand::new(
        "docker",
        b"#!/bin/sh\nprintf 'Attaching to api-1\napi-1 | 2026-08-01 10:00:00 INFO ready\napi-1 | 2026-08-01 10:00:01 INFO ready\n'\nprintf '[+] Running 1/1\n Container demo-api-1 Started\n\\033[31mcustom compose extension\\033[0m  \napi-1 | stderr detail\n' >&2\nexit 23\n",
    );
    let program = command.path().to_str().expect("UTF-8 fake command path");
    let output = tapas(&[program, "compose", "up"], b"", &[]);

    assert_eq!(output.status.code(), Some(23));
    assert_eq!(
        output.stdout,
        "Attaching to api-1\napi-1| 2026-08-01 10:00:00 INFO ready ×2 until 10:00:01\n".as_bytes()
    );
    assert_eq!(
        output.stderr,
        b"[+] Running 1/1\n Container demo-api-1 Started\n\x1b[31mcustom compose extension\x1b[0m  \napi-1 | stderr detail\n"
    );
}

#[test]
fn exact_output_routes_bypass_live_filters_and_empty_output_hints() {
    let tail = FakeCommand::new(
        "tail",
        b"#!/bin/sh\nprintf '2026-08-01 10:00:00 INFO ready\n2026-08-01 10:00:01 INFO ready\n'\n",
    );
    let tail_program = tail.path().to_str().expect("UTF-8 fake command path");
    let live = tapas(&[tail_program, "-f", "-n", "20", "app.log"], b"", &[]);
    assert!(live.status.success());
    assert_eq!(
        live.stdout,
        b"2026-08-01 10:00:00 INFO ready\n2026-08-01 10:00:01 INFO ready\n"
    );

    let diff = FakeCommand::new("diff", b"#!/bin/sh\nexit 0\n");
    let diff_program = diff.path().to_str().expect("UTF-8 fake command path");
    let empty = tapas(&[diff_program, "--brief", "old", "new"], b"", &[]);
    assert!(empty.status.success());
    assert!(empty.stdout.is_empty());
    assert!(empty.stderr.is_empty());
}

#[test]
fn requested_live_log_metadata_is_preserved() {
    let command = FakeCommand::new(
        "docker",
        b"#!/bin/sh\nprintf '2026-08-01 10:00:00 label=blue INFO ready\n2026-08-01 10:00:01 label=blue INFO ready\n'\n",
    );
    let program = command.path().to_str().expect("UTF-8 fake command path");
    let output = tapas(
        &[
            program,
            "logs",
            "--follow",
            "--timestamps",
            "--details",
            "api",
        ],
        b"",
        &[],
    );

    assert!(output.status.success());
    assert_eq!(
        output.stdout,
        b"2026-08-01 10:00:00 label=blue INFO ready\n2026-08-01 10:00:01 label=blue INFO ready\n"
    );
}

#[test]
fn jest_watch_unknown_frame_before_recognized_output_fails_open_losslessly() {
    let jest = FakeCommand::new(
        "jest",
        b"#!/bin/sh\nprintf 'custom watch status\\n\\033[2J\\033[HTest Suites: 1 passed, 1 total\\nTests: 1 passed, 1 total\\n'\n",
    );
    let program = jest.path().to_str().expect("UTF-8 fake command path");
    let output = tapas(&[program, "--watch"], b"", &[]);

    assert!(output.status.success());
    assert_eq!(
        output.stdout,
        b"custom watch status\n\x1b[2J\x1b[HTest Suites: 1 passed, 1 total\nTests: 1 passed, 1 total\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn vitest_watch_unknown_frame_after_recognized_output_only_opens_its_stream_side() {
    let vitest = FakeCommand::new(
        "vitest",
        b"#!/bin/sh\nprintf 'Test Suites: 1 passed, 1 total\\nTests: 1 passed, 1 total\\n\\033[2J\\033[Hcustom watch status\\n\\033[2J\\033[HTest Suites: 1 passed, 1 total\\nTests: 1 passed, 1 total\\n'\nprintf 'Test Suites: 1 passed, 1 total\\nTests: 1 passed, 1 total\\n' >&2\n",
    );
    let program = vitest.path().to_str().expect("UTF-8 fake command path");
    let output = tapas(&[program, "--watch"], b"", &[]);

    assert!(output.status.success());
    assert_eq!(
        output.stdout,
        b"Tests: 1 passed, 1 total\n\x1b[2J\x1b[Hcustom watch status\n\x1b[2J\x1b[HTest Suites: 1 passed, 1 total\nTests: 1 passed, 1 total\n"
    );
    assert_eq!(output.stderr, b"Tests: 1 passed, 1 total\n");
}

#[test]
fn tsc_and_gh_live_workflows_use_the_default_process_stream_path() {
    let tsc = FakeCommand::new(
        "tsc",
        b"#!/bin/sh\nprintf 'src/app.ts:1:7 - error TS2322: bad type\n        ~\nFound 1 error. Watching for file changes.\n'\n",
    );
    let tsc_program = tsc.path().to_str().expect("UTF-8 fake command path");
    let tsc_output = tapas(&[tsc_program, "--watch"], b"", &[]);
    assert!(tsc_output.status.success());
    assert_eq!(
        tsc_output.stdout,
        b"src/app.ts:1:7 TS2322: bad type\n        ~\nFound 1 error. Watching for file changes.\n"
    );
    assert!(tsc_output.stderr.is_empty());

    let gh = FakeCommand::new(
        "gh",
        b"#!/bin/sh\nprintf 'Refreshing run status every 3 seconds. Press Ctrl+C to quit.\n\n* main CI \\302\\267 9\nTriggered via push about 1 minute ago\n\nJOBS\n* build (ID 123)\n  X checkout\n  * test\nRefreshing run status every 3 seconds. Press Ctrl+C to quit.\n\n* main CI \\302\\267 9\nTriggered via push about 1 minute ago\n\nJOBS\n* build (ID 123)\n  X checkout\n  * test\n\nANNOTATIONS\nX missing token\nRefreshing run status every 3 seconds. Press Ctrl+C to quit.\n\nX main CI \\302\\267 9\nTriggered via push about 1 minute ago\n\nJOBS\nX build in 2s (ID 123)\n  X checkout\n\nANNOTATIONS\nX missing token\n'\n",
    );
    let gh_program = gh.path().to_str().expect("UTF-8 fake command path");
    let gh_output = tapas(&[gh_program, "run", "watch"], b"", &[]);
    assert!(gh_output.status.success());
    assert_eq!(
        gh_output.stdout,
        "* main CI · 9\nTriggered via push about 1 minute ago\nbuild: running\nbuild: X checkout\nANNOTATIONS\nX missing token\nX main CI · 9\nbuild: running->failed\n"
            .as_bytes()
    );
    assert!(gh_output.stderr.is_empty());
}

#[test]
fn gh_run_watch_keeps_duplicate_job_names_distinct() {
    let gh = FakeCommand::new(
        "gh",
        b"#!/bin/sh\nprintf 'JOBS\nX build (ID 123)\nX build (ID 456)\n\nJOBS\n\\342\\234\\223 build in 2s (ID 123)\nX build (ID 456)\n\n'\n",
    );
    let program = gh.path().to_str().expect("UTF-8 fake command path");
    let output = tapas(&[program, "run", "watch"], b"", &[]);

    assert!(output.status.success());
    assert_eq!(
        output.stdout,
        b"build: failed\nbuild (ID 456): failed\nbuild: failed->passed\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn gh_run_watch_preserves_annotations_and_unknown_lines() {
    let annotations = FakeCommand::new(
        "gh",
        b"#!/bin/sh\nprintf 'JOBS\nX build (ID 123)\n\nANNOTATIONS\nX missing deploy token\n'\nexit 1\n",
    );
    let program = annotations
        .path()
        .to_str()
        .expect("UTF-8 fake command path");
    let output = tapas(&[program, "run", "watch"], b"", &[]);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        output.stdout,
        b"build: failed\nANNOTATIONS\nX missing deploy token\n"
    );
    assert!(output.stderr.is_empty());

    let unknown = FakeCommand::new(
        "gh",
        b"#!/bin/sh\nprintf 'JOBS\nX build (ID 123)\nUnexpected API error\n'\n",
    );
    let program = unknown.path().to_str().expect("UTF-8 fake command path");
    let output = tapas(&[program, "run", "watch"], b"", &[]);

    assert!(output.status.success());
    assert_eq!(output.stdout, b"build: failed\nUnexpected API error\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn streaming_preserves_signals_and_descendant_pipe_diagnostics() {
    let signaled = FakeCommand::new("docker", b"#!/bin/sh\nkill -TERM $$\n");
    let program = signaled.path().to_str().expect("UTF-8 fake command path");
    let output = tapas(&[program, "logs", "-f", "api"], b"", &[]);
    assert_eq!(output.status.code(), Some(143));
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());

    let retained = FakeCommand::new(
        "docker",
        b"#!/bin/sh\n(sleep 5) &\nprintf '2026-08-01 10:00:00 ready\\n'\n",
    );
    let program = retained.path().to_str().expect("UTF-8 fake command path");
    let started = Instant::now();
    let output = tapas(&[program, "logs", "-f", "api"], b"", &[]);
    assert!(started.elapsed() < Duration::from_secs(3));
    assert_eq!(output.stdout, b"2026-08-01 10:00:00 ready\n");
    assert_eq!(
        output.stderr,
        b"(tapas: output incomplete; descendants kept stdout/stderr open after child exit)\n"
    );
}

#[test]
fn query_machine_and_exact_output_contracts_bypass_filtering() {
    fn args(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    for values in [
        &["docker", "ps", "--help"][..],
        &["ruff", "rule", "E501"][..],
        &["tsc", "--showConfig"][..],
    ] {
        assert_eq!(
            classify(&args(values)).passthrough_reason,
            Some(PassthroughReason::Query),
            "{values:?}"
        );
    }
    assert_eq!(
        classify(&args(&["pytest", "--", "--version"])).passthrough_reason,
        None
    );
    assert_eq!(classify(&args(&["ps", "-h"])).passthrough_reason, None);

    for values in [
        &["rg", "--json", "needle"][..],
        &["kubectl", "get", "pods", "-ojson"][..],
        &["docker", "container", "inspect", "api"][..],
        &["aws", "sts", "get-caller-identity", "--query=x"][..],
        &["jq", "."][..],
        &["ps", "-opid,comm"][..],
        &["psql", "-At"][..],
        &["systemctl", "show", "nginx"][..],
    ] {
        assert_eq!(
            classify(&args(values)).passthrough_reason,
            Some(PassthroughReason::MachineOutput),
            "{values:?}"
        );
    }

    for values in [
        &["find", ".", "-print0"][..],
        &["ls", "-l"][..],
        &["tree", "--filelimit", "20"][..],
        &["git", "log", "--format=%H"][..],
    ] {
        assert!(requests_exact_output(&args(values)), "{values:?}");
    }
    for values in [
        &["find", ".", "-type", "f"][..],
        &["ls", "-a"][..],
        &["tree", "-L", "2"][..],
        &["git", "log"][..],
    ] {
        assert!(!requests_exact_output(&args(values)), "{values:?}");
    }
}

#[test]
fn ripgrep_machine_flags_in_short_bundles_bypass_filtering() {
    for flags in ["-il", "-ic", "-l0", "-i0", "-io", "-irtext"] {
        let argv = ["rg", "-n", flags, "event", "logs"].map(OsString::from);
        assert_eq!(
            classify(&argv).passthrough_reason,
            Some(PassthroughReason::MachineOutput),
            "{flags}"
        );
    }

    // The separator consumes -- as its value, so -il is still an option.
    let argv = ["rg", "--context-separator", "--", "-il", "event"].map(OsString::from);
    assert_eq!(
        classify(&argv).passthrough_reason,
        Some(PassthroughReason::MachineOutput)
    );

    for args in [
        &["-in", "event"][..],
        &["-iecolor"],
        &["-g*.log", "event"],
        &["-e", "-il"],
        &["--regexp", "-ic"],
        &["--", "-ic"],
    ] {
        let argv: Vec<_> = ["rg", "-n"]
            .iter()
            .chain(args)
            .map(OsString::from)
            .collect();
        assert_eq!(classify(&argv).passthrough_reason, None, "{args:?}");
    }
}

#[test]
fn invocation_policy_is_byte_safe_and_stops_option_scans_at_the_terminator() {
    let invalid = OsString::from_vec(vec![b'-', b'-', 0xff]);

    assert_eq!(
        classify(&[
            OsString::from("docker"),
            invalid.clone(),
            OsString::from("--help"),
        ])
        .passthrough_reason,
        Some(PassthroughReason::Query),
    );
    assert_eq!(
        classify(&[
            OsString::from("docker"),
            OsString::from("--"),
            OsString::from("--format=json"),
        ])
        .passthrough_reason,
        None,
    );
    assert!(!requests_exact_output(&[
        OsString::from("find"),
        OsString::from("--"),
        OsString::from("-print0"),
    ]));
    assert!(!requests_exact_output(&[
        OsString::from("git"),
        OsString::from("log"),
        OsString::from("--"),
        OsString::from("--format=%H"),
    ]));
}

#[test]
fn expanded_output_shaping_policies_remain_byte_exact() {
    fn exact(values: &[&str]) -> bool {
        requests_exact_output(&values.iter().map(OsString::from).collect::<Vec<_>>())
    }

    for values in [
        &["cargo", "test", "--message-format=json"] as &[&str],
        &["cargo", "metadata", "--json"],
        &[
            "cargo",
            "nextest",
            "run",
            "--message-format",
            "libtest-json",
        ],
        &["nextest", "run", "--message-format=libtest-json-plus"],
        &["go", "test", "-json", "./..."],
        &["jest", "--json"],
        &["jest", "--reporters", "jest-junit"],
        &["vitest", "--reporter=json", "--outputFile=results.json"],
        &["playwright", "test", "--reporter", "junit"],
        &["prisma", "migrate", "diff", "--script"],
        &[
            "prisma",
            "--schema",
            "db.prisma",
            "migrate",
            "diff",
            "--output=diff.sql",
        ],
        &["rspec", "--format", "json"],
        &["rubocop", "--format=json", "--out", "offenses.json"],
        &["rubocop", "-fs"],
        &["golangci-lint", "run", "--out-format", "json"],
        &["dotnet", "test", "--logger", "trx"],
        &["gt", "log", "--format=json"],
        &["grep", "--files-without-match", "pattern", "a", "b"],
        &["diff", "--side-by-side", "old", "new"],
        &["diff", "--unified=3", "old", "new"],
        &["ctest", "--output-junit=results.xml"],
        &["ctest", "-N"],
        &["head", "--silent", "file"],
        &["head", "--bytes=20", "file"],
        &["tail", "-n20", "file"],
        &["psql", "--output", "rows.txt"],
        &["psql", "--command", "\\copy records to stdout with csv"],
        &["curl", "-vv", "https://example.test"],
        &["curl", "--trace-ascii", "trace.log", "https://example.test"],
        &["curl", "--write-out=%{json}", "https://example.test"],
        &["make", "-n", "install"],
        &["make", "-j4", "-Bn"],
        &["make", "V=1"],
        &["ninja", "-C", "out", "-v"],
        &["ninja", "-C", "out", "-t", "commands"],
        &["just", "--dry-run", "deploy"],
        &["flake8", "--show-source", "src"],
        &["composer", "install", "--dry-run"],
        &["./gradlew", "build", "--dry-run"],
        &["rspec", "--dry-run", "-fd"],
        &["pre-commit", "run", "--verbose"],
        &["prek", "run", "--dry-run"],
        &["swift", "build", "-v"],
    ] {
        assert!(exact(values), "{values:?}");
    }

    for values in [
        &["playwright", "test", "--reporter=line"] as &[&str],
        &["vitest", "--reporter=dot"],
        &["rspec", "-fd"],
        &["rspec", "--format", "doc"],
        &["rubocop", "--format=progress"],
        &["rubocop", "-fc"],
        &["grep", "-nH", "pattern", "a", "b"],
        &["diff", "--", "--side-by-side", "new"],
        &["ctest", "--show-only-extra"],
        &["tree", "--dirsfirst", "--noreport", "--prune"],
        &["tail", "--", "--silent"],
        &["cargo", "test", "--", "--message-format=json"],
        &["curl", "https://example.test", "--", "--trace", "trace.log"],
        &["make", "-j4", "install"],
        &["make", "-fnightly.mk", "--no-print-directory"],
        &["ninja", "-Cinvoice"],
        &["swift", "test", "-v"],
    ] {
        assert!(!exact(values), "{values:?}");
    }
}

#[test]
fn expanded_interactive_lifecycle_policies_inherit_the_terminal() {
    fn stream(values: &[&str]) -> StreamDecision {
        classify_stream(&values.iter().map(OsString::from).collect::<Vec<_>>())
    }

    for values in [
        &["prisma", "migrate", "dev"] as &[&str],
        &["prisma", "migrate", "reset"],
        &["prisma", "--schema", "db.prisma", "migrate", "dev"],
        &["rspec", "--bisect"],
        &["rubocop", "--lsp"],
        &["rubocop", "--mcp"],
        &["rubocop", "--server"],
        &["rails", "console"],
        &["bin/rails", "server"],
        &["just", "--choose"],
        &["just", "dev"],
        &["./artisan", "serve"],
        &["bundle", "console"],
        &["deno", "run", "main.ts"],
        &["deno", "task", "dev"],
        &["nx", "graph"],
        &["nx", "serve", "web"],
        &["nx", "run", "web:serve:production"],
        &["nx", "run-many", "--targets=build,serve"],
        &["lerna", "publish"],
        &["poetry", "init"],
        &["svelte-check", "--watch"],
        &["astro", "dev"],
        &["phpstan", "analyse", "--pro"],
        &["pdm", "serve"],
        &["lerna", "run", "dev"],
        &["deno"],
        &["rails"],
        &["psql"],
        &["psql", "postgresql://localhost/app"],
        &["psql", "-U", "app", "-h", "localhost", "app"],
        &["psql", "--", "-c"],
        &["nextest", "run", "--debugger"],
        &["cargo", "nextest", "run", "--no-capture"],
        &["cargo", "nextest", "run", "--stress-count=infinite"],
        &["gt", "stack", "--interactive"],
        &["graphite", "--interactive", "submit"],
    ] {
        assert_eq!(stream(values), StreamDecision::Inherit, "{values:?}");
    }

    for values in [
        &["prisma", "migrate", "deploy"] as &[&str],
        &["rspec", "--", "--bisect"],
        &["rubocop", "--", "--lsp"],
        &["bin/rails", "test:system"],
        &["just", "test"],
        &["bundle", "install"],
        &["bundle", "exec", "rspec"],
        &["deno", "test", "-A"],
        &["nx", "run", "web:build:dev"],
        &["nx", "affected", "-t", "lint", "test"],
        &["lerna", "run", "test"],
        &["poetry", "install"],
        &["poetry", "-C", "api", "run", "pytest"],
        &["pdm", "sync"],
        &["pdm", "run", "pytest"],
        &["docker", "run", "--rm", "api", "pytest"],
        &["vue-tsc", "--noEmit"],
        &["astro", "check"],
        &["psql", "--command", "select 1"],
        &["psql", "-Atcselect 1"],
        &["psql", "-Al"],
        &["psql", "--file=report.sql"],
        &["psql", "--help"],
        &["nextest", "run", "--stress-count=10"],
        &["cargo", "nextest", "run", "--", "--no-capture"],
        &["gt", "stack", "--interactive=false"],
    ] {
        assert_eq!(stream(values), StreamDecision::Capture, "{values:?}");
    }
}

#[test]
fn explain_reports_the_process_outcome_without_state_claims() {
    let output = tapas(
        &["--explain", "/bin/sh", "-c", "printf 'visible\\n'"],
        b"",
        &[],
    );

    assert!(output.status.success());
    assert_eq!(output.stdout, b"visible\n");
    let stderr = String::from_utf8(output.stderr).expect("UTF-8 explain output");
    assert!(stderr.contains("(tapas explain: filter=passthrough"));
    assert!(stderr.contains("exit=0 history=not-recorded)"));
}

#[test]
fn git_wrapper_dispatch_compacts_success_and_preserves_failed_streams() {
    let git = FakeCommand::new(
        "git",
        b"#!/bin/sh\n\
          if [ \"$1\" = checkout ]; then\n\
            printf \"Switched to branch 'feature-x'\\n\" >&2\n\
            exit 0\n\
          fi\n\
          printf 'failed stdout\\n'\n\
          printf 'failed stderr\\n' >&2\n\
          exit 7\n",
    );

    let success_args = [
        git.path().as_os_str().to_owned(),
        OsString::from("checkout"),
    ];
    let mut success_stdout = Vec::new();
    let mut success_stderr = Vec::new();
    let success = run(
        &success_args,
        &mut success_stdout,
        &mut success_stderr,
        RunOptions::default(),
    )
    .expect("run successful Git command");
    assert_eq!(success.exit_code, 0);
    assert_eq!(success.filter_name, "git");
    assert!(success_stdout.is_empty());
    assert_eq!(success_stderr, b"^ feature-x\n");

    let failure_args = [git.path().as_os_str().to_owned(), OsString::from("status")];
    let mut failure_stdout = Vec::new();
    let mut failure_stderr = Vec::new();
    let failure = run(
        &failure_args,
        &mut failure_stdout,
        &mut failure_stderr,
        RunOptions::default(),
    )
    .expect("run failed Git command");
    assert_eq!(failure.exit_code, 7);
    assert_eq!(failure.filter_name, "passthrough");
    assert_eq!(failure_stdout, b"failed stdout\n");
    assert_eq!(failure_stderr, b"failed stderr\n");
}

#[test]
fn successful_unrecognized_git_output_remains_a_byte_exact_passthrough() {
    let git = FakeCommand::new(
        "git",
        b"#!/bin/sh\ni=0\nwhile [ \"$i\" -lt 600 ]; do\n  printf 'custom stdout\\n'\n  i=$((i + 1))\ndone\nprintf 'custom stderr\\n' >&2\n",
    );
    let args = [git.path().as_os_str().to_owned(), OsString::from("config")];
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();

    let report = run(&args, &mut stdout, &mut stderr, RunOptions::default())
        .expect("run Git command without a compactor");

    assert_eq!(report.filter_name, "passthrough");
    assert_eq!(report.evidence, tapas::filters::EvidenceClass::ByteExact);
    assert_eq!(stdout, b"custom stdout\n".repeat(600));
    assert_eq!(stderr, b"custom stderr\n");
}

#[test]
fn bare_git_output_remains_composable_with_content_filters() {
    let git = FakeCommand::new(
        "git",
        b"#!/bin/sh\ni=0\nwhile [ \"$i\" -lt 600 ]; do\n  printf 'bare output\\n'\n  i=$((i + 1))\ndone\n",
    );
    let args = [git.path().as_os_str().to_owned()];
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();

    let report =
        run(&args, &mut stdout, &mut stderr, RunOptions::default()).expect("run bare Git command");

    assert_eq!(report.filter_name, "generic");
    assert_eq!(
        report.evidence,
        tapas::filters::EvidenceClass::PotentiallyLossy
    );
    assert_eq!(stdout, "bare output ×600\n".as_bytes());
    assert!(stderr.is_empty());
}

#[test]
fn git_pull_and_push_compaction_keeps_descriptors_separate() {
    let git = FakeCommand::new(
        "git",
        b"#!/bin/sh\n\
          if [ \"$1\" = pull ]; then\n\
            printf 'Updating 43fe7da..2cee6f5\\nFast-forward\\n d.txt | 1 +\\n 1 file changed, 1 insertion(+)\\n'\n\
            printf 'From /fixture\\n   43fe7da..2cee6f5  main -> origin/main\\n' >&2\n\
            exit 0\n\
          fi\n\
          printf \"branch 'main' set up to track 'origin/main'.\\n\"\n\
          printf 'To /fixture\\n * [new branch]      main -> main\\n' >&2\n",
    );

    for (subcommand, expected_stdout, expected_stderr) in [
        (
            "pull",
            b"@ fast-forward 43fe7da..2cee6f5\nd.txt | 1 +\n+1/-0 files=1\n".as_slice(),
            b"< 43fe7da..2cee6f5 main -> origin/main\n".as_slice(),
        ),
        ("push", b"".as_slice(), b"+ new main -> main\n".as_slice()),
    ] {
        let args = [
            git.path().as_os_str().to_owned(),
            OsString::from(subcommand),
        ];
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let report = run(&args, &mut stdout, &mut stderr, RunOptions::default())
            .expect("run successful Git transfer");

        assert_eq!(report.exit_code, 0);
        assert_eq!(report.filter_name, "git");
        assert_eq!(stdout, expected_stdout);
        assert_eq!(stderr, expected_stderr);
    }
}

#[test]
fn drawn_tables_lose_their_borders_and_keep_every_cell() {
    let table = concat!(
        "2 vulnerabilities\n",
        "┌──────────┬───────────────────┐\n",
        "│ critical │ unsafe random     │\n",
        "│          │ function          │\n",
        "├──────────┼───────────────────┤\n",
        "│ Package  │ form-data         │\n",
        "└──────────┴───────────────────┘\n",
        "┌──────────┬───────────────────┐\n",
        "│ high     │ Command Injection │\n",
        "└──────────┴───────────────────┘\n",
        "Severity: 1 high | 1 critical\n",
    );
    let shorter = concat!(
        "2 vulnerabilities\n",
        "critical | unsafe random\n | function\nPackage | form-data\n\n",
        "high | Command Injection\n",
        "Severity: 1 high | 1 critical\n",
    );
    // Rules between the records of a table stay when a record has several lines.
    let first = table.find("├").unwrap();
    let record = &table[first..table.find("└").unwrap()];
    let wrapped = table.replacen(
        record,
        &(record.to_owned() + &record.replace("│\n", "│\n│          │ 4.0.0             │\n")),
        1,
    );
    let ruled = shorter.replacen(
        "Package | form-data\n",
        "---\nPackage | form-data\n---\nPackage | form-data\n | 4.0.0\n",
        1,
    );
    // A cell that holds a border character makes the columns uncertain.
    let uncertain = table.replace("form-data ", "form│data ");
    for (command, input, expected) in [
        ("audit", table, shorter),
        ("outdated", table, shorter),
        ("audit", &wrapped, &ruled),
        ("audit", &uncertain, &uncertain),
    ] {
        let script = format!("#!/bin/sh\ncat <<'END'\n{input}END\nexit 1\n");
        let pnpm = FakeCommand::new("pnpm", script.as_bytes());
        let args = [pnpm.path().as_os_str().to_owned(), OsString::from(command)];
        let mut stdout = Vec::new();
        let report = run(&args, &mut stdout, &mut Vec::new(), RunOptions::default())
            .expect("run a command that draws tables");
        assert_eq!(report.exit_code, 1);
        assert_eq!(String::from_utf8(stdout).unwrap(), expected);
    }
}

#[test]
fn a_runner_install_before_the_tool_keeps_its_messages_and_the_tool_filter() {
    let uv = FakeCommand::new(
        "uv",
        b"#!/bin/sh\n\
          printf 'Installed 1 package in 0.92ms\\nwarning: from the tool\\n' >&2\n\
          printf '============ test session starts ============\\n'\n\
          printf 'collected 2 items\\n\\n'\n\
          printf 'tests/test_app.py ..          [100%%]\\n\\n'\n\
          printf '============ 2 passed in 0.02s ============\\n'\n",
    );
    let args = ["run", "pytest"].map(OsString::from);
    let args: Vec<_> = std::iter::once(uv.path().as_os_str().to_owned())
        .chain(args)
        .collect();
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();

    let report = run(&args, &mut stdout, &mut stderr, RunOptions::default())
        .expect("run pytest through uv after an install");

    assert_eq!(report.filter_name, "test-tools");
    assert_eq!(String::from_utf8(stdout).unwrap(), "2 passed in 0.02s\n");
    assert_eq!(
        stderr,
        b"Installed 1 package in 0.92ms\nwarning: from the tool\n"
    );
}

#[test]
fn a_build_report_is_shortened_while_the_other_stream_stays_exact() {
    let cargo = FakeCommand::new(
        "cargo",
        b"#!/bin/sh\n\
          printf '   Compiling demo v0.1.0\\n'\n\
          printf '    Finished dev [unoptimized] target(s) in 0.1s\\n'\n\
          printf 'warning: retained diagnostic\\n' >&2\n",
    );
    let args = [cargo.path().as_os_str().to_owned(), OsString::from("build")];
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();

    let report = run(&args, &mut stdout, &mut stderr, RunOptions::default())
        .expect("run build with output on both descriptors");

    assert_eq!(report.filter_name, "build");
    assert_eq!(stdout, b"cargo: Finished dev; 1 crates\n");
    assert_eq!(stderr, b"warning: retained diagnostic\n");
}

#[test]
fn fact_complete_test_failures_compact_without_changing_the_exit_status() {
    let cargo = FakeCommand::new(
        "cargo",
        b"#!/bin/sh\n\
          printf 'running 1 test\\n'\n\
          printf 'test tests::boom ... FAILED\\n'\n\
          printf '%s\\n' \"---- tests::boom stdout ----\"\n\
          printf \"thread 'tests::boom' panicked at src/lib.rs:12:3:\\n\"\n\
          printf 'assertion failed: expected useful fact\\n'\n\
          printf 'test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; finished in 0.01s\\n'\n\
          exit 101\n",
    );
    let args = [cargo.path().as_os_str().to_owned(), OsString::from("test")];
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();

    let report = run(&args, &mut stdout, &mut stderr, RunOptions::default())
        .expect("run failed Cargo test command");

    assert_eq!(report.exit_code, 101);
    assert_eq!(report.filter_name, "test-tools");
    assert!(
        stdout
            .windows(b"tests::boom".len())
            .any(|part| part == b"tests::boom")
    );
    assert!(
        stdout
            .windows(b"src/lib.rs:12:3".len())
            .any(|part| part == b"src/lib.rs:12:3")
    );
    assert!(stdout.len() < report.input_bytes);
    assert!(stderr.is_empty());
}

#[test]
fn filtered_human_ls_uses_the_stable_c_locale() {
    let ls = FakeCommand::new(
        "ls",
        b"#!/bin/sh\nprintf '%s/%s\\n' \"${LC_ALL-unset}\" \"${LANG-unset}\"\n",
    );
    let args = [ls.path().as_os_str().to_owned()];
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();

    let report =
        run(&args, &mut stdout, &mut stderr, RunOptions::default()).expect("run human ls command");

    assert_eq!(report.exit_code, 0);
    assert_eq!(stdout, b"C/C\n");
    assert!(stderr.is_empty());
}

#[test]
fn a_rewrite_that_saves_nothing_shows_the_original_output() {
    let ls = FakeCommand::new(
        "ls",
        b"#!/bin/sh\nprintf 'lib\\nmain.rs\\n\\nsrc/lib:\\na.rs\\nb.rs\\nc.rs\\n'\n",
    );
    let output = tapas(&[ls.path().to_str().unwrap(), "-R", "src"], b"", &[]);
    assert_eq!(
        output.stdout,
        b"lib\nmain.rs\n\nsrc/lib:\na.rs\nb.rs\nc.rs\n"
    );
}

#[test]
fn a_short_secret_stays_masked_when_the_mask_is_longer() {
    let env = FakeCommand::new("env", b"#!/bin/sh\nprintf 'API_TOKEN=x\\n'\n");
    let output = tapas(&[env.path().to_str().unwrap()], b"", &[]);
    assert_eq!(output.stdout, b"API_TOKEN=****\n");
}

#[test]
fn repeated_live_log_lines_flush_before_the_child_exits() {
    let docker = FakeCommand::new(
        "docker",
        b"#!/bin/sh\ni=0\nwhile [ $i -lt 150 ]; do printf 'ERROR connection refused\\n'; i=$((i+1)); sleep 0.1; done\n",
    );
    let program = docker.path().to_str().expect("UTF-8 fake command path");
    let mut child = Command::new(env!("CARGO_BIN_EXE_tapas"))
        .args([program, "logs", "-f", "api"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();

    let line = read_first_line(stdout, Duration::from_secs(5));
    let _ = child.kill();
    let _ = child.wait();

    let line = line.expect("a repeated log line before the child exits");
    assert!(
        line.windows(b"connection refused".len())
            .any(|window| window == b"connection refused"),
        "{line:?}"
    );
}

#[test]
fn a_quiet_retained_warning_flushes_while_the_other_stream_is_active() {
    let docker = FakeCommand::new(
        "docker",
        b"#!/bin/sh\nprintf 'WARN deprecated flag\\n' >&2\ni=0\nwhile [ $i -lt 150 ]; do printf 'line %s\\n' \"$i\"; i=$((i+1)); sleep 0.1; done\n",
    );
    let program = docker.path().to_str().expect("UTF-8 fake command path");
    let mut child = Command::new(env!("CARGO_BIN_EXE_tapas"))
        .args([program, "logs", "-f", "api"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stderr = child.stderr.take().unwrap();

    let line = read_first_line(stderr, Duration::from_secs(5));
    let _ = child.kill();
    let _ = child.wait();

    let line = line.expect("a retained warning before the child exits");
    assert!(
        line.windows(b"WARN deprecated".len())
            .any(|window| window == b"WARN deprecated"),
        "{line:?}"
    );
}

fn read_first_line(
    stream: impl std::io::Read + Send + 'static,
    timeout: Duration,
) -> Option<Vec<u8>> {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        use std::io::BufRead;
        let mut reader = std::io::BufReader::new(stream);
        let mut line = Vec::new();
        while let Ok(read) = reader.read_until(b'\n', &mut line) {
            if read == 0 {
                break;
            }
            if sender.send(std::mem::take(&mut line)).is_err() {
                break;
            }
        }
    });
    receiver.recv_timeout(timeout).ok()
}

#[test]
fn output_errors_reap_the_owned_process_group() {
    let directory = common::unique_temp_dir(&std::env::temp_dir(), "tapas-reap-test");
    let pid_file = directory.join("sleeper.pid");
    let script = directory.join("spawner");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nsleep 15 &\necho $! > '{}'\nprintf 'output\\n'\n",
            pid_file.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

    struct BrokenPipeWriter;
    impl Write for BrokenPipeWriter {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "broken pipe",
            ))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let args = [script.as_os_str().to_owned()];
    let result = run(
        &args,
        &mut BrokenPipeWriter,
        &mut Vec::new(),
        RunOptions {
            raw: true,
            explain: false,
        },
    );
    assert!(
        result.is_err(),
        "the failing writer should surface an error"
    );

    let sleeper = std::fs::read_to_string(&pid_file)
        .expect("the descendant PID")
        .trim()
        .parse::<libc::pid_t>()
        .unwrap();
    let gone = (0..150).any(|_| {
        let alive = unsafe { libc::kill(sleeper, 0) } == 0;
        if alive {
            std::thread::sleep(Duration::from_millis(20));
        }
        !alive
    });
    if !gone {
        unsafe { libc::kill(sleeper, libc::SIGKILL) };
    }
    assert!(gone, "the descendant survived the output error");

    std::fs::remove_dir_all(directory).unwrap();
}

fn system_output(program: &str, path: &Path) -> Vec<u8> {
    let output = Command::new(program)
        .arg(path)
        .output()
        .expect("run the system file reader");
    assert!(output.status.success(), "{program} {}", path.display());
    output.stdout
}

#[test]
fn file_readers_pass_file_content_through_byte_exact() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let directory = common::unique_temp_dir(&std::env::temp_dir(), "tapas-file-readers");
    // Shaped like an agent read where an arrow-function body came back as
    // `// ... (52 lines)` and the agent had to read the file again.
    let mut reducer = String::from("type State = { count: number };\n\n");
    reducer.push_str("const step = (state: State, event: { kind: string }) => {\n");
    for index in 0..52 {
        reducer.push_str(&format!(
            "  if (event.kind === \"k{index}\") return {{ count: {index} }};\n"
        ));
    }
    reducer.push_str("};\n\nexport default step;\n");
    let chat_stream = directory.join("chat-stream.ts");
    std::fs::write(&chat_stream, reducer).unwrap();

    let paths = [
        root.join("README.md"),
        root.join("src/cli/compaction.rs"),
        chat_stream,
    ];
    for path in &paths {
        let argument = path.to_str().expect("UTF-8 path");
        for program in ["cat", "head", "tail"] {
            let wrapped = tapas(&[program, argument], b"", &[]);
            assert!(wrapped.status.success(), "{program} {argument}");
            let expected = system_output(program, path);
            assert!(
                wrapped.stdout == expected,
                "tapas {program} {argument} altered the file content ({} bytes, expected {})",
                wrapped.stdout.len(),
                expected.len(),
            );
        }
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn cat_outline_elides_function_bodies_only_when_opted_in() {
    let directory = common::unique_temp_dir(&std::env::temp_dir(), "tapas-cat-outline");
    let mut source = String::from("pub fn compute() {\n");
    for index in 0..40 {
        source.push_str(&format!("    let value_{index} = {index};\n"));
    }
    source.push_str("}\n");
    let code = directory.join("lib.rs");
    std::fs::write(&code, &source).unwrap();
    let mut markdown = String::new();
    for index in 0..80 {
        markdown.push_str(&format!("## Step {index}\n\n```sh\nrun {index}\n```\n\n"));
    }
    let notes = directory.join("notes.md");
    std::fs::write(&notes, &markdown).unwrap();
    let code_argument = code.to_str().unwrap();
    let notes_argument = notes.to_str().unwrap();

    let default = tapas(&["cat", code_argument], b"", &[]);
    assert_eq!(default.stdout, source.as_bytes());

    let outlined = tapas(&["cat", code_argument], b"", &[("TAPAS_CAT_OUTLINE", "1")]);
    let text = String::from_utf8(outlined.stdout).unwrap();
    assert!(text.contains("pub fn compute() {"), "{text}");
    assert!(text.contains("// ... ("), "{text}");
    assert!(!text.contains("let value_20 = 20;"), "{text}");

    // Outline mode never falls back to the generic de-duplicating filter.
    for env in [&[][..], &[("TAPAS_CAT_OUTLINE", "1")][..]] {
        let output = tapas(&["cat", notes_argument], b"", env);
        assert_eq!(output.stdout, markdown.as_bytes(), "env {env:?}");
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn moderate_grep_keeps_whitespace_distinct_matches_above_the_generic_threshold() {
    let original = ["a.log", "b.log"]
        .map(|path| format!("{path}:event  first\tvalue\n{path}:event first value\n").repeat(49))
        .concat();
    let grep = FakeCommand::new(
        "grep",
        format!("#!/bin/sh\nprintf '{original}'\n").as_bytes(),
    );
    let args = [
        grep.path().as_os_str().to_owned(),
        "event".into(),
        "a.log".into(),
        "b.log".into(),
    ];
    let mut stdout = Vec::new();
    let report = run(&args, &mut stdout, &mut Vec::new(), RunOptions::default()).unwrap();
    assert_eq!(report.evidence, tapas::filters::EvidenceClass::ByteExact);
    assert_eq!(stdout, original.as_bytes());
}

#[test]
fn ripgrep_shortens_only_confirmed_filenames_and_keeps_match_whitespace() {
    let mut input = String::new();
    let mut expected = String::new();
    for file in ["two.log", "one.log"] {
        expected.push_str(file);
        for i in 0..100 {
            let hit = format!(":event  first\tvalue:{i}\n");
            input.push_str(file);
            input.push_str(&hit);
            expected.push_str(&hit);
        }
    }
    let rg = FakeCommand::new("rg", format!("#!/bin/sh\nprintf '{input}'\n").as_bytes());
    let command = rg.path().to_str().unwrap();
    let files = [command, "-j1", "-F", "--", "event", "one.log", "two.log"];
    let run_rg = |args: &[&str], config| {
        let output = tapas(args, b"", &[("RIPGREP_CONFIG_PATH", config)]);
        assert!(output.status.success());
        output.stdout
    };
    assert_eq!(run_rg(&files, ""), expected.as_bytes());

    // Without filename output, the same prefixes could be literal match text.
    let plain = run_rg(&[command, "event", "one.log"], "");
    assert_eq!(
        run_rg(&[command, "-I", "event", "one.log", "two.log"], ""),
        plain
    );
    assert_eq!(run_rg(&files, "custom.conf"), plain);
    assert_eq!(
        run_rg(&[command, "event", "one.log", "other.log"], ""),
        plain
    );
}

#[test]
fn printed_files_and_stored_values_keep_their_spacing() {
    let file = "-        uses: \tcheckout  # pinned\n- }\n- }\n".repeat(150);
    let script = format!("#!/bin/sh\ncat <<'END'\n{file}END\n");
    for (name, args) in [
        ("gh", &["pr", "diff", "12"][..]),
        ("gh", &["api", "repos/o/r/contents/ci.yml"]),
        ("ssh", &["host", "cd app; cat ci.yml"]),
        ("docker", &["exec", "web", "/bin/cat", "ci.yml"]),
        ("kubectl", &["describe", "pod", "web"]),
        ("helm", &["template", "chart"]),
        ("sqlite3", &["app.db", "select body from posts"]),
        ("aws", &["s3", "cp", "s3://b/ci.yml", "-"]),
        ("rg", &["uses", "ci.yml"]),
    ] {
        let command = FakeCommand::new(name, script.as_bytes());
        let args = [&[command.path().to_str().unwrap()], args].concat();
        let output = tapas(&args, b"", &[("RIPGREP_CONFIG_PATH", "")]);
        assert_eq!(output.stdout, file.as_bytes(), "{args:?}");
    }

    let rows = "│ 1  │ 2 │\n".repeat(200);
    let table = format!("┌────┬───┐\n│ a  │ b │\n├────┼───┤\n{rows}└────┴───┘\n");
    let script = format!("#!/bin/sh\ncat <<'END'\n{table}END\n");
    let gh = FakeCommand::new("gh", script.as_bytes());
    let gh = gh.path().to_str().unwrap();
    assert_eq!(
        tapas(&[gh, "pr", "diff", "12"], b"", &[]).stdout,
        table.as_bytes()
    );
}

#[test]
fn single_file_ripgrep_requires_a_filename_flag_before_the_terminator() {
    // The same bytes can be filename-prefixed output or literal match text.
    let mut input = String::new();
    let mut shortened = String::from("worker.log");
    for i in 0..200 {
        let hit = format!(":event -H value {i}\n");
        input.push_str("worker.log");
        input.push_str(&hit);
        shortened.push_str(&hit);
    }
    let rg = FakeCommand::new("rg", format!("#!/bin/sh\nprintf '{input}'\n").as_bytes());
    let command = rg.path().to_str().unwrap();
    for (flag, pattern, expected) in [
        ("-H", "event", &shortened),
        ("--with-filename", "event", &shortened),
        ("--", "-H", &input),
    ] {
        let output = tapas(
            &[command, flag, pattern, "worker.log"],
            b"",
            &[("RIPGREP_CONFIG_PATH", "")],
        );
        assert!(output.status.success());
        assert_eq!(output.stdout, expected.as_bytes(), "{flag}");
    }
}

#[test]
fn explicit_grep_filename_keeps_exact_hits_when_shorter_than_run_counts() {
    let path = "worker  one.log";
    let mut original = String::new();
    let mut shortened = path.to_owned();
    for index in 0..200 {
        let hit = format!(":{index}:event  first\tvalue\n");
        original.push_str(path);
        original.push_str(&hit);
        shortened.push_str(&hit);
    }
    let repeated = "job.log:event repeated\n".repeat(500);
    for (flag, file, input, expected) in [
        ("-H", path, &original, shortened.as_str()),
        (
            "--with-filename",
            "job.log",
            &repeated,
            "job.log:event repeated ×500\n",
        ),
    ] {
        let grep = FakeCommand::new("grep", format!("#!/bin/sh\nprintf '{input}'\n").as_bytes());
        let args = [
            grep.path().as_os_str().to_owned(),
            flag.into(),
            "event".into(),
            file.into(),
        ];
        let mut stdout = Vec::new();
        run(&args, &mut stdout, &mut Vec::new(), RunOptions::default()).unwrap();
        assert_eq!(stdout, expected.as_bytes(), "{flag}");
    }
}

#[test]
fn single_file_grep_preserves_match_text_and_only_shortens_explicit_paths() {
    let plain = "event  first\tvalue here\nevent first value here\n".repeat(90);
    let mut numbered = String::new();
    let mut prefixed = String::new();
    let mut shortened = String::from("job.log");
    for line in 1..=200 {
        let hit = format!("{line}:event  first\tvalue here\n");
        numbered.push_str(&hit);
        prefixed.push_str(&format!("job.log:{hit}"));
        shortened.push_str(&format!(":{hit}"));
    }

    for (flags, input, expected) in [
        (&[][..], &plain, &plain),
        (&["-n"][..], &numbered, &numbered),
        (&["-nH"][..], &prefixed, &shortened),
        (
            &["--with-filename", "--line-number"][..],
            &prefixed,
            &shortened,
        ),
    ] {
        let grep = FakeCommand::new("grep", format!("#!/bin/sh\nprintf '{input}'\n").as_bytes());
        let mut args = vec![grep.path().as_os_str().to_owned()];
        args.extend(flags.iter().map(OsString::from));
        args.extend(["event", "job.log"].map(OsString::from));
        let mut stdout = Vec::new();
        run(&args, &mut stdout, &mut Vec::new(), RunOptions::default()).unwrap();
        assert_eq!(stdout, expected.as_bytes(), "{flags:?}");
    }
}

#[test]
fn grep_keeps_indentation_when_hits_cannot_be_grouped() {
    let hits = "m.py:1:def foo():\nm.py-2-    if x:\nm.py-3-        return    0\n".repeat(100);
    let unnumbered = ["-r", "-E", "-e"];
    let all = ["-nA2", "-rnA2", "-n", "-r", "-E", "-e"];
    for (ending, exit_code, flags) in [
        (
            "echo 'grep: nope: No such file or directory' >&2; exit 2",
            2,
            &all[..],
        ),
        ("printf 'm.py:9:foo  caf\\351\\n'", 0, &all),
        ("", 0, &unnumbered),
    ] {
        let script = format!("#!/bin/sh\nprintf '{hits}'\n{ending}\n");
        let grep = FakeCommand::new("grep", script.as_bytes());
        let command = grep.path().to_str().unwrap();
        let exact = execute_with_text_busy_retry(grep.path());
        for flag in flags {
            let output = tapas(&[command, flag, "foo", "m.py", "nope"], b"", &[]);
            assert_eq!(output.status.code(), Some(exit_code));
            assert!(output.stdout == exact.stdout, "{flag} exit {exit_code}");
        }
    }
}

#[test]
fn grep_keeps_file_order_and_all_hits_when_grouping_saves_no_bytes() {
    // Keep both cases above the generic filter threshold. At ten hits per
    // file grouping only reorders. At eleven the omission notices add bytes.
    let files: Vec<_> = (0..100).rev().map(|i| format!("f{i:02}")).collect();
    for hits in [10, 11] {
        let original: String = files
            .iter()
            .map(|file| format!("{file}:x\n").repeat(hits))
            .collect();
        let grep = FakeCommand::new(
            "grep",
            format!("#!/bin/sh\nprintf '{original}'\n").as_bytes(),
        );
        let mut args = vec![grep.path().as_os_str().to_owned(), "x".into()];
        args.extend(files.iter().map(OsString::from));
        let mut stdout = Vec::new();
        let report = run(&args, &mut stdout, &mut Vec::new(), RunOptions::default()).unwrap();
        assert_eq!(report.evidence, tapas::filters::EvidenceClass::ByteExact);
        assert_eq!(stdout, original.as_bytes());
    }
}

#[test]
fn uv_pip_list_protects_large_editable_tables_from_generic_compaction() {
    let uv = FakeCommand::new("uv", b"#!/bin/sh\nprintf 'Package Version Editable project location\\n------- ------- --------\\n'\ni=0\nwhile [ \"$i\" -lt 200 ]; do printf 'demo  1.0 /my  project\\n'; i=$((i + 1)); done\n");
    let args = [
        uv.path().as_os_str().to_owned(),
        "pip".into(),
        "list".into(),
    ];
    let mut stdout = Vec::new();
    let report = run(&args, &mut stdout, &mut Vec::new(), RunOptions::default()).unwrap();
    assert_eq!(report.filter_name, "passthrough");
    assert_eq!(
        stdout,
        [
            b"Package Version Editable project location\n------- ------- --------\n".as_slice(),
            &b"demo  1.0 /my  project\n".repeat(200)
        ]
        .concat()
    );
}

#[test]
fn failed_docker_stats_keep_their_layout() {
    let docker = FakeCommand::new(
        "docker",
        br#"#!/bin/sh
printf 'NAME     CUSTOM     USAGE\napi      12         34\n'
case "$*" in *broken) echo 'daemon error' >&2; exit 1 ;; esac
"#,
    );
    for prefix in [vec![], vec!["container"], vec!["compose"]] {
        for (name, status, table, warning) in [
            ("api", 0, "NAME CUSTOM USAGE\napi 12 34\n", ""),
            (
                "broken",
                1,
                "NAME     CUSTOM     USAGE\napi      12         34\n",
                "daemon error\n",
            ),
        ] {
            let mut args = vec![docker.path().as_os_str().to_owned()];
            args.extend(prefix.iter().map(OsString::from));
            args.extend(["stats", "--no-stream", name].map(OsString::from));
            let mut stdout = Vec::new();
            let mut stderr = Vec::new();
            let report = run(&args, &mut stdout, &mut stderr, RunOptions::default()).unwrap();
            assert_eq!(report.exit_code, status);
            assert_eq!(stdout, table.as_bytes());
            assert_eq!(stderr, warning.as_bytes());
        }
    }
}

#[test]
fn python_module_pip_list_preserves_package_row() {
    let python = FakeCommand::new(
        "python",
        b"#!/bin/sh\nprintf 'Package   Version\\n--------- -------\\npackage   1.0\\n'\n",
    );
    for options in [&[][..], &["-u"], &["-I", "-W", "ignore"]] {
        let mut args = vec![python.path().as_os_str().to_owned()];
        args.extend(options.iter().chain(&["-m", "pip", "list"]).map(Into::into));
        let mut stdout = Vec::new();
        let report = run(&args, &mut stdout, &mut Vec::new(), RunOptions::default()).unwrap();
        assert_eq!(report.exit_code, 0);
        assert_eq!(stdout, b"package 1.0\n", "{options:?}");
    }
}

#[test]
fn docker_log_metadata_options_preserve_output() {
    let command = FakeCommand::new(
        "docker",
        b"#!/bin/sh\nprintf 'api-1  | 2026-08-01T10:00:00Z ready\\napi-1  | 2026-08-01T10:00:01Z ready\\n'\n",
    );
    let program = command.path().to_str().unwrap();
    for args in [
        &[program, "logs", "--details"][..],
        &[program, "logs", "-ft", "api"],
        &[program, "compose", "logs", "-t"],
        &[program, "compose", "logs", "--no-log-prefix"],
        &[
            program,
            "compose",
            "-f",
            "compose.yml",
            "logs",
            "--timestamps=true",
        ],
    ] {
        let output = tapas(args, b"", &[]);
        assert!(output.status.success());
        assert_eq!(
            output.stdout,
            b"api-1  | 2026-08-01T10:00:00Z ready\napi-1  | 2026-08-01T10:00:01Z ready\n",
            "{args:?}"
        );
    }
}
