use tapas::filters::{EvidenceClass, StreamFilterOutput, infra};
mod common;
use common::fixture;

#[test]
fn docker_and_kubectl_logs_match_the_pinned_oracle() {
    let input = fixture("docker_logs.txt");
    let expected = concat!(
        "2026-04-19T08:42:01Z INFO  starting server on :8080\n",
        "08:42:01 INFO  connected to postgres\n",
        "08:42:05 INFO  GET /health 200 2ms ×5\n",
        "08:42:10 WARN  slow query: SELECT * FROM users WHERE id=123 (512ms)\n",
        "08:42:15 INFO  GET /api/users 200 45ms ×3\n",
        "08:42:20 ERROR failed to connect to redis: connection refused ×4\n",
        "08:42:25 INFO  redis reconnected\n",
        "08:42:30 INFO  GET /health 200 1ms ×4\n",
        "08:42:35 INFO  shutting down gracefully\n",
    );
    for argv in [
        &[b"docker".as_slice(), b"logs", b"app"][..],
        &[b"kubectl".as_slice(), b"logs", b"app"][..],
    ] {
        assert_eq!(
            infra::dispatch_streams_argv(argv, &input, b"", 0, false)
                .unwrap()
                .stdout,
            expected.as_bytes(),
        );
    }

    let compose = fixture("docker_compose_logs.txt");
    assert_eq!(
        infra::dispatch_streams_argv(
            &[b"docker", b"compose", b"logs", b"app"],
            &compose,
            b"",
            0,
            false,
        )
        .unwrap()
        .stdout,
        "echoer-1| ready ×3\nechoer-1| done\n".as_bytes(),
    );
}

#[test]
fn verbose_curl_with_body_and_trace_preserves_both_descriptors() {
    let stdout = fixture("curl_v_example.stdout.txt");
    let stderr = fixture("curl_v_example.stderr.txt");
    let output = infra::dispatch_streams_argv(
        &[b"curl", b"-v", b"https://example.com"],
        &stdout,
        &stderr,
        0,
        false,
    )
    .unwrap();
    assert_eq!(output.stdout, stdout);
    assert!(contains(&output.stderr, b"HTTP/2 200"));
    assert!(contains(
        &output.stderr,
        b"expire date: Jun 30 23:59:59 2024 GMT"
    ));
    assert!(!contains(&output.stderr, b"TLS handshake"));
    assert!(output.stderr.len() < stderr.len());
}

#[test]
fn repeated_verbose_curl_is_byte_exact() {
    let stdout = fixture("large/curl_vvv_example.stdout.txt");
    let stderr = fixture("large/curl_vvv_example.stderr.txt");
    let output = infra::dispatch_streams_argv(
        &[b"curl", b"-vvv", b"https://api.example.com/v1/resources"],
        &stdout,
        &stderr,
        0,
        false,
    )
    .unwrap();
    assert_eq!(
        output,
        StreamFilterOutput::new(stdout, stderr, EvidenceClass::ByteExact)
    );
}

#[test]
fn curl_keeps_errors_the_address_and_own_headers() {
    let trace = concat!(
        "*   Trying 127.0.0.1:443...\n",
        "* Connected to example.test (127.0.0.1) port 443\n",
        "*  SSL certificate verify ok.\n",
        "> GET /big HTTP/1.1\n",
        "> Host: example.test\n",
        "> User-Agent: curl/8.7.1\n",
        "> Accept: */*\n",
        "> X-Tenant: north\n",
        "< HTTP/1.1 200 OK\n",
        "< content-length: 900\n",
        "* transfer closed with 800 bytes remaining to read\n",
        "* Closing connection\n",
    );
    let compact = infra::dispatch_streams_argv(
        &[b"curl", b"-sv", b"https://example.test/big"],
        b"",
        trace.as_bytes(),
        18,
        false,
    )
    .unwrap();

    assert_eq!(
        String::from_utf8(compact.stderr).unwrap(),
        "curl GET example.test/big -> HTTP/1.1 200 OK\n* Connected to example.test (127.0.0.1) port 443\n> X-Tenant: north\n< content-length: 900\n* transfer closed with 800 bytes remaining to read\n"
    );
}

#[test]
fn curl_only_compacts_one_classic_fact_complete_verbose_trace() {
    let stdout = b"response body\n";
    let trace = b"* Connected to example.test (127.0.0.1) port 443\n> GET / HTTP/2\n> Host: example.test\n< HTTP/2 503\n< content-type: text/plain\n";
    let compact = infra::dispatch_streams_argv(
        &[b"curl", b"-sv", b"https://example.test"],
        stdout,
        trace,
        22,
        false,
    )
    .unwrap();
    assert_eq!(compact.stdout, stdout);
    assert_eq!(compact.evidence, EvidenceClass::FactComplete);
    assert_eq!(
        compact.stderr,
        b"curl GET example.test/ -> HTTP/2 503\n* Connected to example.test (127.0.0.1) port 443\n< content-type: text/plain\n"
    );

    let marked_trace = b"* Connected to example.test (127.0.0.1) port 443\n> GET / HTTP/2\n{ [5 bytes data]\n< HTTP/2 503\n} [5 bytes data]\n";
    let marked = infra::dispatch_streams_argv(
        &[b"curl", b"-v", b"https://example.test"],
        stdout,
        marked_trace,
        0,
        false,
    )
    .unwrap();
    assert!(!contains(&marked.stderr, b"bytes data"));

    for (argv, stderr) in [
        (&[b"curl".as_slice(), b"--version"][..], trace.as_slice()),
        (
            &[b"curl".as_slice(), b"-v", b"-v", b"https://example.test"][..],
            trace,
        ),
        (
            &[b"curl".as_slice(), b"--verbose", b"--trace", b"trace.log"][..],
            trace,
        ),
        (
            &[b"curl".as_slice(), b"-v", b"https://example.test"][..],
            b"curl: (6) unknown host\n",
        ),
        (
            &[b"curl".as_slice(), b"-v", b"https://example.test"][..],
            b"* Connected\n> GET / HTTP/2\n",
        ),
        (
            &[b"curl".as_slice(), b"-v", b"https://example.test"][..],
            b"* Connected\n> GET / HTTP/2\n< HTTP/2 200\nunknown \xff\n",
        ),
    ] {
        assert_eq!(
            infra::dispatch_streams_argv(argv, stdout, stderr, 0, false).unwrap(),
            StreamFilterOutput::new(stdout.to_vec(), stderr.to_vec(), EvidenceClass::ByteExact),
            "argv {argv:?}",
        );
    }
}

