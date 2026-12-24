use tapas::filters::{EvidenceClass, FilterOutput, StreamFilterOutput, test_tools};
mod common;
use common::fixture;

#[test]
fn cargo_test_pipe_filter_matches_the_pinned_oracle() {
    let input = fixture("cargo_test_failing.txt");
    let expected = concat!(
        "test tests::div_by_zero ... FAILED\n",
        "test tests::edge_overflow ... FAILED\n",
        "---- tests::div_by_zero stdout ----\n",
        "thread 'tests::div_by_zero' panicked at src/lib.rs:42:9:\n",
        "attempt to divide by zero\n",
        "---- tests::edge_overflow stdout ----\n",
        "thread 'tests::edge_overflow' panicked at src/lib.rs:58:13:\n",
        "assertion `left == right` failed\n",
        "  left: 2147483647\n",
        " right: -2147483648\n",
        "res 3p 2f 0.01s\n",
        "error: test failed, to rerun pass `--lib`\n",
    );

    assert!(test_tools::matches(&input));
    assert_eq!(
        test_tools::apply_matched(&input).unwrap(),
        FilterOutput::new(expected.as_bytes().to_vec(), EvidenceClass::FactComplete)
    );
}

#[test]
fn jest_pipe_filter_matches_the_pinned_oracle() {
    let input = fixture("jest_failing.txt");
    let expected = concat!(
        "FAIL  src/components/Button.test.tsx\n",
        "Button component\n",
        "✗ renders with uppercase label (12 ms)\n",
        "● Button component › renders with uppercase label\n",
        "expect(received).toBe(expected) // Object.is equality\n",
        "Expected: \"Submit\"\n",
        "Received: \"submit\"\n",
        "> 14 |     expect(screen.getByText('Submit')).toBeInTheDocument();\n",
        "|            ^\n",
        "15 |   });\n",
        "16 | });\n",
        "at Object.<anonymous> (src/components/Button.test.tsx:14:12)\n",
        "FAIL  src/api/client.test.ts\n",
        "client\n",
        "✗ handles 401 (88 ms)\n",
        "● client › handles 401\n",
        "Error: Network timeout after 5000ms\n",
        "at fetchJson (src/api/client.ts:42:11)\n",
        "at async handleLogin (src/api/client.ts:58:3)\n",
        "Test Suites: 2 failed, 3 passed, 5 total\n",
        "Tests:       2 failed, 15 passed, 17 total\n",
    );

    assert_eq!(
        test_tools::apply_matched(&input).unwrap(),
        FilterOutput::new(expected.as_bytes().to_vec(), EvidenceClass::FactComplete)
    );
}

#[test]
fn jest_and_vitest_keep_failure_locations_but_not_dependency_frames() {
    let input = concat!(
        " FAIL  src/a.test.ts > math > adds\n",
        "AssertionError: expected 1 to be 2 // Object.is equality\n",
        "\n",
        " \u{276f} src/a.test.ts:4:13\n",
        "\n",
        "  \u{25cf} other\n",
        "\n",
        "    Error: boom\n",
        "\n",
        "      at run (src/other.ts:9:2)\n",
        "      at Object.<anonymous> (node_modules/jest-circus/build/utils.js:298:28)\n",
        "      at node:internal/process/task_queues:95:5\n",
        "\n",
        "Tests:       2 failed, 1 passed, 3 total\n",
    );
    let output = test_tools::apply_matched(input.as_bytes()).unwrap();
    assert_eq!(
        String::from_utf8(output.bytes).unwrap(),
        concat!(
            "FAIL  src/a.test.ts > math > adds\n",
            "AssertionError: expected 1 to be 2 // Object.is equality\n",
            "\u{276f} src/a.test.ts:4:13\n",
            "\u{25cf} other\n",
            "Error: boom\n",
            "at run (src/other.ts:9:2)\n",
            "Tests:       2 failed, 1 passed, 3 total\n",
        )
    );
}

#[test]
fn mocha_pipe_filter_matches_the_pinned_oracle() {
    let input = fixture("mocha_failing.txt");
    let expected = concat!(
        "1) divides by zero\n",
        "\n",
        "\n",
        "1 passing (4ms)\n",
        "1 failing\n",
        "1) math\n",
        "       divides by zero:\n",
        "\n",
        "      AssertionError [ERR_ASSERTION]: Expected values to be strictly equal:\n",
        "\n",
        "Infinity !== 0\n",
        "\n",
        "      + expected - actual\n",
        "\n",
        "      -Infinity\n",
        "      +0\n",
        "\n",
        "      at Context.<anonymous> (test/mocha.test.cjs:4:46)\n",
        "      at process.processImmediate (node:internal/timers:485:21)\n",
        "\n",
        "\n",
    );

    assert_eq!(
        test_tools::apply_matched(&input).unwrap(),
        FilterOutput::new(expected.as_bytes().to_vec(), EvidenceClass::FactComplete)
    );
}

#[test]
fn node_test_pipe_filter_matches_the_pinned_oracle() {
    let input = fixture("node_test_failing.txt");
    let expected = concat!(
        "not ok 2 - divides by zero\n",
        "  ---\n",
        "  duration_ms: 0.796\n",
        "  type: 'test'\n",
        "  location: '/tmp/smll-node-test/node.test.cjs:8:1'\n",
        "  failureType: 'testCodeFailure'\n",
        "  error: |-\n",
        "    Expected values to be strictly equal:\n",
        "\n",
        "    Infinity !== 0\n",
        "\n",
        "  code: 'ERR_ASSERTION'\n",
        "  name: 'AssertionError'\n",
        "  expected: 0\n",
        "  actual: Infinity\n",
        "  operator: 'strictEqual'\n",
        "  stack: |-\n",
        "    TestContext.<anonymous> (/tmp/smll-node-test/node.test.cjs:9:10)\n",
        "    Test.runInAsyncScope (node:async_hooks:214:14)\n",
        "    Test.run (node:internal/test_runner/test:1047:25)\n",
        "    Test.processPendingSubtests (node:internal/test_runner/test:744:18)\n",
        "    Test.postRun (node:internal/test_runner/test:1173:19)\n",
        "    Test.run (node:internal/test_runner/test:1101:12)\n",
        "    async startSubtestAfterBootstrap (node:internal/test_runner/harness:296:3)\n",
        "  ...\n",
        "1..2\n",
        "# tests 2\n",
        "# suites 0\n",
        "# pass 1\n",
        "# fail 1\n",
        "# cancelled 0\n",
        "# skipped 0\n",
        "# todo 0\n",
        "# duration_ms 47.74925\n",
    );

    assert_eq!(
        test_tools::apply_matched(&input).unwrap(),
        FilterOutput::new(expected.as_bytes().to_vec(), EvidenceClass::FactComplete)
    );
}

#[test]
fn tsc_pipe_filter_matches_the_pinned_oracle() {
    let input = fixture("tsc_errors.txt");
    let expected = concat!(
        "src/api/client.ts:42:5 TS2322: Type 'string' is not assignable to type 'number'.\n",
        "src/api/client.ts:58:12 TS2339: Property 'data' does not exist on type 'Response'.\n",
        "src/components/Button.tsx:15:7 TS2345: Argument of type 'undefined' is not assignable to parameter of type 'string'.\n",
        "src/utils/format.ts:8:3 TS7006: Parameter 'x' implicitly has an 'any' type.\n",
        "src/utils/format.ts:14:10 TS2304: Cannot find name 'Decimal'.\n",
        "Found 5 errors in 3 files.\n",
    );

    assert_eq!(
        test_tools::apply_matched(&input).unwrap(),
        FilterOutput::new(expected.as_bytes().to_vec(), EvidenceClass::FactComplete)
    );
}