#[test]
fn gh_list_routes_match_the_pinned_oracle_shapes() {
    let prs = fixture("gh_pr_list.txt");
    let output =
        infra::dispatch_streams_argv(&[b"gh", b"pr", b"list"], &prs, b"", 0, false).unwrap();
    assert!(
        output
            .stdout
            .starts_with(b"Showing 8 of 8 open pull requests")
    );
    assert!(!contains(&output.stdout, b"ID   TITLE"));
    assert!(contains(
        &output.stdout,
        b"#142 feat: Add user authentication flow"
    ));

    let runs = fixture("gh_run_list.txt");
    let output =
        infra::dispatch_streams_argv(&[b"gh", b"run", b"list"], &runs, b"", 0, false).unwrap();
    assert!(
        output
            .stdout
            .starts_with(b"STATUS TITLE WORKFLOW BRANCH EVENT ID ELAPSED AGE\n")
    );
    assert!(contains(
        &output.stdout,
        b"failure release size gate Release main workflow_run"
    ));
}

/// `gh` prints tabs and no header when it does not write to a terminal.
#[test]
fn gh_lists_without_a_terminal_keep_every_row() {
    for (argv, rows) in [
        (
            &[b"gh".as_slice(), b"pr", b"list"][..],
            &b"15436\tBump azure/login\tlogin-3.1.1\tOPEN\t2026-12-24T14:02:31Z\n15435\tFix pull request sync\tsync\tDRAFT\t2026-12-24T03:42:14Z\n"[..],
        ),
        (
            &[b"gh", b"issue", b"list"],
            b"15438\tOPEN\tTitle with  two spaces\tbug\t2026-12-24T18:37:59Z\n15430\tOPEN\tOther\t\t2026-12-23T09:45:31Z\n",
        ),
    ] {
        let output = infra::dispatch_streams_argv(argv, rows, b"", 0, false).unwrap();
        assert_eq!(output.stdout, rows, "{argv:?}");
    }
}

#[test]
fn gh_run_log_names_each_step_once() {
    let log = concat!(
        "test\tSet up job\t\u{feff}2026-12-24T23:14:15.6829295Z Current runner version: '2.338.2'\n",
        "test\tSet up job\t2026-12-24T23:14:15.6848703Z ##[group]Operating System\n",
        "test\tSet up job\t2026-12-24T23:14:15.6849267Z   Ubuntu\n",
        "test\tSet up job\t2026-12-24T23:14:15.6852265Z ##[endgroup]\n",
        "test\tRun tests\t2026-12-24T23:14:20.1000000Z \u{1b}[36;1mcargo test\u{1b}[0m\n",
        "test\tRun tests\t2026-12-24T23:14:21.1000000Z ^[[36;1mgrep '^[[a-z]' x^[[0m\n",
        "test\tRun tests\t2026-12-24T23:14:25.1000000Z\n",
        "test\tRun tests\t2026-12-24T23:14:25.1000000Z file:///home/runner/work/app/app/a.rs:3 (/Users/runner/work/app/app/b.rs)\n",
        "test\tRun tests\t2026-12-24T23:14:25.1000000Z \"/home/runner/work/app/app/out\" != \"./out\"\n",
        "test\tRun tests\t2026-12-24T23:14:25.1000000Z cd /home/runner/work/app/app /home/runner/work/app/app/ /home/runner/work/_temp/a /mnt/home/runner/work/app/app/a\n",
        "test\tRun tests\t2026-12-24T23:14:25.2000000Z ##[error]Process completed with exit code 101.\n",
    );
    let argv = [&b"gh"[..], b"run", b"view", b"1", b"--log-failed"];
    let output = infra::dispatch_streams_argv(&argv, log.as_bytes(), b"", 0, false).unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        concat!(
            "== test / Set up job 2026-12-24T23:14:15Z\n",
            "Current runner version: '2.338.2'\n",
            "Operating System\n",
            "  Ubuntu\n",
            "== test / Run tests 2026-12-24T23:14:20Z\n",
            "cargo test\n",
            "grep '^[[a-z]' x\n",
            "./a.rs:3 (./b.rs)\n",
            "\"/home/runner/work/app/app/out\" != \"./out\"\n",
            "cd /home/runner/work/app/app /home/runner/work/app/app/ /home/runner/work/_temp/a /mnt/home/runner/work/app/app/a\n",
            "##[error]Process completed with exit code 101.\n",
        )
    );
}