#[test]
fn tsc_keeps_distinct_messages_with_a_shared_code_and_prefix() {
    let mut input = Vec::new();
    for (index, suffix) in ["'alpha'.", "'beta'.", "'gamma'."].iter().enumerate() {
        input.extend_from_slice(
            format!(
                "src/f{index}.ts:1:1 - error TS2322: Type 'VeryLongExampleTypeName' is not assignable to type {suffix}\n"
            )
            .as_bytes(),
        );
    }
    input.extend_from_slice(b"Found 3 errors in 3 files.\n");

    let output =
        test_tools::dispatch_streams_argv(&[b"tsc", b"--noEmit"], &input, b"", 2, false).unwrap();
    let text = String::from_utf8(output.stdout).expect("UTF-8 tsc output");

    assert!(text.contains("'alpha'."), "{text}");
    assert!(text.contains("'beta'."), "{text}");
    assert!(text.contains("'gamma'."), "{text}");
    assert_eq!(output.evidence, EvidenceClass::FactComplete);
}

#[test]
fn tsc_collapses_only_exact_duplicate_diagnostics() {
    let mut input = Vec::new();
    for index in 0..3 {
        input.extend_from_slice(
            format!(
                "src/f{index}.ts:1:1 - error TS2322: Type 'string' is not assignable to type 'number'.\n"
            )
            .as_bytes(),
        );
    }
    input.extend_from_slice(b"Found 3 errors in 3 files.\n");

    let output =
        test_tools::dispatch_streams_argv(&[b"tsc", b"--noEmit"], &input, b"", 2, false).unwrap();
    let text = String::from_utf8(output.stdout).expect("UTF-8 tsc output");

    assert!(text.contains("TS2322 x3"), "{text}");
    assert_eq!(
        text.matches("Type 'string' is not assignable").count(),
        1,
        "{text}"
    );
}

#[test]
fn go_test_pipe_filter_matches_the_pinned_oracle() {
    let input = fixture("go_test_v.txt");
    let expected = concat!(
        "math_test.go:42: divide(10, 0) panic expected but got 0\n",
        "--- FAIL: TestDivide (0.00s)\n",
        "math_test.go:58: sqrt(-1) = 0, want NaN\n",
        "--- FAIL: TestSqrt (0.00s)\n",
        "FAIL\tgithub.com/example/math\t0.012s\n",
    );

    assert_eq!(
        test_tools::apply_matched(&input).unwrap(),
        FilterOutput::new(expected.as_bytes().to_vec(), EvidenceClass::FactComplete)
    );
}

#[test]
fn pytest_preserves_trailing_equals_in_exception_messages() {
    let input = b"E       ValueError: expected prefix=\n\ntest_sum.py:2: ValueError\n==== short test summary info ====\nFAILED test_sum.py::test_token - ValueError: expected prefix=\n== 1 failed in 0.01s ==\n";
    let output = test_tools::apply_matched(input).unwrap();
    assert_eq!(
        String::from_utf8(output.bytes).unwrap(),
        "E       ValueError: expected prefix=\ntest_sum.py:2: ValueError\nFAILED test_sum.py::test_token - ValueError: expected prefix=\n1 failed in 0.01s\n"
    );
}

#[test]
fn pytest_keeps_failure_locations_after_blank_lines() {
    let mut input = fixture("pytest_failing.txt");
    input.extend_from_slice(b"\nlib.py:7: DeprecationWarning: obsolete API\n");
    let expected = concat!(
        "test session starts\n",
        "platform darwin -- Python 3.12.0, pytest-8.0.0, pluggy-1.4.0\n",
        "rootdir: /Users/x/proj\n",
        "configfile: pyproject.toml\n",
        "plugins: anyio-4.2.0, cov-4.1.0\n",
        "collected 8 items\n",
        "test_login_flow\n",
        ">       assert resp.status_code == 200\n",
        "E       assert 401 == 200\n",
        "E        +  where 401 = <Response [401]>.status_code\n",
        "tests/test_api.py:24: AssertionError\n",
        "test_rate_limit\n",
        ">       assert limiter.is_throttled()\n",
        "E       assert False\n",
        "E        +  where False = <bound method Limiter.is_throttled of <RateLimiter>>()\n",
        "tests/test_api.py:48: AssertionError\n",
        "FAILED tests/test_api.py::test_login_flow - assert 401 == 200\n",
        "FAILED tests/test_api.py::test_rate_limit - assert False\n",
        "2 failed, 6 passed in 0.43s\n",
    );

    assert_eq!(
        test_tools::apply_matched(&input).unwrap(),
        FilterOutput::new(expected.as_bytes().to_vec(), EvidenceClass::FactComplete)
    );
}

#[test]
fn cargo_summary_distinguishes_ignored_tests_from_an_empty_selection() {
    let report = concat!(
        "test result: ok. 0 passed; 0 failed; 1 ignored; 0 measured; 12 filtered out; finished in 0.01s\n",
        "test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 13 filtered out; finished in 0.02s\n",
    );
    let output = test_tools::apply_matched(report.as_bytes()).unwrap();
    assert_eq!(
        output.bytes,
        b"res 0p 0f 1 ignored 12 filtered out 0.01s\nres 0p 0f 13 filtered out 0.02s\n"
    );
}

#[test]
fn cargo_test_stream_dispatch_compacts_nonzero_actionable_output() {
    let input = fixture("cargo_test_failing.txt");
    let expected = test_tools::apply_matched(&input).unwrap();

    assert_eq!(
        test_tools::dispatch_streams_argv(&[b"cargo", b"test"], &input, b"", 101, false,).unwrap(),
        tapas::filters::StreamFilterOutput::new(
            expected.bytes,
            Vec::new(),
            EvidenceClass::FactComplete,
        )
    );
}

#[test]
fn cargo_test_compacts_both_streams_and_keeps_whole_failure_reports() {
    let stdout = concat!(
        "\nrunning 3 tests\n",
        "test tests::good ... ok\n",
        "test tests::slow ... ignored, needs a network\n",
        "test tests::wrong ... FAILED\n",
        "\nfailures:\n\n",
        "---- tests::wrong stdout ----\n",
        "running 2 tests\n",
        "test inner ... ok\n",
        "failures:\n",
        "    printed by the test\n",
        "thread 'tests::wrong' panicked at src/lib.rs:3:5:\n",
        "one\ntwo\nthree\nfour\nfive\n",
        "note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace\n",
        "\n\nfailures:\n    tests::wrong\n",
        "\ntest result: FAILED. 1 passed; 1 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.01s\n",
    );
    let stderr = concat!(
        "   Compiling demo v0.1.0 (/demo)\n",
        "warning: function `unused` is never used\n",
        " --> src/lib.rs:1:4\n",
        "    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.13s\n",
        "     Running unittests src/lib.rs (target/debug/deps/demo-8326a0c2f4f6dd2c)\n",
        "error: test failed, to rerun pass `--lib`\n",
        "\nCaused by:\n",
        "  process didn't exit successfully: `demo` (signal: 6, SIGABRT)\n",
    );

    let output = test_tools::dispatch_streams_argv(
        &[b"cargo", b"test"],
        stdout.as_bytes(),
        stderr.as_bytes(),
        101,
        false,
    )
    .unwrap();

    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        concat!(
            "test tests::wrong ... FAILED\n",
            "---- tests::wrong stdout ----\n",
            "running 2 tests\n",
            "test inner ... ok\n",
            "failures:\n",
            "    printed by the test\n",
            "thread 'tests::wrong' panicked at src/lib.rs:3:5:\n",
            "one\ntwo\nthree\nfour\nfive\n",
            "res 1p 1f 1 ignored 0.01s\n",
        )
    );
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        concat!(
            "warning: function `unused` is never used\n",
            " --> src/lib.rs:1:4\n",
            "error: test failed, to rerun pass `--lib`\n",
            "Caused by:\n",
            "  process didn't exit successfully: `demo` (signal: 6, SIGABRT)\n",
        )
    );
}