/// `gh` prints a whole job when it cannot name the steps.
#[test]
fn gh_failed_log_without_step_names_shows_only_steps_with_an_error() {
    let job = |lines: &[&str]| -> String {
        let line = |text| format!("test\tUNKNOWN STEP\t2026-12-24T23:14:15.6829295Z {text}\n");
        lines.iter().map(line).collect()
    };
    let shown = |log: &str, flag: &[u8]| {
        let argv = [&b"gh"[..], b"run", b"view", b"1", flag];
        let output = infra::dispatch_streams_argv(&argv, log.as_bytes(), b"", 0, false).unwrap();
        String::from_utf8(output.stdout).unwrap()
    };
    let checkout = [
        "Current runner version: '2.338.2'",
        "##[group]Run actions/checkout@v7",
        "with:",
        "##[endgroup]",
        "HEAD is now at 62863c7",
    ];
    let failed = [
        "##[group]Run ./test.sh",
        "\u{1b}[36;1m./test.sh\u{1b}[0m",
        "shell: /usr/bin/bash -e {0}",
        "##[endgroup]",
        "FAIL one",
        // Printed by the script, so the failure above belongs to the same step.
        "##[group]Run more tests",
        "ok two",
        "##[endgroup]",
        "Post job cleanup.",
        "##[error]Process completed with exit code 1.",
    ];
    let cleanup = ["Post job cleanup.", "[command]/usr/bin/git version"];

    let log = job(&[&checkout[..], &failed, &cleanup].concat());
    assert_eq!(
        shown(&log, b"--log-failed"),
        concat!(
            "== test / UNKNOWN STEP 2026-12-24T23:14:15Z\n",
            "(tapas: omitted 7 lines of steps without an error)\n",
            "Run ./test.sh\n",
            "shell: /usr/bin/bash -e {0}\n",
            "FAIL one\n",
            "Run more tests\n",
            "ok two\n",
            "Post job cleanup.\n",
            "##[error]Process completed with exit code 1.\n",
        )
    );
    assert!(shown(&log, b"--log").contains("HEAD is now at 62863c7"));

    // The check kept its result, so a later step could still upload it.
    let check = [
        "##[group]Run git diff",
        "shell: /usr/bin/bash -e {0}",
        "##[endgroup]",
        "-let a=1;",
    ];
    let upload = [
        "##[group]Run actions/upload-artifact@v7",
        "with:",
        "##[endgroup]",
        "Uploaded bytes 464",
    ];
    let verdict = [
        "##[group]Run exit 1",
        "shell: /usr/bin/bash -e {0}",
        "##[endgroup]",
        "##[error]Process completed with exit code 1.",
    ];
    let silent = job(&[&checkout[..], &check, &upload, &verdict].concat());
    let text = shown(&silent, b"--log-failed");
    assert!(text.contains("omitted 9 lines of steps") && text.contains("-let a=1;"));
    // A failure that explains itself needs no other step.
    let explained = job(&[&check[..], &failed].concat());
    assert!(!shown(&explained, b"--log-failed").contains("-let a=1;"));

    // Only what the tools in the step say about passing work goes.
    let mixed = [
        "##[group]Run ./test.sh",
        "shell: /usr/bin/bash -e {0}",
        "##[endgroup]",
        "    Checking app v0.1.0 (/app)",
        "starting servers",
        "running 2 tests",
        "test one ... ok",
        "test two ... ok (12ms)",
        "test three ... FAILED",
        "        PASS [   0.008s] (1/2) app four",
        "    Starting 2 tests across 1 binary",
        "        FAIL [   0.008s] (2/2) app five",
        "     Summary [   0.010s] 2 tests run: 1 passed, 1 failed",
        "> Task :lib:jar UP-TO-DATE",
        "> Task :lib:compileKotlin",
        "w: flag is old",
        "> Task :app:compileKotlin",
        "w: flag is old",
        "> Task :app:test",
        "CartTest > adds() PASSED",
        "CartTest > total() FAILED",
        "> Task :app:jar",
        "BUILD FAILED in 6s",
        "Get:1 http://archive.ubuntu.com/ubuntu noble/main amd64 jq amd64 1.7.1 [65.8 kB]",
        "Fetched 65.8 kB in 1s (81 kB/s)",
        "(Reading database ... 5%",
        "(Reading database ... 23022 files and directories currently installed.)",
        "Preparing to unpack .../jq_1.7.1_amd64.deb ...",
        "Unpacking jq (1.7.1) ...",
        "Setting up jq (1.7.1) ...",
        "Setting up mysql-server (8.0.4) ...",
        "dpkg: error processing package mysql-server (--configure):",
        "^[[2Kreading sources... [ 33%] about",
        "^[[2Kreading sources... [ 67%] api/cart",
        "Extension error: no such module",
        "/docs/a.rst: document is referenced in multiple toctrees: ['x', 'y'], selecting: y <- a",
        "/docs/b.rst: document is referenced in multiple toctrees: ['x', 'y'], selecting: y <- b",
        "/docs/c.rst: document is referenced in multiple toctrees: ['x', 'z'], selecting: z <- c",
        "(good) old.html --> new.html",
        "[INFO] Reactor Build Order:",
        "[INFO] Shop Core                                      [jar]",
        "[INFO] ------------------< com.acme:shop-core >------------------",
        "[INFO] Building Shop Core 1.0                             [1/3]",
        "[INFO] --- jar:3.5.0:jar (default-jar) @ shop-core ---",
        "[INFO] Building jar: /app/core/target/shop-core-1.0.jar",
        "[INFO] --- surefire:3.5.6:test (default-test) @ shop-api ---",
        "[INFO] Tests are skipped.",
        "[INFO] --- surefire:3.5.6:test (default-test) @ shop-db ---",
        "[INFO] Tests are skipped.",
        "[INFO] --- surefire:3.5.6:test (default-test) @ shop-cart ---",
        "[INFO] Running com.acme.PriceTest",
        "[INFO] Tests run: 1, Failures: 0, Errors: 0, Skipped: 0, Time elapsed: 0.1 s -- in com.acme.PriceTest",
        "[INFO] Running com.acme.CartTest",
        "[ERROR] com.acme.CartTest.total -- Time elapsed: 0.1 s <<< FAILURE!",
        "[INFO] Reactor Summary for Shop 1.0:",
        "[INFO] Shop Core .......................... SUCCESS [  0.571 s]",
        "[INFO] Shop Cart .......................... FAILURE [  3.936 s]",
        "[INFO] Shop Web ........................... SKIPPED",
        "[INFO] --------------------------------------------------------",
        "[INFO] BUILD FAILURE",
        "Traceback (most recent call last):",
        "  File \"app.py\", line 9, in main",
        "    load(url)",
        "    ^^^^^^^^^",
        "  File \"app.py\", line 4, in load",
        "    raise LoadError(url)",
        "LoadError: one",
        "E   Traceback (most recent call last):",
        "E     File \"app.py\", line 9, in main",
        "E       load(url)",
        "E       ^^^^^^^^^",
        "E     File \"app.py\", line 4, in load",
        "E       raise LoadError(url)",
        "E   LoadError: two",
        "running `cargo check --no-default-features` on app (1/3)",
        "    Checking app v1.0.0 (/work/app)",
        "running `cargo check --features fs` on app (2/3)",
        "    Checking app v1.0.0 (/work/app)",
        "warning: method `is_enabled` is never used",
        "running `cargo check --features net` on app (3/3)",
        "level=info msg=\"[lintersdb] Active 2 linters: [errcheck govet]\"",
        "main.go:3:2: Error return value is not checked (errcheck)",
        "level=info msg=\"Execution took 3.1s\"",
        "addlicense -check -v .",
        "2026/12/22 21:37:23 skipping: docs/a.md",
        "2026/12/22 21:37:23 cmd/main.go: no license",
        "[1/2] Loaded /codeql/A.qlx.",
        "Starting evaluation of codeql/A.ql.",
        "[1/2 eval 1.2s] Evaluation done; writing results to codeql/A.bqrs.",
        "Starting evaluation of codeql/B.ql.",
        "Oops! A fatal internal error occurred.",
        "[App] Compiling Cart.swift",
        "Suite CartTests started",
        "    ✔ adds() (0.1 seconds)",
        "    ✖ total() (0.2 seconds) 1 issue(s)",
        "go: downloading example.com/x v1.2.3",
        "=== RUN   TestSix",
        "printed by a passing test",
        "--- PASS: TestSix (0.00s)",
        "=== RUN   TestSeven",
        "    app_test.go:3: want 1, got 2",
        "--- FAIL: TestSeven (0.00s)",
        "FAIL\texample.com/app\t0.012s",
        "printed between two packages",
        "printed between two packages",
        "printed between two packages",
        "?   \texample.com/lib\t[no test files]",
        "=== RUN   TestCutOff",
        "##[error]Process completed with exit code 1.",
    ];
    assert_eq!(
        shown(&job(&mixed), b"--log-failed")
            .lines()
            .collect::<Vec<_>>()[1..],
        [
            "Run ./test.sh",
            "shell: /usr/bin/bash -e {0}",
            "starting servers",
            "test three ... FAILED",
            "        FAIL [   0.008s] (2/2) app five",
            "     Summary [   0.010s] 2 tests run: 1 passed, 1 failed",
            "> Task :lib:compileKotlin",
            "w: flag is old",
            "> Task :app:test",
            "CartTest > total() FAILED",
            "BUILD FAILED in 6s",
            "Fetched 65.8 kB in 1s (81 kB/s)",
            "Setting up mysql-server (8.0.4) ...",
            "dpkg: error processing package mysql-server (--configure):",
            "reading sources... [ 67%] api/cart",
            "Extension error: no such module",
            "/docs/a.rst: document is referenced in multiple toctrees: ['x', 'y'], selecting: y <- a, b",
            "/docs/c.rst: document is referenced in multiple toctrees: ['x', 'z'], selecting: z <- c",
            "[INFO] Building jar: /app/core/target/shop-core-1.0.jar",
            "[INFO] Tests are skipped.",
            "[INFO] --- surefire:3.5.6:test (default-test) @ shop-cart ---",
            "[INFO] Running com.acme.CartTest",
            "[ERROR] com.acme.CartTest.total -- Time elapsed: 0.1 s <<< FAILURE!",
            "[INFO] Reactor Summary for Shop 1.0:",
            "[INFO] Shop Cart .......................... FAILURE [  3.936 s]",
            "[INFO] 1 modules SUCCESS, 1 SKIPPED",
            "[INFO] BUILD FAILURE",
            "Traceback (most recent call last):",
            "  File \"app.py\", line 9, in main",
            "    load(url)",
            "    ^^^^^^^^^",
            "  File \"app.py\", line 4, in load",
            "    raise LoadError(url)",
            "LoadError: one",
            "E   Traceback (most recent call last):",
            "E     [3 lines as in an earlier traceback]",
            "E     File \"app.py\", line 4, in load",
            "E       raise LoadError(url)",
            "E   LoadError: two",
            "running `cargo check --features fs` on app (2/3)",
            "warning: method `is_enabled` is never used",
            "running `cargo check --features net` on app (3/3)",
            "main.go:3:2: Error return value is not checked (errcheck)",
            "addlicense -check -v .",
            "2026/12/22 21:37:23 cmd/main.go: no license",
            "Starting evaluation of codeql/B.ql.",
            "Oops! A fatal internal error occurred.",
            "    ✖ total() (0.2 seconds) 1 issue(s)",
            "    app_test.go:3: want 1, got 2",
            "--- FAIL: TestSeven (0.00s)",
            "FAIL\texample.com/app\t0.012s",
            "printed between two packages ×3",
            "(tapas: omitted what 1 passed test printed; -run NAME shows it)",
            "=== RUN   TestCutOff",
            "##[error]Process completed with exit code 1.",
        ]
    );

    // Turbo's task names hide the reports, and a test can run a second tool.
    let tasks = [
        "##[group]Run pnpm test",
        "##[endgroup]",
        "web:test: cache miss, executing 1f759d2147c4251e",
        "web:test: ✔ adds (0.1ms)",
        "web:test:  Test Files  1 passed (1)",
        "web:test:       Tests  1 passed (1)",
        "web:test: ✖ totals (0.2ms)",
        "web:test: ℹ tests 2",
        "web:test: ℹ pass 1",
        "web:test: ℹ fail 1",
        " Tasks:    0 successful, 1 total",
        "##[error]Process completed with exit code 1.",
    ];
    assert_eq!(
        shown(&job(&tasks), b"--log-failed")
            .lines()
            .collect::<Vec<_>>()[1..],
        [
            "Run pnpm test",
            "web:test:",
            " Test Files  1 passed (1)",
            "      Tests  1 passed (1)",
            "✖ totals (0.2ms)",
            "ℹ tests 2",
            "ℹ pass 1",
            "ℹ fail 1",
            " Tasks:    0 successful, 1 total",
            "##[error]Process completed with exit code 1.",
        ]
    );

    // Without an error there is nothing that tells which step failed.
    let log = job(&[&checkout[..], &cleanup].concat());
    assert!(shown(&log, b"--log-failed").contains("HEAD is now at 62863c7"));
}