#[test]
fn cargo_test_keeps_a_long_report_and_lines_that_only_resemble_progress() {
    let mut printed = String::from(concat!(
        "  Running migrations failed\n",
        "  Downloading fixtures failed: 403\n",
        "test result: upload rejected\n",
    ));
    for index in 0..300 {
        printed.push_str(&format!("line {index}\n"));
    }
    let report = format!(
        "running 1 test\n{printed}test result: FAILED. 0 passed; 1 failed; finished in 0.01s\n"
    );

    let output = test_tools::apply_matched(report.as_bytes()).unwrap();

    assert_eq!(
        String::from_utf8(output.bytes).unwrap(),
        format!("{printed}res 0p 1f 0.01s\n")
    );
}

#[test]
fn cargo_test_keeps_the_failure_list_when_nothing_else_names_the_tests() {
    let report = concat!(
        "\nrunning 2 tests\n..\n",
        "failures:\n\nfailures:\n    tests::silent\n",
        "\ntest result: FAILED. 1 passed; 1 failed; 0 ignored; finished in 0.01s\n",
    );
    let output = test_tools::apply_matched(report.as_bytes()).unwrap();
    assert_eq!(
        String::from_utf8(output.bytes).unwrap(),
        "failures:\n    tests::silent\nres 1p 1f 0.01s\n"
    );
}

#[test]
fn passing_report_is_compacted_beside_text_on_the_other_stream() {
    let report = b"ok  \texample.com/a\t0.1s\n";
    let notes = b"go: downloading example.com/b v1.0.0\n";
    let run = |exit_code| {
        test_tools::dispatch_streams_argv(&[b"go", b"test"], report, notes, exit_code, false)
            .unwrap()
    };

    let passed = run(0);
    assert_eq!(passed.stdout, b"all tests passed\n");
    assert_eq!(passed.stderr, notes);

    let failed = run(1);
    assert_eq!(failed.stdout, report);
    assert_eq!(failed.stderr, notes);
}

#[test]
fn stream_dispatch_routes_direct_and_script_test_runners() {
    let cases: &[(&[&[u8]], &str)] = &[
        (&[b"jest"], "jest_failing.txt"),
        (&[b"vitest"], "jest_failing.txt"),
        (&[b"mocha"], "mocha_failing.txt"),
        (&[b"node", b"--test"], "node_test_failing.txt"),
        (&[b"tsc", b"--noEmit"], "tsc_errors.txt"),
        (&[b"go", b"test", b"-v"], "go_test_v.txt"),
        (&[b"pytest", b"-v"], "pytest_failing.txt"),
        (&[b"npm", b"test"], "jest_failing.txt"),
        (&[b"pnpm", b"test"], "mocha_failing.txt"),
        (&[b"yarn", b"test"], "jest_failing.txt"),
        (&[b"bun", b"test"], "node_test_failing.txt"),
    ];

    for &(argv, fixture_name) in cases {
        let input = fixture(fixture_name);
        let expected = test_tools::apply_matched(&input).unwrap();
        let output = test_tools::dispatch_streams_argv(argv, b"", &input, 1, false).unwrap();
        assert!(output.stdout.is_empty(), "argv {argv:?}");
        assert_eq!(output.stderr, expected.bytes, "argv {argv:?}");
        assert_eq!(
            output.evidence,
            EvidenceClass::FactComplete,
            "argv {argv:?}"
        );
    }
}

#[test]
fn stderr_only_test_output_stays_on_stderr() {
    let input = fixture("pytest_failing.txt");
    let expected = test_tools::apply_matched(&input).unwrap();

    assert_eq!(
        test_tools::dispatch_streams_argv(&[b"pytest", b"-v"], b"", &input, 1, false).unwrap(),
        tapas::filters::StreamFilterOutput::new(
            Vec::new(),
            expected.bytes,
            EvidenceClass::FactComplete,
        ),
    );
}

#[test]
fn test_truncation_notice_names_tapas_raw_mode() {
    let mut input = Vec::new();
    for index in 0..201 {
        input.extend_from_slice(format!("--- FAIL: Test{index} (0.00s)\n").as_bytes());
    }
    input.extend_from_slice(b"FAIL\texample.com/a\t0.1s\n");

    let output =
        test_tools::dispatch_streams_argv(&[b"go", b"test"], &input, b"", 1, false).unwrap();

    assert!(
        output
            .stdout
            .windows(b"(tapas: omitted ".len())
            .any(|window| window == b"(tapas: omitted ")
    );
    assert!(
        output
            .stdout
            .windows(b"rerun with tapas --raw".len())
            .any(|window| window == b"rerun with tapas --raw")
    );
}

#[test]
fn stream_dispatch_preserves_lossless_queries_and_unknown_shapes_byte_exact() {
    let jest = fixture("jest_failing.txt");
    let stderr = b"\xffdiagnostic\n";
    let cases: &[(&[&[u8]], bool)] = &[
        (&[b"jest", b"--help"], false),
        (&[b"pytest", b"--collect-only"], false),
        (&[b"tsc", b"--showConfig"], false),
        (&[b"jest"], true),
    ];
    for &(argv, lossless) in cases {
        assert_eq!(
            test_tools::dispatch_streams_argv(argv, &jest, stderr, 1, lossless).unwrap(),
            tapas::filters::StreamFilterOutput::new(
                jest.clone(),
                stderr.to_vec(),
                EvidenceClass::ByteExact,
            ),
            "argv {argv:?} lossless {lossless}",
        );
    }

    let unknown_stdout = b"not a recognized test report \xff\n";
    let unknown_stderr = b"raw \xfe\n";
    assert_eq!(
        test_tools::dispatch_streams_argv(
            &[b"cargo", b"test"],
            unknown_stdout,
            unknown_stderr,
            1,
            false,
        )
        .unwrap(),
        tapas::filters::StreamFilterOutput::new(
            unknown_stdout.to_vec(),
            unknown_stderr.to_vec(),
            EvidenceClass::ByteExact,
        )
    );
    assert_eq!(
        test_tools::dispatch_streams_argv(&[], b"", b"", 0, false),
        Err(tapas::filters::FilterError::InvalidInput)
    );
}

#[test]
fn parsers_preserve_arbitrary_diagnostic_bytes_and_fail_open_on_unknown_input() {
    let tsc = b"src/a.ts:1:1 - error TS2322: bad \xff byte\nFound 1 error.\n";
    assert_eq!(
        test_tools::apply_matched(tsc).unwrap(),
        FilterOutput::new(
            b"src/a.ts:1:1 TS2322: bad \xff byte\nFound 1 error.\n".to_vec(),
            EvidenceClass::FactComplete,
        )
    );

    let malformed_tsc = b"error TSbroken \xfe\n";
    assert_eq!(
        test_tools::apply_matched(malformed_tsc).unwrap(),
        FilterOutput::new(malformed_tsc.to_vec(), EvidenceClass::FactComplete)
    );
    assert_eq!(
        test_tools::apply_matched(b"unrelated \xff bytes\n"),
        Err(tapas::filters::FilterError::InvalidInput)
    );
}