#[test]
fn gh_run_view_keeps_the_file_and_line_of_annotations() {
    let view = concat!(
        "X main CI · 123\n\nJOBS\nX lint in 3s (ID 9)\n",
        "✓ build in 5s (ID 1)\n  ✓ Set up\n  ✓ Run\n\nANNOTATIONS\n",
        "X unused variable\nlint: src/main.rs#14\n\n",
        "X unused variable\nlint: src/lib.rs#2\n\n",
        "- Runners are busy.\n\n- Wait.\nlint: .github#1\n\n",
    );
    let argv = [&b"gh"[..], b"run", b"view", b"123"];
    let output = infra::dispatch_streams_argv(&argv, view.as_bytes(), b"", 0, false).unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        concat!(
            "X main CI · 123\nJOBS\nX lint in 3s (ID 9)\n",
            "✓ build in 5s (ID 1)\n  ✓ 2 steps passed\nANNOTATIONS\n",
            "X unused variable  [×2: lint: src/main.rs#14, lint: src/lib.rs#2]\n",
            "- Runners are busy.\n- Wait.  [lint: .github#1]\n",
        )
    );
}

#[test]
fn gh_extended_list_and_json_routes_keep_actionable_facts() {
    let search = fixture("gh_search_repos.txt");
    let output =
        infra::dispatch_streams_argv(&[b"gh", b"search", b"repos"], &search, b"", 0, false)
            .unwrap();
    assert!(contains(
        &output.stdout,
        b"cli/cli\tGitHub's official command-line tool"
    ));
    assert!(contains(
        &output.stdout,
        b"sharkdp/fd\tA simple, fast alternative to find"
    ));
    assert!(!contains(&output.stdout, b"                       "));

    let empty_field = b"A  B  C\n1     3\n";
    let output =
        infra::dispatch_streams_argv(&[b"gh", b"search", b"repos"], empty_field, b"", 0, false)
            .unwrap();
    assert_eq!(output.stdout, b"A\tB\tC\n1\t\t3\n");

    let embedded_spaces =
        b"TITLE          NUMBER  STATE\nTitle with  internal spaces  #1      OPEN\n";
    let output =
        infra::dispatch_streams_argv(&[b"gh", b"issue", b"list"], embedded_spaces, b"", 0, false)
            .unwrap();
    assert_eq!(
        output.stdout,
        b"TITLE\tNUMBER\tSTATE\nTitle with  internal spaces\t#1\tOPEN\n"
    );

    let search_embedded = concat!(
        "REPO         DESCRIPTION  STARS  LANGUAGE  UPDATED\n",
        "repo         A description with a very long sequence of words and an embedded  gap at end  42  Rust  2026-08-01T00:00:00Z\n",
    );
    let output = infra::dispatch_streams_argv(
        &[b"gh", b"search", b"repos"],
        search_embedded.as_bytes(),
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(
        output.stdout,
        concat!(
            "REPO\tDESCRIPTION\tSTARS\tLANGUAGE\tUPDATED\n",
            "repo\tA description with a very long sequence of words and an embedded  gap at end\t42\tRust\t2026-08-01T00:00:00Z\n",
        )
        .as_bytes()
    );

    let releases = fixture("gh_release_list.txt");
    let output =
        infra::dispatch_streams_argv(&[b"gh", b"release", b"list"], &releases, b"", 0, false)
            .unwrap();
    assert!(contains(&output.stdout, b"Tapas 0.2.0\tLatest\tv0.2.0"));
    assert!(contains(&output.stdout, b"v0.1.0-rc.1"));

    let issues = fixture("gh_issue_list.txt");
    let output =
        infra::dispatch_streams_argv(&[b"gh", b"issue", b"list"], &issues, b"", 0, false).unwrap();
    assert!(contains(
        &output.stdout,
        b"Preserve actionable output for gh search\t#42\tOPEN\tnkootstra"
    ));
    assert!(contains(&output.stdout, b"#41\tOPEN\tagent"));
}

#[test]
fn gh_machine_and_custom_output_stays_byte_exact() {
    let json = fixture("gh_api.json");

    for argv in [
        &[b"gh".as_slice(), b"api", b"repos/nkootstra/tapas"][..],
        &[
            b"gh".as_slice(),
            b"repo",
            b"view",
            b"--json",
            b"nameWithOwner",
        ][..],
    ] {
        let output = infra::dispatch_streams_argv(argv, &json, b"", 0, false).unwrap();
        assert_eq!(output.stdout, json, "{argv:?}");
        assert_eq!(output.evidence, EvidenceClass::ByteExact, "{argv:?}");
    }

    let jq_output = b"nkootstra/tapas\n";
    let output = infra::dispatch_streams_argv(
        &[
            b"gh",
            b"api",
            b"repos/nkootstra/tapas",
            b"--jq",
            b".nameWithOwner",
        ],
        jq_output,
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(output.stdout, jq_output);
    assert_eq!(output.evidence, EvidenceClass::ByteExact);
}

#[test]
fn gh_issue_view_compacts_only_framing_and_preserves_content_bytes() {
    let input = concat!(
        "title:\tWhitespace-sensitive report\n",
        "state:\tOPEN\n",
        "author:\tcontributor\n",
        "labels:\tbug\n",
        "comments:\t1\n",
        "assignees:\t\n",
        "number:\t42\n",
        "--\n",
        "## Body\n",
        "\n",
        "    let value =  one +  two;\n",
        "\n",
        "author:\tmaintainer\n",
        "association:\tmember\n",
        "edited:\tfalse\n",
        "status:\tnone\n",
        "--\n",
        "Keep  the  two spaces.\n",
        "\n",
        "```text\n",
        "  indented  code\n",
        "```\n",
    );
    let expected = concat!(
        "#42 OPEN Whitespace-sensitive report\n",
        "author:\tcontributor\n",
        "labels:\tbug\n",
        "comments:\t1\n",
        "## Body\n",
        "\n",
        "    let value =  one +  two;\n",
        "\n",
        "author:\tmaintainer\n",
        "association:\tmember\n",
        "edited:\tfalse\n",
        "status:\tnone\n",
        "--\n",
        "Keep  the  two spaces.\n",
        "\n",
        "```text\n",
        "  indented  code\n",
        "```\n",
    );
    let stderr = b"warning: cached result\n";
    let output = infra::dispatch_streams_argv(
        &[b"gh", b"issue", b"view", b"42", b"--comments"],
        input.as_bytes(),
        stderr,
        0,
        false,
    )
    .unwrap();
    assert_eq!(output.stdout, expected.as_bytes());
    assert_eq!(output.stderr, stderr);
    assert_eq!(output.evidence, EvidenceClass::FactComplete);
}

#[test]
fn gh_dedicated_routes_fail_closed_on_unknown_shapes_and_failures() {
    type Case<'a> = (&'a [&'a [u8]], &'a [u8], i32);
    let cases: &[Case<'_>] = &[
        (
            &[b"gh", b"pr", b"view", b"1"],
            b"title without metadata\n",
            0,
        ),
        (
            &[b"gh", b"issue", b"view", b"1"],
            b"title:\tMissing separator\n",
            0,
        ),
        (
            &[b"gh", b"pr", b"checks", b"1"],
            b"not\ta\tcheck\trow\textra\n",
            0,
        ),
        (&[b"gh", b"run", b"list"], b"NAME  VALUE\nrun   one\n", 0),
        (
            &[b"gh", b"pr", b"list"],
            b"123\tAdd feature\tfeature-branch\tOPEN\n",
            0,
        ),
        (
            &[b"gh", b"run", b"list"],
            b"STATUS TITLE WORKFLOW BRANCH EVENT ID ELAPSED AGE\n",
            1,
        ),
    ];
    let stderr = b"diagnostic\n";
    for (argv, stdout, exit_code) in cases {
        let output = infra::dispatch_streams_argv(argv, stdout, stderr, *exit_code, false).unwrap();
        assert_eq!(
            output,
            StreamFilterOutput::new(stdout.to_vec(), stderr.to_vec(), EvidenceClass::ByteExact),
            "{argv:?}",
        );
    }
}

#[test]
fn gh_detail_routes_preserve_failures_and_fold_repetition() {
    let view = fixture("gh_pr_view.txt");
    let output =
        infra::dispatch_streams_argv(&[b"gh", b"pr", b"view", b"67"], &view, b"", 0, false)
            .unwrap();
    assert!(output.stdout.starts_with(b"#67 MERGED feat(wrapper):"));
    assert!(contains(&output.stdout, b"author:\tnkootstra"));
    assert!(!contains(&output.stdout, b"labels:\t"));
    assert!(contains(&output.stdout, b"## What"));

    let checks = fixture("gh_pr_checks_pending.txt");
    let output =
        infra::dispatch_streams_argv(&[b"gh", b"pr", b"checks", b"67"], &checks, b"", 8, false)
            .unwrap();
    assert!(output.stdout.starts_with(b"6 checks: 3 pass, 3 pending\n"));
    assert!(contains(&output.stdout, b"Greptile Review\tpending"));
    assert!(!contains(&output.stdout, b"fmt-check\tpass"));

    let run = fixture("gh_run_view_failed.txt");
    let output = infra::dispatch_streams_argv(
        &[b"gh", b"run", b"view", b"27368462904"],
        &run,
        b"",
        1,
        false,
    )
    .unwrap();
    assert!(contains(
        &output.stdout,
        "JOBS\n✓ 3 passed: test (ubuntu-latest), test (macos-latest), fmt-check\n".as_bytes()
    ));
    assert!(contains(&output.stdout, "  ✓ 7 steps passed\n".as_bytes()));
    assert!(contains(&output.stdout, b"X Enforce release size cap"));
    assert!(contains(
        &output.stdout,
        b"X binary size 328152 exceeds release cap 327680"
    ));
    assert_eq!(
        output
            .stdout
            .windows(b"Node.js 20 actions are deprecated".len())
            .filter(|window| *window == b"Node.js 20 actions are deprecated")
            .count(),
        1,
    );
}

#[test]
fn acli_table_and_view_fixtures_match_the_pinned_contract() {
    let search = fixture("acli_jira_workitem_search.txt");
    let output = infra::dispatch_streams_argv(
        &[
            b"acli",
            b"jira",
            b"workitem",
            b"search",
            b"--jql",
            b"project = EXAMPLE",
        ],
        &search,
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(
        output.stdout,
        concat!(
            "TYPE KEY ASSIGNEE PRIORITY STATUS SUMMARY\n",
            "Task EXAMPLE-101 Ada Example Medium In Progress Anonymized sample work item\n",
            "Bug EXAMPLE-102 Unassigned High To Do Consectetur adipiscing elit sed\n",
            "Story EXAMPLE-103 Linus Example Low Done Eiusmod tempor incididunt ut labore\n",
            "Sub-task EXAMPLE-104 Grace Example Medium In Review Ut enim ad minim veniam\n",
        )
        .as_bytes(),
    );

    let page = fixture("acli_confluence_page_view.txt");
    let output = infra::dispatch_streams_argv(
        &[b"acli", b"confluence", b"page", b"view"],
        &page,
        b"",
        0,
        false,
    )
    .unwrap();
    assert!(contains(&output.stdout, b"ID: 100000001"));
    assert!(contains(
        &output.stdout,
        b"Body:\nAnonymized sample page body"
    ));
    assert!(contains(
        &output.stdout,
        b"Labels: lorem, ipsum, anonymized"
    ));
    assert!(contains(&output.stdout, b"\nDuis aute irure"));
}

#[test]
fn acli_json_is_minified_without_changing_its_data() {
    let input = fixture("acli_jira_workitem_search_json.txt");
    let output = infra::dispatch_streams_argv(
        &[b"acli", b"jira", b"workitem", b"search", b"--json"],
        &input,
        b"",
        0,
        false,
    )
    .unwrap();

    assert_eq!(
        output.stdout,
        b"[{\"key\":\"EXAMPLE-101\",\"fields\":{\"summary\":\"Anonymized sample work item\",\"status\":{\"name\":\"In Progress\"},\"assignee\":{\"displayName\":\"Ada Example\"}}},{\"key\":\"EXAMPLE-102\",\"fields\":{\"summary\":\"Consectetur adipiscing elit sed\",\"status\":{\"name\":\"To Do\"},\"assignee\":null}}]\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn exact_lossless_failures_and_unknown_shapes_are_byte_exact() {
    let stdout = b"raw \xff\n";
    let stderr = b"err \xfe\n";
    for (argv, exit_code, lossless) in [
        (
            &[b"kubectl".as_slice(), b"get", b"pods", b"-ojson"][..],
            0,
            false,
        ),
        (
            &[b"docker".as_slice(), b"ps", b"--format", b"{{.ID}}"][..],
            0,
            false,
        ),
        (&[b"gh".as_slice(), b"pr", b"list"][..], 1, false),
        (
            &[b"acli".as_slice(), b"jira", b"workitem", b"search"][..],
            1,
            false,
        ),
        (&[b"curl".as_slice(), b"-v", b"url"][..], 0, true),
    ] {
        assert_eq!(
            infra::dispatch_streams_argv(argv, stdout, stderr, exit_code, lossless).unwrap(),
            StreamFilterOutput::new(stdout.to_vec(), stderr.to_vec(), EvidenceClass::ByteExact,),
        );
    }
    assert!(infra::dispatch_streams_argv(&[], stdout, stderr, 0, false).is_err());
}

#[test]
fn helm_human_read_routes_compact_and_exact_forms_fail_closed() {
    let list = fixture("helm_list.txt");
    let compact = infra::dispatch_streams_argv(&[b"helm", b"list"], &list, b"", 0, false).unwrap();
    assert_eq!(compact.evidence, EvidenceClass::PotentiallyLossy);
    assert_eq!(
        compact.stdout,
        concat!(
            "NAME NAMESPACE REVISION UPDATED STATUS CHART APP VERSION\n",
            "api default 3 2026-08-10 12:00:00.000000 +0200 CEST deployed api-1.2.3 1.2.3\n",
            "worker jobs 1 2026-08-10 12:01:00.000000 +0200 CEST failed worker-0.4.0 0.4.0\n",
        )
        .as_bytes()
    );

    let history = fixture("helm_history.txt");
    let compact =
        infra::dispatch_streams_argv(&[b"helm", b"history", b"api"], &history, b"", 0, false)
            .unwrap();
    assert_eq!(compact.evidence, EvidenceClass::PotentiallyLossy);
    assert_eq!(
        compact.stdout,
        concat!(
            "REVISION UPDATED STATUS CHART APP VERSION DESCRIPTION\n",
            "1 Sun Aug 10 10:00:00 2026 superseded api-1.0.0 1.0.0 Install complete\n",
            "2 Sun Aug 10 11:00:00 2026 deployed api-1.2.3 1.2.3 Upgrade complete\n",
        )
        .as_bytes()
    );

    let terminated = infra::dispatch_streams_argv(
        &[b"helm", b"list", b"--", b"--output=json"],
        &list,
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(terminated.evidence, EvidenceClass::ByteExact);

    for argv in [
        &[b"helm".as_slice(), b"list", b"--output=json"][..],
        &[b"helm".as_slice(), b"get", b"manifest", b"api"][..],
        &[b"helm".as_slice(), b"status", b"api", b"--show-resources"][..],
        &[b"helm".as_slice(), b"upgrade", b"api", b"chart"][..],
        &[b"helm".as_slice(), b"unknown"][..],
    ] {
        let output = infra::dispatch_streams_argv(argv, &list, b"", 0, false).unwrap();
        assert_eq!(output.evidence, EvidenceClass::ByteExact, "{argv:?}");
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

#[test]
fn log_compaction_keeps_date_labels_and_standalone_timestamps() {
    let output = infra::dispatch_streams_argv(
        &[b"docker", b"logs", b"api"],
        b"2026-08-01-schema migrated\n2026-08-02-schema migrated\n2026-08-02 10:00:00\n2026-08-02T10:00:00Z-error failed\n2026-08-02T10:00:00.123+02:00 ready\n2026-08-02 10:00:00,456+0200 ready\n2026-08-02T10:00:00+02 ready\n2026-08-02T08:00:01Z ready\n",
        b"", 0, false,
    ).unwrap();
    assert_eq!(output.stdout, "2026-08-01-schema migrated\n2026-08-02-schema migrated\n2026-08-02 10:00:00\n2026-08-02T10:00:00Z-error failed\n2026-08-02T10:00:00+02:00 ready ×4 until 2026-08-02T08:00:01Z\n".as_bytes());
}

#[test]
fn repeated_postgres_lines_are_counted_although_each_has_its_own_process() {
    let line = |time: &str, text: &str| format!("2026-12-25 {time}.721 UTC {text}\n");
    let log = [
        line("10:00:05", "[232] FATAL:  role \"root\" does not exist"),
        line("10:00:15", "[239] FATAL:  role \"root\" does not exist"),
        line("10:00:25", "[240] FATAL:  role \"root\" does not exist"),
        line("10:00:26", "[61] ERROR:  relation \"carts\" does not exist"),
        // Not a level, so the number can matter.
        line("10:00:27", "[1] shard ready"),
        line("10:00:27", "[2] shard ready"),
    ]
    .concat();
    let run = |argv: &[&[u8]], input: &str| {
        let output = infra::dispatch_streams_argv(argv, input.as_bytes(), b"", 0, false).unwrap();
        String::from_utf8(output.stdout).unwrap()
    };
    assert_eq!(
        run(&[b"docker", b"logs", b"db"], &log),
        concat!(
            "2026-12-25 10:00:05 UTC [232] FATAL:  role \"root\" does not exist ×3 until 10:00:25 [240]\n",
            "10:00:26 [61] ERROR:  relation \"carts\" does not exist\n",
            "2026-12-25 10:00:27 UTC [1] shard ready\n",
            "10:00:27 UTC [2] shard ready\n",
        )
    );

    // A job log can hold any text, so only repeated lines with a time change.
    let job: String = format!("retry\nretry\n{log}")
        .lines()
        .map(|line| format!("test\tStop containers\t2026-12-25T10:01:00.1000000Z {line}\n"))
        .collect();
    assert_eq!(
        run(&[b"gh", b"run", b"view", b"1", b"--log"], &job),
        concat!(
            "== test / Stop containers 2026-12-25T10:01:00Z\n",
            "retry\nretry\n",
            "2026-12-25 10:00:05.721 UTC [232] FATAL:  role \"root\" does not exist ×3 until 10:00:25 [240]\n",
            "2026-12-25 10:00:26.721 UTC [61] ERROR:  relation \"carts\" does not exist\n",
            "2026-12-25 10:00:27.721 UTC [1] shard ready\n",
            "2026-12-25 10:00:27.721 UTC [2] shard ready\n",
        )
    );
}

#[test]
fn gh_run_log_shows_what_several_jobs_print_once() {
    let failure = [
        "error: method `is_enabled` is never used",
        "  --> src/tracing.rs:81:12",
        "note: the lint level is defined here, in the attributes of the crate itself",
        "  --> src/lib.rs:12:5, which denies the warnings that are on by default",
        "error: could not compile `app` (lib) due to 1 previous error",
    ];
    let log = |job: &str, second: i32, first: &str| {
        std::iter::once(first)
            .chain(failure)
            .map(|line| format!("{job}\tCheck\t2026-12-24T23:14:0{second}.1000000Z {line}\n"))
            .collect::<String>()
    };
    let input = [
        log("linux", 1, "Compiling"),
        log("macos", 2, "Compiling"),
        // Its last lines differ from the ones above.
        log("windows", 3, "Finished").replace("due to 1", "due to 2"),
    ]
    .concat();
    let argv = [&b"gh"[..], b"run", b"view", b"1", b"--log"];
    let output = infra::dispatch_streams_argv(&argv, input.as_bytes(), b"", 0, false).unwrap();
    let failure = failure.join("\n");
    let windows = failure.replace("due to 1", "due to 2");
    let (first, _) = windows.split_once('\n').unwrap();
    let last = windows.lines().last().unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!(
            "== linux / Check 2026-12-24T23:14:01Z\nCompiling\n{failure}\n\
             == macos / Check 2026-12-24T23:14:02Z\nCompiling\n  [then the same 5 lines as above]\n\
             == windows / Check 2026-12-24T23:14:03Z\nFinished\n{first}\n\
             \x20 [then the same 3 lines as above]\n{last}\n"
        )
    );
}

#[test]
fn dependabot_log_keeps_failed_requests_and_processes_and_every_message() {
    let row =
        |text: &str| format!("Dependabot\tUNKNOWN STEP\t2026-12-24T23:41:07.0000000Z {text}\n");
    let log: String = [
        "updater | 2026/12/24 23:41:30 INFO <job_18> Job definition: {\"job\":{\"command\":\"version\",\"existing-pull-requests\":[{\"dependencies\":[1]}],\"experiments\":{\"a\":true},\"source\":\"x\"}}",
        "  proxy | 2026/12/24 23:41:31 [002] GET https://index.example/rake",
        "2026/12/24 23:41:31 [002] 200 https://index.example/rake",
        "  proxy | 2026/12/24 23:41:31 [003] GET https://index.example/private",
        "  proxy | 2026/12/24 23:41:31 [003] 403 https://index.example/private",
        "updater | 2026/12/24 23:41:32 INFO <job_18> Started process PID: 9 with command: {} git clone {}",
        "updater | 2026/12/24 23:41:32 INFO <job_18> Process PID: 9 completed with status: pid 9 exit 0",
        "updater | 2026/12/24 23:41:32 INFO <job_18> Started process PID: 10 with command: {} ruby run.rb {}",
        "2026/12/24 23:41:33 INFO <job_18> Process PID: 10 completed with status: pid 10 exit 1",
        "updater | 2026/12/24 23:41:33 INFO <job_18> Started process PID: 11 with command: {} bundle lock {}",
        "updater | 2026/12/24 23:41:33 INFO <job_18> Total execution time: 0.74 seconds",
        "updater | 2026/12/24 23:41:33 ERROR <job_18> Error while updating rbs",
        "+-----+--------+",
        "| rbs |    no  |",
        "+-----+--------+",
    ]
    .into_iter()
    .map(row)
    .collect();
    let output = infra::dispatch_streams_argv(
        &[b"gh".as_slice(), b"run", b"view", b"1", b"--log-failed"],
        log.as_bytes(),
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "\
== Dependabot / UNKNOWN STEP 2026-12-24T23:41:07Z
Job definition: {\"job\":{\"command\":\"version\",\"existing-pull-requests\":…,\"experiments\":…,\"source\":\"x\"}}
[003] 403 https://index.example/private
Started process PID: 10 with command: {} ruby run.rb {}
Process PID: 10 completed with status: pid 10 exit 1
Started process PID: 11 with command: {} bundle lock {}
ERROR Error while updating rbs
| rbs | no |
"
    );
}