#[test]
fn pipe_dispatch_uses_the_pinned_first_match_order() {
    let overlapping = b"running 1 test\ntest x ... FAILED\ntest result: FAILED. 0 passed; 1 failed; finished in 0.1s\nTest Suites: 1 failed, 1 total\n";
    let output = test_tools::apply_matched(overlapping).unwrap();

    assert_eq!(output.evidence, EvidenceClass::FactComplete);
    assert_eq!(
        String::from_utf8(output.bytes).unwrap(),
        "test x ... FAILED\nres 0p 1f 0.1s\nTest Suites: 1 failed, 1 total\n"
    );
}

#[test]
fn ctest_and_playwright_routes_require_known_finite_human_modes() {
    let ctest = fixture("ctest_success.txt");
    let ctest_output = test_tools::dispatch_streams_argv(
        &[b"ctest", b"--output-on-failure"],
        &ctest,
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(ctest_output.evidence, EvidenceClass::PotentiallyLossy);
    assert_eq!(
        ctest_output.stdout,
        b"100% tests passed, 0 tests failed out of 2\nTotal Test time (real) =   0.03 sec\n"
    );

    let playwright = fixture("playwright_list_success.txt");
    for reporter in [b"list".as_slice(), b"line", b"dot"] {
        let argv = [b"playwright".as_slice(), b"test", b"--reporter", reporter];
        let output = test_tools::dispatch_streams_argv(&argv, &playwright, b"", 0, false).unwrap();
        assert_eq!(
            output.evidence,
            EvidenceClass::PotentiallyLossy,
            "{reporter:?}"
        );
        assert_eq!(
            output.stdout,
            b"Running 2 tests using 2 workers\n2 passed (1.2s)\n"
        );
    }

    for argv in [
        &[b"ctest".as_slice(), b"-N"][..],
        &[b"ctest".as_slice(), b"--output-junit", b"results.xml"][..],
        &[b"playwright".as_slice(), b"test"][..],
        &[b"playwright".as_slice(), b"test", b"--reporter=json"][..],
        &[b"playwright".as_slice(), b"test", b"--list"][..],
    ] {
        let input: &[u8] = if argv[0] == b"ctest" {
            &ctest
        } else {
            &playwright
        };
        let output = test_tools::dispatch_streams_argv(argv, input, b"raw\n", 0, false).unwrap();
        assert_eq!(output.evidence, EvidenceClass::ByteExact, "{argv:?}");
    }

    let terminator = test_tools::dispatch_streams_argv(
        &[
            b"playwright",
            b"test",
            b"--reporter=line",
            b"--",
            b"--reporter=json",
        ],
        &playwright,
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(terminator.evidence, EvidenceClass::PotentiallyLossy);

    let failed = b"1) checkout > rejects invalid card\nerror: expected decline\ntrace detail\n";
    let output = test_tools::dispatch_streams_argv(
        &[b"playwright", b"test", b"--reporter=line"],
        b"",
        failed,
        1,
        false,
    )
    .unwrap();
    assert_eq!(output.evidence, EvidenceClass::ByteExact);
    assert_eq!(output.stderr, failed);
}

#[test]
fn cargo_nextest_run_preserves_failure_body_location_and_summary() {
    let input = concat!(
        "    Finished test [unoptimized + debuginfo] target(s) in 0.10s\n",
        "    Starting 2 tests across 1 binary\n",
        "        PASS [   0.01s] core::tests::adds\n",
        "        FAIL [   0.02s] core::tests::subtracts\n",
        "  stdout ───\n",
        "assertion failed: left == right\n",
        "  left: 3\n",
        " right: 2\n",
        "  stderr ───\n",
        "thread 'core::tests::subtracts' panicked at src/lib.rs:19:9\n",
        "────────────\n",
        "     Summary [   0.03s] 2 tests run: 1 passed, 1 failed, 0 skipped\n",
        "        FAIL [   0.02s] core::tests::subtracts\n",
    );
    let expected = concat!(
        "        FAIL [   0.02s] core::tests::subtracts\n",
        "  stdout ───\n",
        "assertion failed: left == right\n",
        "  left: 3\n",
        " right: 2\n",
        "  stderr ───\n",
        "thread 'core::tests::subtracts' panicked at src/lib.rs:19:9\n",
        "────────────\n",
        "     Summary [   0.03s] 2 tests run: 1 passed, 1 failed, 0 skipped\n",
        "        FAIL [   0.02s] core::tests::subtracts\n",
    );

    for argv in [
        &[b"cargo".as_slice(), b"nextest", b"run"][..],
        &[b"nextest".as_slice(), b"run"][..],
    ] {
        let output =
            test_tools::dispatch_streams_argv(argv, input.as_bytes(), b"", 101, false).unwrap();
        assert_eq!(output.stdout, expected.as_bytes(), "{argv:?}");
        assert_eq!(output.evidence, EvidenceClass::FactComplete, "{argv:?}");
    }
}

#[test]
fn cargo_nextest_run_preserves_timeout_body_location_and_summary() {
    let input = concat!(
        "    Starting 1 tests across 1 binary\n",
        "     TIMEOUT [   1.00s] core::tests::hangs\n",
        "  stdout ───\n",
        "last message before timeout\n",
        "────────────\n",
        "     Summary [   1.01s] 1 test run: 0 passed, 1 failed\n",
        "     TIMEOUT [   1.00s] core::tests::hangs\n",
    );
    let expected = &input["    Starting 1 tests across 1 binary\n".len()..];

    for argv in [
        &[b"cargo".as_slice(), b"nextest", b"run"][..],
        &[b"nextest".as_slice(), b"run"][..],
    ] {
        let output =
            test_tools::dispatch_streams_argv(argv, input.as_bytes(), b"", 100, false).unwrap();
        assert_eq!(output.stdout, expected.as_bytes(), "{argv:?}");
        assert_eq!(output.evidence, EvidenceClass::FactComplete, "{argv:?}");
    }
}

#[test]
fn nextest_preserves_terminal_failure_status_bodies() {
    for status in [
        "FAIL + LEAK",
        "XFAIL",
        "LEAK-FAIL",
        "SIGSEGV",
        "ABORT SIG 11",
        "ABORT",
        "FLKY-FL 2/2",
        "TRY 2 FL+LK",
        "TRY 2 XFAIL",
        "TRY 2 ABORT",
        "TRY 2 SIG 11",
        "TRY 2 LKFAIL",
        "TRY 2 TMT",
    ] {
        let input = format!(
            "Starting 1 tests across 1 binary\n{status} [ 1.00s] core::tests::fails\nactionable failure detail\nSummary [ 1.01s] 1 test run: 0 passed, 1 failed\n"
        );
        let expected = &input["Starting 1 tests across 1 binary\n".len()..];

        let output = test_tools::dispatch_streams_argv(
            &[b"cargo", b"nextest", b"run"],
            input.as_bytes(),
            b"",
            100,
            false,
        )
        .unwrap();
        assert_eq!(output.stdout, expected.as_bytes(), "{status}");
        assert_eq!(output.evidence, EvidenceClass::FactComplete, "{status}");
    }
}

#[test]
fn rspec_progress_and_documentation_preserve_failures_and_summaries() {
    let progress = concat!(
        ".F\n\n",
        "Failures:\n\n",
        "  1) Calculator subtracts\n",
        "     Failure/Error: expect(result).to eq(2)\n",
        "       expected: 2\n",
        "            got: 3\n",
        "     # ./spec/calculator_spec.rb:12:in `block (2 levels) in <top (required)>'\n\n",
        "Finished in 0.01 seconds (files took 0.08 seconds to load)\n",
        "2 examples, 1 failure\n\n",
        "Failed examples:\n\n",
        "rspec ./spec/calculator_spec.rb:11 # Calculator subtracts\n",
    );
    let expected = &progress[4..];
    let output = test_tools::dispatch_streams_argv(
        &[b"rspec", b"--format", b"progress"],
        b"",
        progress.as_bytes(),
        7,
        false,
    )
    .unwrap();
    assert_eq!(output.stderr, expected.as_bytes());
    assert_eq!(output.evidence, EvidenceClass::FactComplete);

    let documentation = concat!(
        "Calculator\n",
        "  adds\n",
        "  subtracts (FAILED - 1)\n\n",
        "Failures:\n\n",
        "  1) Calculator subtracts\n",
        "     Failure/Error: raise 'wrong result'\n",
        "     RuntimeError:\n",
        "       wrong result\n",
        "     # ./spec/calculator_spec.rb:12\n\n",
        "Finished in 0.02 seconds\n",
        "2 examples, 1 failure\n",
    );
    let expected = &documentation[documentation.find("Failures:").unwrap()..];
    let output = test_tools::dispatch_streams_argv(
        &[b"rspec", b"-f", b"documentation"],
        documentation.as_bytes(),
        b"",
        1,
        false,
    )
    .unwrap();
    assert_eq!(output.stdout, expected.as_bytes());
}

#[test]
fn rspec_errors_outside_examples_are_preserved() {
    let stderr = concat!(
        "An error occurred while loading ./spec/example_spec.rb.\n",
        "Failure/Error: require \"missing_dependency\"\n",
        "LoadError:\n",
        "  cannot load such file -- missing_dependency\n",
        "# ./spec/example_spec.rb:1\n",
        "Finished in 0.0001 seconds (files took 0.1 seconds to load)\n",
        "0 examples, 0 failures, 1 error occurred outside of examples\n",
    );

    let output =
        test_tools::dispatch_streams_argv(&[b"rspec"], b"", stderr.as_bytes(), 1, false).unwrap();

    assert_eq!(
        output,
        StreamFilterOutput::new(
            Vec::new(),
            stderr.as_bytes().to_vec(),
            EvidenceClass::ByteExact
        )
    );
}

#[test]
fn dotnet_test_compacts_recognized_diagnostics_and_summary_on_either_stream() {
    let failure = fixture("dotnet_test_failed.txt");
    let expected_start = failure
        .windows(b"[xUnit.net ".len())
        .position(|window| window == b"[xUnit.net ")
        .unwrap();
    let expected = &failure[expected_start..];
    let output =
        test_tools::dispatch_streams_argv(&[b"dotnet", b"test"], b"", &failure, 42, false).unwrap();
    assert_eq!(output.stderr, expected);
    assert_eq!(output.evidence, EvidenceClass::FactComplete);

    let stdout = concat!(
        "Test run for App.Tests.dll (.NETCoreApp,Version=v8.0)\n",
        "Starting test execution, please wait...\n",
        "Passed!  - Failed: 0, Passed: 8, Skipped: 1, Total: 9, Duration: 30 ms\n",
    );
    let stderr = concat!(
        "[xUnit.net 00:00:00.11] App.Tests.WidgetTests.breaks [FAIL]\n",
        "  Failed App.Tests.WidgetTests.breaks [4 ms]\n",
        "  Error Message:\n",
        "   Expected true but was false\n",
        "  Stack Trace:\n",
        "     at App.Tests.WidgetTests.breaks() in /src/WidgetTests.cs:line 18\n",
    );
    let output = test_tools::dispatch_streams_argv(
        &[b"dotnet", b"test"],
        stdout.as_bytes(),
        stderr.as_bytes(),
        9,
        false,
    )
    .unwrap();
    assert_eq!(
        output.stdout,
        b"Passed!  - Failed: 0, Passed: 8, Skipped: 1, Total: 9, Duration: 30 ms\n"
    );
    assert_eq!(output.stderr, stderr.as_bytes());

    let malformed = b"Passed! Failed: zero, Passed: 8, Total: 8\n";
    assert_eq!(
        test_tools::dispatch_streams_argv(&[b"dotnet", b"test"], malformed, b"", 0, false).unwrap(),
        StreamFilterOutput::passthrough(malformed, b""),
    );
}

#[test]
fn dedicated_test_routes_passthrough_machine_custom_malformed_and_non_utf8_output() {
    type PassthroughCase<'a> = (&'a [&'a [u8]], &'a [u8], &'a [u8]);
    let cases: &[PassthroughCase<'_>] = &[
        (
            &[b"nextest", b"run", b"--message-format=libtest-json-plus"],
            b"{\"type\":\"test\",\"event\":\"ok\"}\n",
            b"",
        ),
        (
            &[b"rspec", b"--format", b"json"],
            b"{\"examples\":[]}\n",
            b"",
        ),
        (
            &[b"dotnet", b"test", b"--logger", b"trx"],
            b"<?xml version=\"1.0\"?><TestRun/>\n",
            b"",
        ),
        (
            &[
                b"playwright",
                b"test",
                b"--reporter=line",
                b"--reporter=json",
            ],
            b"Running 2 tests using 2 workers\n2 passed (1.2s)\n",
            b"",
        ),
        (
            &[b"playwright", b"test", b"--reporter=line"],
            b"Running an unknown number of tests\n2 passed (1.2s)\n",
            b"",
        ),
        (
            &[b"cargo", b"nextest", b"run"],
            b"    Starting 1 tests across 1 binary\n\xff    Summary [0.1s] 1 tests run: 1 passed\n",
            b"diagnostic\xfe\n",
        ),
    ];

    for &(argv, stdout, stderr) in cases {
        let output = test_tools::dispatch_streams_argv(argv, stdout, stderr, 23, false).unwrap();
        assert_eq!(output.stdout, stdout, "{argv:?}");
        assert_eq!(output.stderr, stderr, "{argv:?}");
        assert_eq!(output.evidence, EvidenceClass::ByteExact, "{argv:?}");
    }
}

#[test]
fn incomplete_test_reports_are_not_claimed_as_passing() {
    type Case<'a> = (&'a [&'a [u8]], i32, &'a [u8]);
    let cases: &[Case] = &[
        (
            &[b"pytest"],
            5,
            b"============================= test session starts ==============================\ncollected 0 items\n============================ no tests ran in 0.01s ============================\n",
        ),
        (
            &[b"pytest"],
            2,
            b"============================= test session starts ==============================\ncollected 3 items\n\n============================ KeyboardInterrupt ============================\n",
        ),
        (&[b"cargo", b"test"], 101, b"running 1 test\n"),
        (&[b"go", b"test"], 1, b"=== RUN   TestHangs\n"),
        (
            &[b"jest"],
            1,
            b"Test Suites: 1 total\nTest Files 1 total\n",
        ),
    ];

    for &(argv, exit_code, input) in cases {
        assert_eq!(
            test_tools::dispatch_streams_argv(argv, b"", input, exit_code, false).unwrap(),
            StreamFilterOutput::new(Vec::new(), input.to_vec(), EvidenceClass::ByteExact),
            "argv {argv:?}",
        );
    }
}

#[test]
fn passing_summary_with_nonzero_exit_is_preserved() {
    let input = b"===== 1 passed in 0.01s =====\n";

    assert_eq!(
        test_tools::dispatch_streams_argv(&[b"pytest"], input, b"", 1, false).unwrap(),
        StreamFilterOutput::new(input.to_vec(), Vec::new(), EvidenceClass::ByteExact),
    );
}

#[test]
fn explicit_test_success_summaries_still_compact() {
    let cases: &[(&[&[u8]], &[u8])] = &[
        (&[b"pytest"], b"===== 2 passed in 0.01s =====\n"),
        (
            &[b"go", b"test"],
            b"ok  \tgithub.com/example/math\t0.012s\n",
        ),
        (&[b"jest"], b"Tests:       3 passed, 3 total\n"),
    ];

    for &(argv, input) in cases {
        let output = test_tools::dispatch_streams_argv(argv, input, b"", 0, false).unwrap();
        assert_eq!(output.stdout, b"all tests passed\n", "argv {argv:?}");
        assert_eq!(output.stderr, Vec::<u8>::new(), "argv {argv:?}");
        assert_eq!(
            output.evidence,
            EvidenceClass::FactComplete,
            "argv {argv:?}"
        );
    }

    let cargo = test_tools::dispatch_streams_argv(
        &[b"cargo", b"test"],
        b"test result: ok. 1 passed; 0 failed; 0 ignored; finished in 0.01s\n",
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(cargo.stdout, b"res 1p 0f 0.01s\n");
    assert_eq!(cargo.evidence, EvidenceClass::FactComplete);
}

#[test]
fn pipe_mode_preserves_incomplete_test_reports() {
    let input = b"============================= test session starts ==============================\ncollected 0 items\n============================ no tests ran in 0.01s ============================\n";

    let output = tapas::pipeline::filter_bytes(input);

    assert!(!contains(&output, b"all tests passed"));
    assert!(contains(&output, b"no tests ran"));
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

fn compact_go_test(stdout: &str) -> String {
    let output =
        test_tools::dispatch_streams_argv(&[b"go", b"test"], stdout.as_bytes(), b"", 1, false)
            .expect("go test output with failures is compacted");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn go_test_keeps_build_errors() {
    let compacted = compact_go_test(concat!(
        "# example.com/shop [example.com/shop.test]\n",
        "./cart_test.go:14:2: undefined: applyDiscount\n",
        "./cart_test.go:21:9: cannot use \"3\" (untyped string constant) as int value\n",
        "FAIL\texample.com/shop [build failed]\n",
        "FAIL\n",
    ));

    assert_eq!(
        compacted,
        concat!(
            "# example.com/shop [example.com/shop.test]\n",
            "./cart_test.go:14:2: undefined: applyDiscount\n",
            "./cart_test.go:21:9: cannot use \"3\" (untyped string constant) as int value\n",
            "FAIL\texample.com/shop [build failed]\n",
        )
    );
}

#[test]
fn go_test_keeps_the_panic_and_the_frames_in_project_code() {
    let compacted = compact_go_test(concat!(
        "--- FAIL: TestTotal (0.00s)\n",
        "panic: runtime error: index out of range [5] with length 3 [recovered]\n",
        "\tpanic: runtime error: index out of range [5] with length 3\n",
        "\n",
        "goroutine 18 [running]:\n",
        "testing.tRunner.func1.2({0x1004c5a40, 0x14000126018})\n",
        "\t/usr/local/go/src/testing/testing.go:1632 +0x1bc\n",
        "panic({0x1004c5a40?, 0x14000126018?})\n",
        "\t/usr/local/go/src/runtime/panic.go:791 +0x124\n",
        "example.com/shop.total(...)\n",
        "\t/Users/dev/shop/cart.go:12\n",
        "example.com/shop.TestTotal(0x1400011e9c0?)\n",
        "\t/Users/dev/shop/cart_test.go:9 +0x28\n",
        "testing.tRunner(0x1400011e9c0, 0x1004d2f10)\n",
        "\t/usr/local/go/src/testing/testing.go:1690 +0xe4\n",
        "created by testing.(*T).Run in goroutine 1\n",
        "\t/usr/local/go/src/testing/testing.go:1743 +0x314\n",
        "exit status 2\n",
        "FAIL\texample.com/shop\t0.010s\n",
    ));

    assert_eq!(
        compacted,
        concat!(
            "--- FAIL: TestTotal (0.00s)\n",
            "panic: runtime error: index out of range [5] with length 3 [recovered]\n",
            "panic: runtime error: index out of range [5] with length 3\n",
            "goroutine 18 [running]:\n",
            "example.com/shop.total(...)\n",
            "/Users/dev/shop/cart.go:12\n",
            "example.com/shop.TestTotal(0x1400011e9c0?)\n",
            "/Users/dev/shop/cart_test.go:9 +0x28\n",
            "FAIL\texample.com/shop\t0.010s\n",
        )
    );
}

#[test]
fn go_test_keeps_data_race_reports() {
    let compacted = compact_go_test(concat!(
        "==================\n",
        "WARNING: DATA RACE\n",
        "Write at 0x00c000014108 by goroutine 8:\n",
        "  example.com/shop.(*Cart).Add()\n",
        "      /Users/dev/shop/cart.go:30 +0x44\n",
        "\n",
        "Previous read at 0x00c000014108 by goroutine 7:\n",
        "  example.com/shop.(*Cart).Len()\n",
        "      /Users/dev/shop/cart.go:35 +0x30\n",
        "==================\n",
        "--- FAIL: TestConcurrentAdd (0.00s)\n",
        "    testing.go:1490: race detected during execution of test\n",
        "FAIL\n",
        "FAIL\texample.com/shop\t0.021s\n",
    ));

    assert_eq!(
        compacted,
        concat!(
            "WARNING: DATA RACE\n",
            "Write at 0x00c000014108 by goroutine 8:\n",
            "example.com/shop.(*Cart).Add()\n",
            "/Users/dev/shop/cart.go:30 +0x44\n",
            "Previous read at 0x00c000014108 by goroutine 7:\n",
            "example.com/shop.(*Cart).Len()\n",
            "/Users/dev/shop/cart.go:35 +0x30\n",
            "--- FAIL: TestConcurrentAdd (0.00s)\n",
            "testing.go:1490: race detected during execution of test\n",
            "FAIL\texample.com/shop\t0.021s\n",
        )
    );
}

#[test]
fn verbose_pytest_passes_do_not_crowd_out_failures() {
    let input = format!(
        "==== test session starts ====\ncollecting ... collected 302 items\n\n\
         test_a.py::test_first FAILED [  0%]\n{}\
         test_a.py::test_last FAILED [100%]\n\n\
         ==== FAILURES ====\n___ test_first ___\nE   recorded output\ntest_a.py::test_error PASSED [100%]\nE   expected 42\n\ntest_a.py:3: AssertionError\n\
         ___ test_last ___\nE   got 7\n\ntest_a.py:9: AssertionError\n\
         ==== 2 failed, 300 passed in 0.21s ====\n",
        "test_a.py::test_error_handling \x1b[32mPASSED\x1b[0m    [ 50%]\n".repeat(300)
    );
    let output =
        test_tools::dispatch_streams_argv(&[b"pytest", b"-v"], input.as_bytes(), b"", 1, false)
            .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(!text.contains("test_error_handling") && !text.contains("omitted"));
    assert!(text.contains("test_a.py::test_error PASSED [100%]"));
    assert!(text.contains("expected 42\ntest_a.py:3: AssertionError"));
    assert!(text.contains("got 7\ntest_a.py:9: AssertionError"));
    assert!(text.ends_with("2 failed, 300 passed in 0.21s\n"));
}

#[test]
fn pytest_keeps_source_locations_for_successive_setup_errors() {
    let input = b"==== test session starts ====\n==== ERRORS ====\n___ ERROR at setup of test_one ___\nfile test_a.py, line 1\nE   fixture 'db' not found\n\n___ ERROR at setup of test_two ___\nfile test_a.py, line 4\nE   fixture 'db' not found\n";
    let output = test_tools::apply_matched(input).unwrap();
    let text = String::from_utf8(output.bytes).unwrap();
    assert!(
        text.contains("ERROR at setup of test_one\nfile test_a.py, line 1\n"),
        "{text}"
    );
    assert!(
        text.contains("ERROR at setup of test_two\nfile test_a.py, line 4\n"),
        "{text}"
    );
}

#[test]
fn pytest_does_not_replace_mixed_results_or_warnings_with_a_clean_pass() {
    for summary in [
        "1 passed, 1 skipped in 0.02s",
        "1 deselected, 1 passed in 0.02s",
        "1 passed, 1 xfailed in 0.02s",
        "1 passed, 1 warning in 0.02s",
        "1 passed in 0.02s, 1 warning remains",
    ] {
        let input = format!(
            "===== test session starts =====\ncollected 2 items\n\n===== {summary} =====\n"
        );
        let output =
            test_tools::dispatch_streams_argv(&[b"pytest"], input.as_bytes(), b"", 0, false)
                .unwrap();
        assert_eq!(output.stdout, input.as_bytes(), "{summary}");
    }
}

#[test]
fn pytest_shortens_mixed_reports_without_rewriting_warning_details() {
    let details = "platform linux -- Python 3.12, pytest-8.4.2\ncollected 2 items\n\ntest_sum.py .s [100%]\n\n";
    let warning = "test_sum.py::test_warning\n  test_sum.py:7: UserWarning: ERROR status=\n    warnings.warn(msg)\n\n===== short test summary info =====\nSKIPPED [1] test_sum.py:10: offline fixture\n";
    let counts = "1 passed, 1 skipped, 1 warning in 61.00s (0:01:01)";
    let input = format!(
        "===== test session starts =====\n{details}===== warnings summary =====\n{warning}===== {counts} =====\n"
    );
    let plugin = b"\x1b[33mCI warning: upload incomplete\x1b[0m";
    for stderr in [b"".as_slice(), plugin] {
        let output = test_tools::dispatch_streams_argv(
            &[b"pytest", b"-rs"],
            input.as_bytes(),
            stderr,
            0,
            false,
        )
        .unwrap();
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!("{details}warnings summary\n{warning}{counts}\n")
        );
        assert_eq!(output.stderr, stderr);
    }
}

#[test]
fn pytest_colored_warning_is_not_a_traceback() {
    let report = concat!(
        "\x1b[1m===== test session starts =====\x1b[0m\n",
        "platform linux -- Python 3.12\ncollected 2 items\n\n",
        "test_sum.py::test_pass \x1b[32mPASSED\x1b[0m [ 50%]\ntest_sum.py::test_skip SKIPPED (offline) [100%]\n\n",
        "\x1b[33m===== warnings summary =====\x1b[0m\n",
        "test_sum.py::test_warning\n  test_sum.py:7: UserWarning: ERROR status=\ntest_sum.py::example PASSED [100%]\n",
        "\x1b[33m===== \x1b[32m1 passed\x1b[0m, 1 skipped, 1 warning in 0.01s =====\x1b[0m\n",
    );
    let output = test_tools::dispatch_streams_argv(
        &[b"pytest", b"-v", b"--color=yes"],
        report.as_bytes(),
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        concat!(
            "platform linux -- Python 3.12\ncollected 2 items\n\n",
            "test_sum.py::test_skip SKIPPED (offline) [100%]\n\nwarnings summary\n",
            "test_sum.py::test_warning\n  test_sum.py:7: UserWarning: ERROR status=\ntest_sum.py::example PASSED [100%]\n",
            "1 passed, 1 skipped, 1 warning in 0.01s\n",
        )
    );
}

#[test]
fn pytest_does_not_consume_warning_text_as_a_color_code() {
    let report = b"\x1b[1m===== test session starts =====\x1b[0m\nplatform linux\nUserWarning: incomplete escape \x1b[31\nnext line\n===== 1 passed, 1 warning in 0.01s =====\n";
    let output = test_tools::dispatch_streams_argv(&[b"pytest"], report, b"", 0, false).unwrap();
    assert_eq!(output.stdout, report);
}

#[test]
fn pytest_preserves_duration_reports_even_when_configured_outside_argv() {
    for (heading, summary, exit) in [
        ("slowest 1 durations", "1 passed in 0.06s", 0),
        ("slowest durations", "1 failed in 0.06s", 1),
    ] {
        let report =
            format!("===== {heading} =====\n0.05s call     test_fast.py::test_slow\n{summary}\n");
        let output =
            test_tools::dispatch_streams_argv(&[b"pytest"], report.as_bytes(), b"", exit, false)
                .unwrap();
        assert_eq!(output.stdout, report.as_bytes());
    }
}

#[test]
fn pytest_keeps_plugin_output_after_verbose_progress_ends() {
    let plugin = "CI diagnostic: upload incomplete\nci.py::sentinel PASSED [100%]\n";
    for (last, counts) in [
        ("test_a.py::test_two PASSED", "2 passed"),
        (
            "test_a.py::test_two SKIPPED (offline)",
            "1 passed, 1 skipped",
        ),
    ] {
        let report = format!(
            "===== test session starts =====\nplatform linux\ncollected 2 items\n\n\
             test_a.py::test_one PASSED [ 50%]\n{last} [100%]\n{plugin}\n\
             ===== {counts} in 0.01s =====\n"
        );
        for stderr in [b"".as_slice(), b"plugin stderr\n"] {
            let output = test_tools::dispatch_streams_argv(
                &[b"pytest", b"-v"],
                report.as_bytes(),
                stderr,
                0,
                false,
            )
            .unwrap();
            let text = String::from_utf8(output.stdout).unwrap();
            assert!(text.contains(plugin), "{text}");
            assert!(
                text.contains(counts) && !text.contains("test_one"),
                "{text}"
            );
            assert_eq!(output.stderr, stderr);
        }
    }
}

#[test]
fn pytest_preserves_ambiguous_progress_when_more_rows_pass_than_reported() {
    let report = b"===== test session starts =====\nplatform linux\ncollected 1 item\n\n\
        ci.py::example PASSED [ 50%]\ntest_a.py::test_one PASSED [100%]\n\
        ===== 1 passed in 0.01s =====\n";
    let output =
        test_tools::dispatch_streams_argv(&[b"pytest", b"-v"], report, b"CI notice", 0, false)
            .unwrap();
    assert_eq!(output.stdout, report);
}

#[test]
fn pytest_trims_clean_verbose_passes_with_plugin_stderr() {
    let report = b"===== test session starts =====\nplatform linux\ncollected 1 item\n\n\
        test_a.py::test_one PASSED [100%]\n\n===== 1 passed in 0.01s =====\n";
    let stderr = b"ERROR uploading CI artifacts";
    let output =
        test_tools::dispatch_streams_argv(&[b"pytest", b"-v"], report, stderr, 0, false).unwrap();
    assert_eq!(
        output.stdout,
        b"platform linux\ncollected 1 item\n\n\n1 passed in 0.01s\n"
    );
    assert_eq!(output.stderr, stderr);
}

#[test]
fn pytest_keeps_short_clean_summary_for_partial_verbose_progress() {
    for first in [
        "test_a.py::test_one PASSED [ 50%]",
        "test_a.py::test_one hello\nPASSED [ 50%]",
    ] {
        let report = format!(
            "===== test session starts =====\nplatform linux\ncollected 2 items\n\n\
             {first}\ntest_a.py::test_two PASSED [100%]\n\n===== 2 passed in 0.01s =====\n"
        );
        let output = test_tools::dispatch_streams_argv(
            &[b"pytest", b"-v"],
            report.as_bytes(),
            b"",
            0,
            false,
        )
        .unwrap();
        assert_eq!(output.stdout, b"all tests passed\n");
    }
}

#[test]
fn pytest_trims_only_passing_files_and_keeps_plugin_examples_after_progress() {
    let report = b"===== test session starts =====\nplatform linux\ncollected 5 items\n\n\
        tests/test_one.py ...            [ 60%]\ntest_extra.py s.                 [100%]\n\
        example.py ... [100%]\n===== warnings summary =====\ntest_extra.py:3: UserWarning: legacy\n\
        SKIPPED [1] test_extra.py:2: offline\n===== 4 passed, 1 skipped, 1 warning in 0.02s =====\n";
    let output =
        test_tools::dispatch_streams_argv(&[b"pytest", b"-rs"], report, b"CI notice", 0, false)
            .unwrap();
    assert_eq!(
        output.stdout,
        b"platform linux\ncollected 5 items\n\ntest_extra.py s.                 [100%]\n\
        example.py ... [100%]\nwarnings summary\ntest_extra.py:3: UserWarning: legacy\n\
        SKIPPED [1] test_extra.py:2: offline\n4 passed, 1 skipped, 1 warning in 0.02s\n"
    );
    assert_eq!(output.stderr, b"CI notice");
}

#[test]
fn pytest_keeps_file_progress_when_rows_are_ambiguous_or_wrapped() {
    for rows in [
        ".. [100%]",
        "test_a.py . [ 33%]\n.. [100%]",
        "plugin.py ..[100%]",
        "plugin.py .. [ 50%]\ntest_a.py .. [100%]",
        "test_a.py . [ 50%]\n.s [100%]",
        "test_a.py .. [ 50%]\nplugin status [100%]",
    ] {
        let report = format!(
            "===== test session starts =====\nplatform linux\ncollected 3 items\n\n{rows}\n===== 2 passed, 1 skipped in 0.01s =====\n"
        );
        let output =
            test_tools::dispatch_streams_argv(&[b"pytest"], report.as_bytes(), b"", 0, false)
                .unwrap();
        assert!(String::from_utf8(output.stdout).unwrap().contains(rows));
    }
}

#[test]
fn pytest_trims_wrapped_passes_but_keeps_the_file_for_a_later_skip() {
    let report = b"===== test session starts =====\nplatform linux\ncollected 10 items\n\n\
        test_many.py .. [ 20%]\n.... [ 60%]\n.s.. [100%]\n\
        .... [100%]\n===== slowest 1 durations =====\n0.05s call test_many.py::test_slow\n\
        ===== 9 passed, 1 skipped in 0.06s =====\n";
    let output =
        test_tools::dispatch_streams_argv(&[b"pytest"], report, b"CI notice", 0, false).unwrap();
    assert_eq!(
        output.stdout,
        b"platform linux\ncollected 10 items\n\ntest_many.py .. [ 20%]\n.s.. [100%]\n\
        .... [100%]\n===== slowest 1 durations =====\n0.05s call test_many.py::test_slow\n\
        9 passed, 1 skipped in 0.06s\n"
    );
    assert_eq!(output.stderr, b"CI notice");
}

#[test]
fn pytest_preserves_quiet_details_even_when_configured_outside_argv() {
    for details in [
        "===== PASSES =====\n___ test_upload ___\n----- Captured stdout call -----\nsentinel\n",
        "===== short test summary info =====\nPASSED test_ci.py::test_upload\n",
        "CI warning: upload incomplete\n",
        "CI notice\nERROR uploading results\n",
        "..... [100%]\n",
        "\x1b]plugin warning\x07\n",
    ] {
        let report = format!(". [100%]\n{details}1 passed in 0.02s\n");
        let output =
            test_tools::dispatch_streams_argv(&[b"pytest"], report.as_bytes(), b"", 0, false)
                .unwrap();
        assert_eq!(output.stdout, report.as_bytes(), "{details}");
    }
}

#[test]
fn pytest_still_summarizes_quiet_passes_without_details() {
    for progress in [
        ".. [ 50%]\n.. [100%]",
        "....",
        ".... [100%]\r",
        "\x1b[32m....\x1b[0m [100%]",
    ] {
        let report = format!("{progress}\n4 passed in 0.02s\n");
        let output = test_tools::dispatch_streams_argv(
            &[b"pytest", b"-q"],
            report.as_bytes(),
            b"",
            0,
            false,
        )
        .unwrap();
        assert_eq!(output.stdout, b"all tests passed\n");
    }
}

#[test]
fn pytest_trims_verified_quiet_passes_with_plugin_stderr() {
    let details =
        "===== slowest 1 durations =====\n0.02s call test_a.py::test_slow\n4 passed in 0.03s\n";
    let stderr = b"CI warning: upload incomplete";
    for (progress, trim) in [
        (".. [ 50%]\n.. [100%]\n", true),
        (".. [ 50%]\n.s. [100%]\n", false),
        (".. [ 50%]\n. [100%]\n", false),
    ] {
        let report = format!("{progress}{details}");
        let output = test_tools::dispatch_streams_argv(
            &[b"pytest", b"-q"],
            report.as_bytes(),
            stderr,
            0,
            false,
        )
        .unwrap();
        assert_eq!(
            output.stdout,
            if trim { details } else { &report }.as_bytes()
        );
        assert_eq!(output.stderr, stderr);
    }
}

#[test]
fn pytest_trims_only_pass_rows_before_quiet_mixed_details() {
    let details = ".... [100%]\nCI upload incomplete\n===== warnings summary =====\n\
        test_a.py:9: UserWarning: ERROR status=42\n===== slowest 1 durations =====\n\
        0.02s call test_a.py::test_slow\nSKIPPED [1] test_a.py:5: offline\n\
        7 passed, 1 skipped, 1 warning in 0.03s\n";
    let report = format!(".... [ 50%]\n.s [ 75%]\n.. [100%]\n{details}");
    let output = test_tools::dispatch_streams_argv(
        &[b"pytest", b"-q"],
        report.as_bytes(),
        b"CI notice",
        0,
        false,
    )
    .unwrap();
    assert_eq!(output.stdout, format!(".s [ 75%]\n{details}").as_bytes());
    assert_eq!(output.stderr, b"CI notice");
}

#[test]
fn pytest_keeps_ambiguous_quiet_progress() {
    for (rows, exit) in [
        ("... [ 75%]\n.s [100%]", 0),
        (".. [ 50%]\n.s [ 99%]", 0),
        (".. [ 50%]\nplugin message\n.s [100%]", 0),
        (".. [ 50%]\n.s [100%]", 1),
    ] {
        let report = format!("{rows}\n3 passed, 1 skipped in 0.01s\n");
        let output = test_tools::dispatch_streams_argv(
            &[b"pytest", b"-q"],
            report.as_bytes(),
            b"",
            exit,
            false,
        )
        .unwrap();
        assert_eq!(output.stdout, report.as_bytes(), "{rows}");
    }
}
