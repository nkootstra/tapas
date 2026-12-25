use tapas::filters::{EvidenceClass, FilterOutput, StreamFilterOutput, build, test_tools};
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
        "  Button component\n",
        "    ✗ renders with uppercase label (12 ms)\n",
        "● Button component › renders with uppercase label\n",
        "expect(received).toBe(expected) // Object.is equality\n",
        "Expected: \"Submit\"\n",
        "Received: \"submit\"\n",
        "> 14 |     expect(screen.getByText('Submit')).toBeInTheDocument();\n",
        "  at Object.<anonymous> (src/components/Button.test.tsx:14:12)\n",
        "FAIL  src/api/client.test.ts\n",
        "  client\n",
        "    ✗ handles 401 (88 ms)\n",
        "● client › handles 401\n",
        "Error: Network timeout after 5000ms\n",
        "  at fetchJson (src/api/client.ts:42:11)\n",
        "  at async handleLogin (src/api/client.ts:58:3)\n",
        "Test Suites: 2 failed, 3 passed, 5 total\n",
        "Tests:       2 failed, 15 passed, 17 total\n",
    );

    assert_eq!(
        test_tools::apply_matched(&input).unwrap(),
        FilterOutput::new(expected.as_bytes().to_vec(), EvidenceClass::FactComplete)
    );
}

#[test]
fn jest_keeps_whole_failure_reports_and_shows_each_once() {
    let report = |suite: &str| {
        format!(
            concat!(
                "FAIL {}\n",
                "  \u{25cf} cart \u{203a} totals\n",
                "\n",
                "    expect(received).toEqual(expected) // deep equality\n",
                "\n",
                "    - Expected  - 1\n",
                "    + Received  + 1\n",
                "\n",
                "      Object {{\n",
                "    -   \"qty\": 3,\n",
                "\n",
                "    +   \"qty\": 2,\n",
                "      }}\n",
                "\n",
                "       9 |   test('totals', () => {{\n",
                "    > 10 |     expect(cart()).toEqual({{ qty: 3 }});\n",
                "         |                    ^\n",
                "      11 |   }});\n",
                "\n",
                "      at Object.toEqual (cart.test.js:10:20)\n",
                "      at Object.<anonymous> (node_modules/jest-circus/build/utils.js:298:28)\n",
                "      at node:internal/process/task_queues:95:5\n",
                "\n",
                "  \u{25cf} cart \u{203a} custom\n",
                "\n",
                "    first line\n",
                "\n",
                "      12 | detail after a blank line\n",
                "\n",
            ),
            suite
        )
    };
    let totals =
        "Test Suites: 1 failed, 1 passed, 2 total\nTests:       2 failed, 3 passed, 5 total\n";
    let input = format!(
        "PASS ./ok.test.js\n{}Summary of all failing tests\n{}{totals}Snapshots:   0 total\nTime:        0.9 s\nRan all test suites.\n",
        report("shop/cart.test.js"),
        report("./cart.test.js"),
    );
    let expected = format!(
        concat!(
            "FAIL shop/cart.test.js\n",
            "\u{25cf} cart \u{203a} totals\n",
            "expect(received).toEqual(expected) // deep equality\n",
            "- Expected  - 1\n",
            "+ Received  + 1\n",
            "  Object {{\n",
            "-   \"qty\": 3,\n",
            "\n",
            "+   \"qty\": 2,\n",
            "  }}\n",
            "> 10 |     expect(cart()).toEqual({{ qty: 3 }});\n",
            "  at Object.toEqual (cart.test.js:10:20)\n",
            "\u{25cf} cart \u{203a} custom\n",
            "first line\n",
            "  12 | detail after a blank line\n",
            "{}",
        ),
        totals
    );

    let output =
        test_tools::dispatch_streams_argv(&[b"jest"], b"", input.as_bytes(), 1, false).unwrap();
    assert_eq!(String::from_utf8(output.stderr).unwrap(), expected);

    // A report that the summary alone holds is not a repeat.
    let only_in_summary = input.replacen("custom", "other", 1);
    let output = test_tools::apply_matched(only_in_summary.as_bytes()).unwrap();
    assert!(contains(
        &output.bytes,
        b"Summary of all failing tests\nFAIL ./cart"
    ));
}

#[test]
fn vitest_shortens_failures_beside_totals_on_the_other_stream() {
    let stdout = concat!(
        "\n RUN  v5.1.2 /shop\n\n",
        "stdout | cart.test.mjs > totals\ndebug total 30\n\n",
        " \u{276f} cart.test.mjs (2 tests | 1 failed) 10ms\n",
        "     \u{2713} adds 1ms\n",
        "     \u{d7} totals 6ms\n\n",
        " Test Files  1 failed (1)\n",
        "      Tests  1 failed | 1 passed (2)\n",
        "   Start at  23:02:42\n",
        "   Duration  122ms (transform 50%, tests 50%)\n",
    );
    let stderr = concat!(
        "\n\u{23af}\u{23af} Failed Tests 1 \u{23af}\u{23af}\n\n",
        "\u{1b}[41m FAIL \u{1b}[49m cart.test.mjs > totals\n",
        "AssertionError: expected 'a' to be 'b' // Object.is equality\n\n",
        "- Expected\n+ Received\n\n- b\n+ a\n\n",
        " \u{276f} cart.test.mjs:7:20\n",
        "      6|     console.log('debug total', 30);\n",
        "      7|     expect('a').toBe('b');\n",
        "       |                 ^\n",
        "      8|   });\n",
        " \u{276f} node_modules/tinyspy/index.js:7:20\n\n",
        "\u{23af}\u{23af}[1/1]\u{23af}\n\n",
        "\u{23af}\u{23af} Unhandled Errors \u{23af}\u{23af}\n",
    );
    let output = test_tools::dispatch_streams_argv(
        &[b"vitest", b"run"],
        stdout.as_bytes(),
        stderr.as_bytes(),
        1,
        false,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        concat!(
            "stdout | cart.test.mjs > totals\ndebug total 30\n",
            " \u{276f} cart.test.mjs (2 tests | 1 failed) 10ms\n",
            "     \u{d7} totals 6ms\n",
            " Test Files  1 failed (1)\n",
            "      Tests  1 failed | 1 passed (2)\n",
        )
    );
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        concat!(
            " FAIL  cart.test.mjs > totals\n",
            "AssertionError: expected 'a' to be 'b' // Object.is equality\n",
            "- Expected\n+ Received\n- b\n+ a\n",
            " \u{276f} cart.test.mjs:7:20\n",
            "7|     expect('a').toBe('b');\n",
            "\u{23af}\u{23af} Unhandled Errors \u{23af}\u{23af}\n",
        )
    );
}

#[test]
fn passing_vitest_runs_keep_skips_coverage_and_errors() {
    let cases = [
        ("      Tests  2 passed (2)\n", "Tests  2 passed (2)\n"),
        (
            "      Tests  1 passed | 1 skipped (2)\n",
            "Tests  1 passed | 1 skipped (2)\n",
        ),
        (
            "      Tests  2 passed (2)\n     Errors  1 error\n",
            " Test Files  1 passed (1)\n      Tests  2 passed (2)\n     Errors  1 error\n",
        ),
        (
            "      Tests  2 passed (2)\n % Coverage report from v8\n",
            " Test Files  1 passed (1)\n      Tests  2 passed (2)\n % Coverage report from v8\n",
        ),
    ];
    for (totals, expected) in cases {
        let input = format!(
            " RUN  v5.1.2 /shop\n\n \u{2713} a.test.mjs (2 tests) 4ms\n\n Test Files  1 passed (1)\n{totals}"
        );
        let output = test_tools::apply_matched(input.as_bytes()).unwrap();
        assert_eq!(String::from_utf8(output.bytes).unwrap(), expected);
    }
}

#[test]
fn passed_script_keeps_what_its_linter_and_tests_printed() {
    let lint = "/r/a.js\n  3:7  warning  'x' is never used  no-unused-vars\n";
    let command = "> shop@1.0.0 test\n> eslint . && test\n\n";
    let jest = |tree: &str, end: &str| {
        format!(
            "PASS src/a.test.js\n{tree}\nTest Suites: 1 passed, 1 total\n\
             Tests:       2 passed, 2 total\nSnapshots:   0 total\nTime:        0.5 s\n{end}"
        )
    };
    let hung = "A worker process has failed to exit gracefully.\n";
    for (report, expected) in [
        (
            format!(
                "{command}{}",
                jest("  cart\n    \u{2713} adds (2 ms)\n", "")
            ),
            "Tests:       2 passed, 2 total\n".to_owned(),
        ),
        (
            format!(
                "{command}{lint}\n{}",
                jest("  \u{25cb} skipped pays\n", hung)
            ),
            format!(
                "{lint}  \u{25cb} skipped pays\nTest Suites: 1 passed, 1 total\n\
                 Tests:       2 passed, 2 total\n{hung}"
            ),
        ),
        (
            format!(
                "{command}{lint}\n  cart\n    tax\n      \u{2714} adds\ntotal 41\n    \
                 - pays\n\n  1 passing (3ms)\n  1 pending\n"
            ),
            format!("{lint}total 41\n    - pays\n1 passing (3ms)\n1 pending\n"),
        ),
    ] {
        let output =
            test_tools::dispatch_streams_argv(&[b"npm", b"test"], report.as_bytes(), b"", 0, false)
                .unwrap();
        assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
    }
}

#[test]
fn a_filter_that_matches_no_test_keeps_the_skipped_files() {
    for (tool, report, expected) in [
        (
            b"jest".as_slice(),
            "Test Suites: 1 skipped, 0 of 1 total\nTests:       3 skipped, 3 total\n\
             Snapshots:   0 total\nTime:        0.187 s\n\
             Ran all test suites with tests matching \"nothing\".\n",
            "Test Suites: 1 skipped, 0 of 1 total\nTests:       3 skipped, 3 total\n",
        ),
        (
            b"vitest",
            "\n Test Files  1 skipped (1)\n      Tests  3 skipped (3)\n   \
             Start at  16:42:43\n   Duration  92ms\n",
            " Test Files  1 skipped (1)\n      Tests  3 skipped (3)\n",
        ),
    ] {
        let output =
            test_tools::dispatch_streams_argv(&[tool], report.as_bytes(), b"", 0, false).unwrap();
        assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
    }
}

#[test]
fn passing_node_test_keeps_coverage_and_printed_text() {
    let output = test_tools::dispatch_streams_argv(
        &[b"node", b"--test"],
        concat!(
            "TAP version 13\n# debug total\nok 1 - adds\n1..1\n",
            "# tests 1\n# pass 1\n# fail 0\n# cancelled 0\n",
            "# start of coverage report\n",
            "# -----------------------------\n",
            "# file    | line % | uncovered\n",
            "# -----------------------------\n",
            "# cart.js |  41.20 | 3-9\n",
            "# -----------------------------\n",
            "# end of coverage report\n",
        )
        .as_bytes(),
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        concat!(
            "# debug total\n# tests 1\n# pass 1\n# fail 0\n",
            "# start of coverage report\n",
            "# file    | line % | uncovered\n",
            "# cart.js |  41.20 | 3-9\n",
            "# end of coverage report\n",
        )
    );
}

#[test]
fn node_test_keeps_what_a_failing_file_printed() {
    let crash = concat!(
        "TAP version 13\n",
        "# node:internal/modules/cjs/loader:1386\n",
        "# Error: Cannot find module './cart'\n",
        "# Subtest: ok.test.js\n",
        "ok 1 - ok.test.js\n",
        "# Subtest: later\n",
        "ok 2 - later # SKIP\n",
        "  ---\n  duration_ms: 0.1\n  ...\n",
        "# Subtest: cart.test.js\n",
        "not ok 3 - cart.test.js\n",
        "  ---\n  duration_ms: 37.7\n  type: 'test'\n  exitCode: 1\n  ...\n",
        "1..3\n# tests 3\n# pass 1\n# fail 1\n# cancelled 0\n# skipped 1\n# duration_ms 44.9\n",
    );
    let spec = concat!(
        "debug total\n",
        "\u{25b6} cart\n",
        "  \u{2714} adds (0.5ms)\n",
        "  \u{2716} totals (2.1ms)\n",
        "\u{2139} tests 2\n\u{2139} suites 1\n\u{2139} pass 1\n\u{2139} fail 1\n\u{2139} todo 0\n",
        "\n\u{2716} failing tests:\n\n",
        "test at cart.test.js:3:48\n",
        "\u{2716} totals (2.1ms)\n",
        "  Error: first\n  \n    after a blank line\n",
        "      at TestContext.<anonymous> (/shop/cart.test.js:3:196)\n",
        "      at Test.run (node:internal/test_runner/test:1047:25)\n",
        "      at async start (node:internal/test_runner/harness:296:3) {\n",
        "    code: 'ERR_ASSERTION'\n  }\n",
    );
    let run = |input: &str| {
        let output = test_tools::dispatch_streams_argv(
            &[b"node", b"--test"],
            input.as_bytes(),
            b"",
            1,
            false,
        )
        .unwrap();
        String::from_utf8(output.stdout).unwrap()
    };

    assert_eq!(
        run(crash),
        concat!(
            "# node:internal/modules/cjs/loader:1386\n",
            "# Error: Cannot find module './cart'\n",
            "ok 2 - later # SKIP\n",
            "not ok 3 - cart.test.js\n",
            "  ---\n  exitCode: 1\n  ...\n",
            "# tests 3\n# pass 1\n# fail 1\n# skipped 1\n",
        )
    );
    assert_eq!(
        run(spec),
        concat!(
            "debug total\n",
            "  \u{2716} totals (2.1ms)\n",
            "\u{2139} tests 2\n\u{2139} pass 1\n\u{2139} fail 1\n",
            "\u{2716} failing tests:\n",
            "test at cart.test.js:3:48\n",
            "\u{2716} totals (2.1ms)\n",
            "  Error: first\n    after a blank line\n",
            "      at TestContext.<anonymous> (/shop/cart.test.js:3:196)\n",
            "      at async start (node:internal/test_runner/harness:296:3) {\n",
            "    code: 'ERR_ASSERTION'\n  }\n",
        )
    );
}

#[test]
fn mocha_pipe_filter_matches_the_pinned_oracle() {
    let input = fixture("mocha_failing.txt");
    let expected = concat!(
        "  math\n",
        "    1) divides by zero\n",
        "1 passing (4ms)\n",
        "1 failing\n",
        "  1) math\n",
        "       divides by zero:\n",
        "      AssertionError [ERR_ASSERTION]: Expected values to be strictly equal:\n",
        "Infinity !== 0\n",
        "      + expected - actual\n",
        "      -Infinity\n",
        "      +0\n",
        "      at Context.<anonymous> (test/mocha.test.cjs:4:46)\n",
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
        "  location: '/tmp/smll-node-test/node.test.cjs:8:1'\n",
        "  failureType: 'testCodeFailure'\n",
        "  error: |-\n",
        "    Expected values to be strictly equal:\n",
        "    Infinity !== 0\n",
        "  code: 'ERR_ASSERTION'\n",
        "  name: 'AssertionError'\n",
        "  expected: 0\n",
        "  actual: Infinity\n",
        "  operator: 'strictEqual'\n",
        "  stack: |-\n",
        "    TestContext.<anonymous> (/tmp/smll-node-test/node.test.cjs:9:10)\n",
        "  ...\n",
        "# tests 2\n",
        "# pass 1\n",
        "# fail 1\n",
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
        "src/api/client.ts\n",
        "42:5 TS2322: Type 'string' is not assignable to type 'number'.\n",
        "58:12 TS2339: Property 'data' does not exist on type 'Response'.\n",
        "src/components/Button.tsx:15:7 TS2345: Argument of type 'undefined' is not assignable to parameter of type 'string'.\n",
        "src/utils/format.ts\n",
        "8:3 TS7006: Parameter 'x' implicitly has an 'any' type.\n",
        "14:10 TS2304: Cannot find name 'Decimal'.\n",
        "Found 5 errors in 3 files.\n",
    );

    assert_eq!(
        test_tools::apply_matched(&input).unwrap(),
        FilterOutput::new(expected.as_bytes().to_vec(), EvidenceClass::FactComplete)
    );
}

#[test]
fn tsc_shows_a_long_type_once_in_an_error() {
    let props = r#"{ title: string; description: string; onClick: () => void; }"#;
    let card = format!("{props} & CardProps");
    let link = format!("{props} & LinkProps");
    let first = format!("Type '{card}' is not assignable to type 'Shown'.");
    // The types of the second error start alike, so the start cannot tell them apart.
    let second = format!(
        "Type '{card}' is not assignable to type '{link}'.\n  Type '{card}' has no 'href'."
    );
    let input = format!(
        "a.ts(1,2): error TS2322: {first}\n  Property 'id' is missing in type '{card}'.\nb.ts(3,4): error TS2322: {second}\n"
    );
    assert_eq!(
        String::from_utf8(test_tools::apply_matched(input.as_bytes()).unwrap().bytes).unwrap(),
        format!(
            "a.ts:1:2 TS2322: {first}\n  Property 'id' is missing in type '{{ title: string; description: …'.\nb.ts:3:4 TS2322: {second}\n"
        )
    );
}

#[test]
fn tsc_keeps_every_place_and_the_explanation_of_an_error() {
    let plain = concat!(
        "src/a.ts(3,7): error TS2322: Type 'User' is not assignable to type 'Admin'.\n",
        "  Types of property 'zip' are incompatible.\n",
        "    Type 'number' is not assignable to type 'string'.\n",
        "src/a.ts(7,13): error TS2304: Cannot find name 'missing'.\n",
        "src/a.ts(7,22): error TS2304: Cannot find name 'missing'.\n",
        "src/a.ts(9,1): error TS2304: Cannot find name 'other'.\n",
        "src/b (1).ts(3,13): error TS2304: Cannot find name 'missing'.\n",
        "src/c.ts(2,1): error TS2304: Cannot find name 'last'.\n",
        "error TS5023: Unknown compiler option 'x'.\n",
    );
    let compacted = concat!(
        "src/a.ts:7:13, 7:22\n",
        "src/b (1).ts:3:13 TS2304: Cannot find name 'missing'.\n",
        "src/a.ts\n",
        "3:7 TS2322: Type 'User' is not assignable to type 'Admin'.\n",
        "  Types of property 'zip' are incompatible.\n",
        "    Type 'number' is not assignable to type 'string'.\n",
        "9:1 TS2304: Cannot find name 'other'.\n",
        "src/c.ts:2:1 TS2304: Cannot find name 'last'.\n",
        "error TS5023: Unknown compiler option 'x'.\n",
    );
    let pretty = concat!(
        "\x1b[96msrc/a.ts\x1b[0m:\x1b[93m3\x1b[0m:\x1b[93m7\x1b[0m - \x1b[91merror\x1b[0m\x1b[90m TS2741: \x1b[0mProperty 'zip' is missing.\n\n",
        "\x1b[7m3\x1b[0m const v: User = { id: 1 };\n",
        "\x1b[7m \x1b[0m \x1b[91m      ~\x1b[0m\n\n",
        "  \x1b[96msrc/b.ts\x1b[0m:\x1b[93m1\x1b[0m:\x1b[93m51\x1b[0m\n",
        "    \x1b[7m1\x1b[0m export interface User { zip: number }\n",
        "    \x1b[7m \x1b[0m \x1b[96m                        ~~~\x1b[0m\n",
        "    'zip' is declared here.\n\n\n",
        "Found 1 error in src/a.ts:3\n\n",
        "Errors  Files\n     1  src/a.ts:3\n",
    );
    let pretty_compacted = concat!(
        "src/a.ts:3:7 TS2741: Property 'zip' is missing.\n",
        "  src/b.ts:1:51\n",
        "    'zip' is declared here.\n",
        "Found 1 error in src/a.ts:3\n",
    );

    for (input, expected) in [(plain, compacted), (pretty, pretty_compacted)] {
        let output = test_tools::dispatch_streams_argv(
            &[b"tsc", b"--noEmit"],
            input.as_bytes(),
            b"",
            2,
            false,
        )
        .unwrap();
        assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
    }
}

#[test]
fn package_scripts_shorten_the_reports_they_print_and_keep_the_rest() {
    let stdout = concat!(
        "\n> web@1.0.0 check\n> lint && tsc && vitest run\n\n",
        "warning: unused variable\n",
        "src/a.ts(7,13): error TS2304: Cannot find name 'x'.\n",
        "src/a.ts(8,13): error TS2304: Cannot find name 'x'.\n",
        "\n Test Files  1 failed (1)\n      Tests  1 failed (1)\n",
        "   Start at  22:27:56\n   Duration  103ms\n",
    );
    let stderr = concat!(
        " FAIL  a.test.ts > adds\n",
        "AssertionError: expected 1 to be 2\n",
        " \u{276f} a.test.ts:3:4\n",
        "      1| import { x } from 'x';\n",
        "      3| expect(1).toBe(2);\n",
        "       |           ^\n",
        "npm error Lifecycle script `check` failed with error:\n",
        "npm error code 1\nnpm error path /r/web\n",
        "npm error workspace web@1.0.0\n",
    );
    let shown = concat!(
        "> web@1.0.0 check\n> lint && tsc && vitest run\n",
        "warning: unused variable\n",
        "src/a.ts:7:13, 8:13 TS2304: Cannot find name 'x'.\n",
        " Test Files  1 failed (1)\n      Tests  1 failed (1)\n",
    );
    let shown_errors = concat!(
        " FAIL  a.test.ts > adds\n",
        "AssertionError: expected 1 to be 2\n",
        " \u{276f} a.test.ts:3:4\n",
        "3| expect(1).toBe(2);\n",
        "npm error code 1\n",
    );

    for argv in [
        ["npm", "run", "check"],
        ["pnpm", "vitest", "run"],
        ["bun", "run", "check"],
    ] {
        let argv = argv.map(str::as_bytes);
        let output = test_tools::dispatch_streams_argv(
            &argv,
            stdout.as_bytes(),
            stderr.as_bytes(),
            1,
            false,
        )
        .unwrap();
        assert_eq!(String::from_utf8(output.stdout).unwrap(), shown);
        assert_eq!(String::from_utf8(output.stderr).unwrap(), shown_errors);
    }

    // A script that passed may have printed more than its tests.
    for (argv, input, expected) in [
        (
            ["npm", "run", "check"],
            "warning: unused\n\n  \u{2713} adds\n\n  1 passing (2ms)\n",
            "warning: unused\n1 passing (2ms)\n",
        ),
        // Tools that start scripts, such as Nx, make them print colours.
        (
            ["npm", "run", "check"],
            "warning: unused\n  \x1b[32m  \x1b[32m\u{2714}\x1b[39m\x1b[0m\x1b[90m adds\x1b[0m\n\
             \x1b[92m \x1b[0m\x1b[32m 1 passing\x1b[0m\x1b[90m (2ms)\x1b[0m\n",
            "warning: unused\n1 passing (2ms)\n",
        ),
        (
            ["npm", "run", "check"],
            "warning: unused\n\x1b[32m\u{2714} adds \x1b[90m(0.4ms)\x1b[39m\x1b[39m\n\
             \x1b[34m\u{2139} tests 1\x1b[39m\n\x1b[34m\u{2139} pass 1\x1b[39m\n",
            "warning: unused\n\u{2139} tests 1\n\u{2139} pass 1\n",
        ),
        (
            ["npm", "run", "report"],
            "Tests: 3\nPASS rate\n\n12 | 13\n",
            "Tests: 3\nPASS rate\n\n12 | 13\n",
        ),
    ] {
        let argv = argv.map(str::as_bytes);
        let output =
            test_tools::dispatch_streams_argv(&argv, input.as_bytes(), b"", 0, false).unwrap();
        assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
    }
}

#[test]
fn turbo_output_is_grouped_by_task() {
    let input = concat!(
        "   \u{2022} turbo 2.11.17\n",
        "   \u{2022} Packages in scope: @acme/api, web\n",
        "   \u{2022} Running lint, typecheck in 2 packages\n\n",
        "web:lint: cache miss, executing 1c7eac1a45985fd0\n",
        "web:lint:css: cache miss, executing 2c7eac1a45985fd0\n",
        "@acme/api:typecheck: cache miss, executing 1f759d2147c4251e\n",
        "@acme/api:lint: cache hit, replaying logs 142f8dfed7eac32a\n",
        "web:lint: \n",
        "web:lint: > web@1.0.0 lint\n",
        "web:lint: > eslint .\n",
        "@acme/api:lint: $ eslint .\n",
        "@acme/api:typecheck: $ tsc\n",
        "@acme/api:typecheck: src/a.ts(7,13): error TS2304: Cannot find name 'x'.\n",
        "web:lint: /r/web/a.js\n",
        "web:lint:css: a.css: Unknown word\n",
        "@acme/api:typecheck: src/a.ts(8,13): error TS2304: Cannot find name 'x'.\n",
        "web:lint:   1:1  warning  no-console\n\n",
        " Tasks:    2 successful, 3 total\n",
        "Cached:    1 cached, 3 total\n",
        "Failed:    @acme/api#typecheck\n",
    );
    let expected = concat!(
        "   \u{2022} Running lint, typecheck in 2 packages\n",
        "web:lint:\n> eslint .\n/r/web/a.js\n  1:1  warning  no-console\n",
        "web:lint:css:\na.css: Unknown word\n",
        "@acme/api:typecheck:\n$ tsc\n",
        "src/a.ts:7:13, 8:13 TS2304: Cannot find name 'x'.\n",
        " Tasks:    2 successful, 3 total\n",
        "Cached:    1 cached, 3 total\n",
        "Failed:    @acme/api#typecheck\n",
    );

    for argv in [["turbo", "run", "lint"], ["bun", "run", "check"]] {
        let argv = argv.map(str::as_bytes);
        let output =
            test_tools::dispatch_streams_argv(&argv, input.as_bytes(), b"", 1, false).unwrap();
        assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
    }
}

#[test]
fn turbo_output_cut_by_tail_is_grouped_without_the_starting_lines() {
    let filter = |input: &str| {
        let argv = [&b"turbo"[..], b"run", b"build"];
        let output =
            test_tools::dispatch_streams_argv(&argv, input.as_bytes(), b"", 0, false).unwrap();
        String::from_utf8(output.stdout).unwrap()
    };
    let totals = " Tasks:    2 successful, 2 total\n";
    assert_eq!(
        filter(&format!(
            "@acme/ui:build: dist/a.js 4 KB\nweb:build:css: done: 2 files\n@acme/ui:build: \n@acme/ui:build: dist/b.js 5 KB\nweb#build:  ERROR  command exited (1)\n\n{totals}"
        )),
        format!(
            "@acme/ui:build:\ndist/a.js 4 KB\ndist/b.js 5 KB\nweb:build:css:\ndone: 2 files\nweb#build:  ERROR  command exited (1)\n{totals}"
        )
    );
    // `--log-prefix=none` prints no names, so these are not tasks.
    let unnamed = format!("a.css:rule: odd\nplain\na.css:rule: even\n{totals}");
    assert_eq!(filter(&unnamed), unnamed);
}

#[test]
fn pnpm_workspace_output_is_grouped_by_script() {
    let input = concat!(
        "deploy host$ is not a script\n",
        "Scope: 3 of 4 workspace projects\n",
        "packages/api types$ tsc\n",
        "packages/web ci:types$ tsc\n",
        "packages/ui types$ tsc\n",
        "packages/api types: src/a.ts(7,13): error TS2304: Cannot find name 'x'.\n",
        "packages/web ci:types: src/b.ts(1,2): error TS2304: Cannot find name 'y'.\n",
        "packages/api types: src/a.ts(8,13): error TS2304: Cannot find name 'x'.\n",
        "packages/ui types: Done\n",
        "packages/api types: Failed\n",
        "Summary: 1 fails, 1 passes\n",
        "packages/web ci:types: Done\n",
    );
    let expected = concat!(
        "deploy host$ is not a script\n",
        "Scope: 3 of 4 workspace projects\n",
        "packages/api types$ tsc\n",
        "src/a.ts:7:13, 8:13 TS2304: Cannot find name 'x'.\n",
        "Failed\n",
        "packages/web ci:types$ tsc\n",
        "src/b.ts:1:2 TS2304: Cannot find name 'y'.\n",
        "packages/ui types: Done\n",
        "Summary: 1 fails, 1 passes\n",
        "packages/web ci:types: Done\n",
    );
    let argv = [&b"pnpm"[..], b"-r", b"types"];
    let output = test_tools::dispatch_streams_argv(&argv, input.as_bytes(), b"", 1, false).unwrap();
    assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
}

#[test]
fn go_test_pipe_filter_matches_the_pinned_oracle() {
    let input = fixture("go_test_v.txt");
    let expected = concat!(
        "    math_test.go:42: divide(10, 0) panic expected but got 0\n",
        "--- FAIL: TestDivide (0.00s)\n",
        "    math_test.go:58: sqrt(-1) = 0, want NaN\n",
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
        "E       ValueError: expected prefix=\ntest_sum.py:2: ValueError\nFAILED test_sum.py::test_token\n1 failed in 0.01s\n"
    );
}

#[test]
fn pytest_keeps_failure_locations_after_blank_lines() {
    let mut input = fixture("pytest_failing.txt");
    input.extend_from_slice(b"\nlib.py:7: DeprecationWarning: obsolete API\n");
    let expected = concat!(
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
        "FAILED tests/test_api.py::test_login_flow\n",
        "FAILED tests/test_api.py::test_rate_limit\n",
        "2 failed, 6 passed in 0.43s\n",
        "lib.py:7: DeprecationWarning: obsolete API\n",
    );

    assert_eq!(
        test_tools::apply_matched(&input).unwrap(),
        FilterOutput::new(expected.as_bytes().to_vec(), EvidenceClass::FactComplete)
    );
}

#[test]
fn cargo_test_adds_up_the_results_of_passed_runs() {
    let result = |counts: &str, seconds: &str| {
        format!("test result: ok. {counts} filtered out; finished in {seconds}s\n\n")
    };
    let report = [
        result("4 passed; 0 failed; 0 ignored; 0 measured; 12", "0.01"),
        result("0 passed; 0 failed; 1 ignored; 0 measured; 13", "1.02"),
        "running 1 test\ntest cart ... FAILED\n".into(),
        result("0 passed; 1 failed; 0 ignored; 0 measured; 0", "0.01"),
        result("7 passed; 0 failed; 0 ignored; 0 measured; 0", "0.10"),
    ]
    .concat();
    let output = test_tools::apply_matched(report.as_bytes()).unwrap();
    assert_eq!(
        String::from_utf8(output.bytes).unwrap(),
        "res 4p 0f 1 ignored 25 filtered out 1.03s (2 runs)\n\
         test cart ... FAILED\nres 0p 1f 0.01s\nres 7p 0f 0.10s\n"
    );
}

#[test]
fn go_test_counts_passed_packages_that_follow_each_other() {
    let input = "ok  \texample.com/a\t0.1s\nok  \texample.com/b\t(cached)\n\
                 ?   \texample.com/c\t[no test files]\nok  \texample.com/d\t0.2s\n\
                 --- FAIL: TestE (0.00s)\n    e_test.go:3: want 1\nFAIL\nFAIL\texample.com/e\t0.1s\n\
                 ok  \texample.com/f\t0.1s\nok  \texample.com/g\t0.1s\n\
                 ok  \texample.com/h\t0.1s\tcoverage: 41.2% of statements\nFAIL\n";
    let output =
        test_tools::dispatch_streams_argv(&[b"go", b"test"], input.as_bytes(), b"", 1, false)
            .unwrap();
    let output = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.starts_with("ok  \t3 packages\n--- FAIL: TestE"),
        "{output}"
    );
    assert!(
        output.contains(
            "\nok  \texample.com/f\t0.1s\nok  \texample.com/g\t0.1s\n\
             ok  \texample.com/h\t0.1s\tcoverage"
        ),
        "{output}"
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
            "ignored, needs a network: tests::slow\n",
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
fn rust_backtraces_leave_out_the_standard_library() {
    let std = "   0: __rustc::rust_begin_unwind\n\
        \x20            at /rustc/8bab26f4f/library/std/src/panicking.rs:689:5\n\
        \x20  1: core::panicking::assert_failed_inner\n\
        \x20  2: <usize as core::slice::index::SliceIndex<[u32]>>::index\n\
        \x20            at /Users/x/.rustup/toolchains/1.97.1/lib/rustlib/src/rust/library/core/src/slice/index.rs:272:10\n\
        \x20  3: core::panicking::panic_fmt\n\
        \x20            at /rustc/8bab26f4f\\library\\core\\src\\panicking.rs:80:14\n";
    let own = "   4: cart::total\n             at ./src/lib.rs:1:69\n   5: main\n";
    let after = "   6: core::ops::function::FnOnce::call_once\n\
        \x20            at /rustc/8bab26f4f/library/core/src/ops/function.rs:250:5\n";
    let report = |trace: &str| {
        format!(
            "running 1 test\ntest total ... FAILED\n\nfailures:\n\n---- total stdout ----\n\
             thread 'total' (7) panicked at src/lib.rs:1:69:\nindex out of bounds\n{trace}\
             test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n"
        )
    };
    let run = |argv: &[&[u8]], trace: &str| {
        let output =
            test_tools::dispatch_streams_argv(argv, report(trace).as_bytes(), b"", 101, false)
                .unwrap();
        String::from_utf8(output.stdout).unwrap()
    };
    let trace = format!("stack backtrace:\n{std}{own}{after}note: Some details are omitted.\n");
    for argv in [&[b"cargo".as_slice(), b"test"][..], &[b"npm", b"test"]] {
        let output = run(argv, &trace);
        let shown = format!(
            "index out of bounds\nstack backtrace (without 5 frames of the standard library):\n\
             {own}note: Some details are omitted.\n"
        );
        assert!(output.contains(&shown), "{output}");
        // Without a frame of its own, or with every frame asked for.
        let full = "stack backtrace:\n   0:  0x1045 - std::sys::print\n             at /rustc/8/library/std/src/sys.rs:1:2\n";
        for whole in [format!("stack backtrace:\n{std}"), full.to_owned()] {
            assert!(run(argv, &whole).contains(&whole), "{whole}");
        }
    }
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
    assert_eq!(passed.stdout, report);
    assert_eq!(passed.stderr, notes);

    let failed = run(1);
    assert_eq!(failed.stdout, report);
    assert_eq!(failed.stderr, notes);

    // Go prints a package's build errors on the other stream.
    let failure = b"PASS\nok  \texample.com/a\t0.1s\nFAIL\texample.com/b [build failed]\nFAIL\n";
    let errors = b"# example.com/b\n\nb/b.go:3:28: undefined: x\n";
    let built =
        test_tools::dispatch_streams_argv(&[b"go", b"test"], failure, errors, 1, false).unwrap();
    assert_eq!(
        built.stdout,
        b"ok  \texample.com/a\t0.1s\nFAIL\texample.com/b [build failed]\n"
    );
    assert_eq!(built.stderr, errors);
}

#[test]
fn stream_dispatch_routes_direct_and_script_test_runners() {
    let cases: &[(&[&[u8]], &str)] = &[
        (&[b"jest"], "jest_failing.txt"),
        (&[b"vitest"], "jest_failing.txt"),
        (&[b"mocha"], "mocha_failing.txt"),
        (&[b"node", b"--test"], "node_test_failing.txt"),
        (&[b"tsc", b"--noEmit"], "tsc_errors.txt"),
        (&[b"vue-tsc", b"--noEmit"], "tsc_errors.txt"),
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
    for argv in [
        &[b"playwright".as_slice(), b"test"][..],
        &[b"playwright".as_slice(), b"test", b"--reporter", b"list"][..],
        &[b"playwright".as_slice(), b"test", b"--reporter", b"line"][..],
        &[b"playwright".as_slice(), b"test", b"--reporter", b"dot"][..],
    ] {
        let output = test_tools::dispatch_streams_argv(argv, &playwright, b"", 0, false).unwrap();
        assert_eq!(output.evidence, EvidenceClass::FactComplete, "{argv:?}");
        assert_eq!(
            output.stdout,
            b"Running 2 tests using 2 workers\n  2 passed (1.2s)\n"
        );
    }

    for argv in [
        &[b"ctest".as_slice(), b"-N"][..],
        &[b"ctest".as_slice(), b"--output-junit", b"results.xml"][..],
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
    assert_eq!(terminator.evidence, EvidenceClass::FactComplete);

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
fn playwright_keeps_printed_text_and_flaky_tests() {
    let input = concat!(
        "\nRunning 3 tests using 1 worker\n\n",
        "[1/3] tests/a.spec.js:2:1 › adds\n",
        "[2/3] tests/a.spec.js:3:1 › flaky one\n",
        "tests/a.spec.js:3:1 › flaky one\n",
        "attempt 0\n\n",
        "  1) tests/a.spec.js:3:1 › flaky one ─────────────\n\n",
        "    Error: expect(received).toBe(expected) // Object.is equality\n\n",
        "    Expected: 1\n    Received: 0\n    | id | total |\n    1 | 999 |\n\n",
        "      2 | test('adds', () => {});\n",
        "    > 3 | test('flaky one', () => {});\n",
        "        |                   ^\n",
        "      4 |\n",
        "        at /repo/tests/a.spec.js:3:19\n\n",
        "    Error Context: test-results/a-flaky-one/error-context.md\n\n",
        "  1 flaky\n    tests/a.spec.js:3:1 › flaky one ─────────────\n",
        "  1 skipped\n  1 passed (702ms)\n",
    );
    let expected = concat!(
        "Running 3 tests using 1 worker\n",
        "tests/a.spec.js:3:1 › flaky one\n",
        "attempt 0\n",
        "  1) tests/a.spec.js:3:1 › flaky one\n",
        "    Error: expect(received).toBe(expected) // Object.is equality\n",
        "    Expected: 1\n    Received: 0\n    | id | total |\n    1 | 999 |\n",
        "    > 3 | test('flaky one', () => {});\n",
        "        at /repo/tests/a.spec.js:3:19\n",
        "    Error Context: test-results/a-flaky-one/error-context.md\n",
        "  1 flaky\n    tests/a.spec.js:3:1 › flaky one\n",
        "  1 skipped\n  1 passed (702ms)\n",
    );
    // A script adds lines of its own, and a title that fills the line has no rule.
    let script = |run: &str| format!("> e2e\n\n  ✓  built a.js\n{run}\n[ELIFECYCLE] failed\n");
    let long = input.replace("flaky one ─────────────\n\n", "flaky one\n\n");
    let output = test_tools::dispatch_streams_argv(
        &[b"npm", b"test"],
        script(&long[1..]).as_bytes(),
        b"",
        1,
        false,
    );
    assert_eq!(
        String::from_utf8(output.unwrap().stdout).unwrap(),
        script(expected)
    );
    for exit_code in [0, 1] {
        let output = test_tools::dispatch_streams_argv(
            &[b"playwright", b"test", b"--reporter=line"],
            input.as_bytes(),
            b"server warning\n",
            exit_code,
            false,
        )
        .unwrap();
        assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
        assert_eq!(output.stderr, b"server warning\n");
    }
}

#[test]
fn playwright_prints_an_error_once_when_a_retry_repeats_it() {
    let attempt = |title: &str, received: u8, file: &str| {
        format!(
            "    {title}Error: expect(received).toBe(expected)\n    Received: {received}\n\
             \u{20}       at /repo/a.spec.js:3:19\n    Error Context: test-results/{file}.md\n"
        )
    };
    let report = |second: &str| {
        format!(
            "Running 1 test using 1 worker\n  1) a.spec.js:3:1 › adds\n{}{second}{}  1 failed\n",
            attempt("", 0, "adds"),
            attempt("Retry #2\n    ", 7, "adds-retry2")
        )
    };
    let output = test_tools::dispatch_streams_argv(
        &[b"playwright", b"test"],
        report(&format!(
            "{}    test-results/trace.zip\n    Usage:\n\n        \
             npx playwright show-trace test-results/trace.zip\n",
            attempt("Retry #1\n    ", 0, "adds-retry1")
        ))
        .as_bytes(),
        b"",
        1,
        false,
    );
    assert_eq!(
        String::from_utf8(output.unwrap().stdout).unwrap(),
        report(
            "    Retry #1: the same error\n    Error Context: test-results/adds-retry1.md\n    test-results/trace.zip\n"
        )
    );
}

#[test]
fn published_packages_lose_their_file_list_and_packed_ones_keep_it() {
    // Cut from npm 10.9 and from nx, which uses its own frame.
    let npm = concat!(
        "npm notice\nnpm notice 📦  cart@1.0.0\nnpm notice Tarball Contents\n",
        "npm notice 17B dist/a.js\nnpm notice 1.2kB package.json\nnpm notice Tarball Details\n",
        "npm notice name: cart\nnpm notice version: 1.0.0\nnpm notice filename: cart-1.0.0.tgz\n",
        "npm notice package size: 593 B\nnpm notice unpacked size: 1.3 kB\n",
        "npm notice shasum: 1ecda10b\nnpm notice integrity: sha512-ZCyu[...]w==\n",
        "npm notice total files: 2\nnpm notice\nnpm warn publish no README\n",
        "npm notice Publishing to https://registry.npmjs.org/ with tag latest\n",
        "npm error code E403\n",
    );
    let nx = npm
        .replace("npm notice Tarball Contents", "=== Tarball Contents ===")
        .replace("npm notice Tarball Details", "=== Tarball Details ===")
        .replace("npm notice Publishing", "Published")
        .replace("npm notice ", "");
    let run = |report: &str| {
        let report = report.as_bytes();
        let output =
            test_tools::dispatch_streams_argv(&[b"npm", b"publish"], b"", report, 1, false);
        String::from_utf8(output.unwrap().stderr).unwrap()
    };
    assert_eq!(
        run(npm),
        concat!(
            "npm notice\nnpm notice 📦  cart@1.0.0\nnpm notice package size: 593 B\n",
            "npm notice unpacked size: 1.3 kB\nnpm notice total files: 2\n",
            "npm warn publish no README\n",
            "npm notice Publishing to https://registry.npmjs.org/ with tag latest\n",
            "npm error code E403\n",
        )
    );
    assert_eq!(
        run(&nx),
        concat!(
            "npm notice\n📦  cart@1.0.0\npackage size: 593 B\nunpacked size: 1.3 kB\n",
            "total files: 2\nnpm warn publish no README\n",
            "Published to https://registry.npmjs.org/ with tag latest\nnpm error code E403\n",
        )
    );
    for packed in [
        npm.replace("with tag latest", "with tag latest (dry-run)"),
        npm.replace("npm notice Publishing to", "cart-1.0.0.tgz"),
    ] {
        assert_eq!(run(&packed), packed);
    }
}

#[test]
fn nextest_keeps_slow_leaky_and_flaky_tests_of_a_passing_run() {
    let input = concat!(
        "\x1b[32m    Starting\x1b[0m 1 test across 1 binary\n",
        "        SLOW [> 60.000s] core::tests::slow\n",
        "        PASS [  90.001s] core::tests::slow\n",
        "        LEAK [   0.103s] core::tests::leaves_a_child\n",
        "────────────\n",
        "     Summary [  90.002s] 3 tests run: 3 passed (1 slow, 1 flaky, 1 leaky), 0 skipped\n",
        "   FLAKY 2/3 [   0.002s] core::tests::sometimes\n",
    );
    let output = test_tools::dispatch_streams_argv(
        &[b"cargo", b"nextest", b"run"],
        b"",
        input.as_bytes(),
        0,
        false,
    )
    .unwrap();
    let shown = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
    assert_eq!(
        shown,
        concat!(
            "        SLOW [> 60.000s] core::tests::slow\n",
            "        LEAK [   0.103s] core::tests::leaves_a_child\n",
            "     Summary [  90.002s] 3 tests run: 3 passed (1 slow, 1 flaky, 1 leaky), 0 skipped\n",
            "   FLAKY 2/3 [   0.002s] core::tests::sometimes\n",
        )
    );
}

#[test]
fn cargo_nextest_run_preserves_failure_body_location_and_summary() {
    let input = concat!(
        "    Finished test [unoptimized + debuginfo] target(s) in 0.10s\n",
        "    Starting 2 tests across 1 binary\n",
        "        PASS [   0.01s] core::tests::adds\n",
        "        FAIL [   0.02s] core::tests::subtracts\n",
        "  stdout ───\n",
        "\nassertion failed: left == right\n",
        "  left: 3\n\n",
        "Compiling template failed: line 4\n\n",
        "  stderr ───\n",
        "thread 'core::tests::subtracts' panicked at src/lib.rs:19:9\n",
        "────────────\n",
        "     Summary [   0.03s] 2 tests run: 1 passed, 1 failed, 0 skipped\n",
        "        FAIL [   0.02s] core::tests::subtracts\n",
    );
    let expected = concat!(
        "        FAIL [   0.02s] core::tests::subtracts\n",
        "  stdout ───\n",
        "\nassertion failed: left == right\n",
        "  left: 3\n\n",
        "Compiling template failed: line 4\n",
        "  stderr ───\n",
        "thread 'core::tests::subtracts' panicked at src/lib.rs:19:9\n",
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
    let expected =
        input["    Starting 1 tests across 1 binary\n".len()..].replace("────────────\n", "");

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
fn phpunit_keeps_failures_and_totals_of_finished_runs() {
    let header = concat!(
        "PHPUnit 11.5.50 by Sebastian Bergmann and contributors.\n\n",
        "Runtime:       PHP 8.3.38\n",
        "Configuration: /srv/app/phpunit.xml.dist\n",
        "Random Seed:   1766650000\n\n",
        "...............................................................  63 / 126 ( 50%)\n",
    );
    let failure = concat!(
        "There was 1 failure:\n\n",
        "1) App\\Tests\\CartTest::testTotal\n",
        "Failed asserting that 3 matches expected 2.\n\n",
        "/srv/app/tests/CartTest.php:12\n\n",
        "FAILURES!\n",
        "Tests: 126, Assertions: 200, Failures: 1.\n",
    );
    let stopped = format!("{header}....PHP Fatal error:  Allowed memory size exhausted\n");
    let report = format!(
        "> phpunit\n{header}printed by a test\n\
         .....F.........................................................  126 / 126 (100%)\n\n\
         Time: 00:02.493, Memory: 36.00 MB\n\n{failure}\n{stopped}"
    );
    let expected = format!(
        "> phpunit\nRandom Seed:   1766650000\nprinted by a test\n{}\n{stopped}",
        failure.replace("\n\n", "\n")
    );
    for argv in [
        &[b"vendor/bin/phpunit".as_slice()][..],
        &[b"composer", b"test"],
    ] {
        let output =
            test_tools::dispatch_streams_argv(argv, report.as_bytes(), b"", 1, false).unwrap();
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
    }

    let teamcity: &[&[u8]] = &[b"phpunit", b"--teamcity"];
    let output =
        test_tools::dispatch_streams_argv(teamcity, report.as_bytes(), b"", 1, false).unwrap();
    assert_eq!(output.stdout, report.as_bytes());
}

#[test]
fn phpstan_names_each_file_and_repeated_finding_once() {
    let report = concat!(
        " 0/3 [░░░░░░░░░░]   0%\n 3/3 [▓▓▓▓▓▓▓▓▓▓] 100%\n\n",
        " ------ ------------------------------------------- \n",
        "  Line   src/Cart.php                                \n",
        " ------ ------------------------------------------- \n",
        "         File has no strict types.                   \n",
        "         🪪  app.strictTypes                         \n",
        "  4      Method Cart::items() has parameter $ids     \n",
        "         with no value type.                         \n",
        "         🪪  missingType.iterableValue               \n",
        "         💡  See:                                    \n",
        "         https://phpstan.org/blog/solving-phpstan-   \n",
        "         no-value-type                               \n",
        "  12     Undefined variable: $total                  \n",
        "         🪪  variable.undefined                      \n",
        "  20     Undefined variable: $total                  \n",
        "         🪪  variable.undefined                      \n",
        "  21     Unused.                                     \n",
        "         💡  See: a.md                               \n",
        "         No namespace.                               \n",
        " ------ ------------------------------------------- \n\n",
        " ------ ---------------------------- \n",
        "  Line   src/Order.php (in context of \n",
        "         class App\\Shop)              \n",
        " ------ ---------------------------- \n",
        "  9      Call to an undefined method. \n",
        "         💡  Did you mean sum()?      \n",
        " ------ ---------------------------- \n\n",
        " [ERROR] Found 5 errors                \n\n",
    );
    let expected = concat!(
        "src/Cart.php:12, 20 Undefined variable: $total [variable.undefined]\n",
        "src/Cart.php\n",
        " File has no strict types. [app.strictTypes]\n",
        "4 Method Cart::items() has parameter $ids with no value type. ",
        "[missingType.iterableValue]\n",
        "  See: https://phpstan.org/blog/solving-phpstan-no-value-type\n",
        "21 Unused.\n  See: a.md\n No namespace.\n",
        "src/Order.php:9 Call to an undefined method. (in context of class App\\Shop)\n",
        "  Did you mean sum()?\n",
        " [ERROR] Found 5 errors",
    );
    for argv in [
        &[b"vendor/bin/phpstan".as_slice(), b"analyse"][..],
        &[b"composer", b"stan"],
    ] {
        let output =
            test_tools::dispatch_streams_argv(argv, report.as_bytes(), b"", 1, false).unwrap();
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), expected);
    }

    // A run that was stopped halfway a table.
    let stopped = report.split_once("  12  ").unwrap().0;
    let argv: &[&[u8]] = &[b"phpstan"];
    let output =
        test_tools::dispatch_streams_argv(argv, stopped.as_bytes(), b"", 1, false).unwrap();
    assert_eq!(output.stdout, stopped.as_bytes());
}

#[test]
fn rspec_progress_and_documentation_preserve_failures_and_summaries() {
    let progress = concat!(
        "\nRandomized with seed 7\n",
        "WARNING: using the production database\n",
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
    let expected = concat!(
        "WARNING: using the production database\n",
        "Failures:\n",
        "  1) Calculator subtracts\n",
        "     Failure/Error: expect(result).to eq(2)\n",
        "       expected: 2\n",
        "            got: 3\n",
        "     # ./spec/calculator_spec.rb:12\n",
        "Finished in 0.01 seconds (files took 0.08 seconds to load)\n",
        "2 examples, 1 failure\n",
        "Failed examples:\n",
        "rspec ./spec/calculator_spec.rb:11\n",
    );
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
    let expected = documentation[documentation.find("Failures:").unwrap()..].replace("\n\n", "\n");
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
fn rspec_reports_lose_only_what_they_say_twice() {
    let input = concat!(
        "F*FF\n\n",
        "Pending: (Failures listed here are expected and do not affect your suite's status)\n\n",
        "  1) Cart flaky\n",
        "     # bug 7\n",
        "     Failure/Error: expect(1).to equal 2\n\n",
        "       expected #<Integer:5> => 2\n",
        "            got #<Integer:3> => 1\n\n",
        "       Compared using equal?, which compares object identity.\n",
        "     # ./spec/a_spec.rb:9:in `block (2 levels) in <top (required)>'\n\n",
        "Failures:\n\n",
        "  1) Cart text\n",
        "     Failure/Error: expect(text).to eq(wanted)\n\n",
        "       expected: \"a\\n\\nb\"\n",
        "            got: \"a\"\n\n",
        "       (compared using ==)\n\n",
        "       Diff:\n",
        "       @@ -1,3 +1 @@\n",
        "        a\n",
        "       -\n\n",
        "       -b\n",
        "     # ./lib/cart.rb:4:in `add'\n",
        "     # ./spec/a_spec.rb:6:in 'block (2 levels) in <top (required)>'\n\n",
        "  2) Cart fixed FIXED\n",
        "     Expected pending 'bug 8' to fail. No error was raised.\n",
        "     # ./spec/a_spec.rb:10\n\n",
        "  3) Cart shared\n",
        "     Failure/Error: raise 'x'\n\n",
        "Finished in 0.01 seconds\n",
        "4 examples, 3 failures, 1 pending\n\n",
        "Failed examples:\n\n",
        "rspec ./spec/a_spec.rb:6 # Cart text\n",
        "rspec ./spec/a_spec.rb:10 # Cart fixed\n",
        "rspec './spec/a_spec.rb[1:2:1]' # Cart shared\n",
        "rspec ./spec/a_spec.rb:12 # Cart unlisted\n",
    );
    let output =
        test_tools::dispatch_streams_argv(&[b"rspec"], input.as_bytes(), b"", 1, false).unwrap();
    assert_eq!(output.evidence, EvidenceClass::FactComplete);
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        concat!(
            "Pending: (expected)\n",
            "  1) Cart flaky\n",
            "     # bug 7\n",
            "     Failure/Error: expect(1).to equal 2\n\n",
            "       expected #<Integer:5> => 2\n",
            "            got #<Integer:3> => 1\n\n",
            "       Compared using equal?, which compares object identity.\n",
            "     # ./spec/a_spec.rb:9\n",
            "Failures:\n",
            "  1) Cart text\n",
            "     Failure/Error: expect(text).to eq(wanted)\n",
            "       expected: \"a\\n\\nb\"\n",
            "            got: \"a\"\n\n",
            "       Diff:\n",
            "       @@ -1,3 +1 @@\n",
            "        a\n",
            "       -\n\n",
            "       -b\n",
            "     # ./lib/cart.rb:4:in `add'\n",
            "     # ./spec/a_spec.rb:6\n",
            "  2) Cart fixed FIXED\n",
            "     Expected pending 'bug 8' to fail. No error was raised.\n",
            "     # ./spec/a_spec.rb:10\n",
            "  3) Cart shared\n",
            "     Failure/Error: raise 'x'\n",
            "Finished in 0.01 seconds\n",
            "4 examples, 3 failures, 1 pending\n",
            "Failed examples:\n",
            "rspec ./spec/a_spec.rb:6:10\n",
            "rspec './spec/a_spec.rb[1:2:1]' # Cart shared\n",
            "rspec ./spec/a_spec.rb:12 # Cart unlisted\n",
        )
    );
}

#[test]
fn python_unittest_drops_passing_rows_and_keeps_failures_and_printed_text() {
    let double = "=".repeat(70);
    let single = "-".repeat(70);
    let stderr = format!(
        "\
test_ok (t.A) ... ok
test_doc (t.A)
adds numbers ... ok
test_warn (t.A) ... t.py:10: DeprecationWarning: old api
ok
upload ... ok
...
test_err (t.A) ... ERROR

{double}
ERROR: test_err (t.A)
{single}
Traceback (most recent call last):
  File \"t.py\", line 9, in test_err
    raise ValueError(\"bad thing\")
ValueError: bad thing
- a 
+ a

{single}
Ran 4 tests in 0.001s

FAILED (errors=1)
"
    );
    let argv: &[&[u8]] = &[b"unittest", b"-v"];
    let output =
        test_tools::dispatch_streams_argv(argv, b"printed\n", stderr.as_bytes(), 1, false).unwrap();
    assert_eq!(output.stdout, b"printed\n");
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "\
test_warn (t.A) ... t.py:10: DeprecationWarning: old api
ok
upload ... ok
...
test_err (t.A) ... ERROR
ERROR: test_err (t.A)
  File \"t.py\", line 9, in test_err
    raise ValueError(\"bad thing\")
ValueError: bad thing
- a 
+ a
Ran 4 tests in 0.001s
FAILED (errors=1)
"
    );
}

#[test]
fn minitest_drops_passed_tests_and_keeps_the_seed_failures_and_printed_text() {
    let report = "\
Finished in 0.000477s, 69182.5048 runs/s, 64989.6257 assertions/s.

  1) Failure:
UserTest#test_wrong [a_test.rb:4]:
Expected: 1
  Actual: 2

33 runs, 31 assertions, 1 failures, 0 errors, 1 skips
";
    for (progress, kept) in [
        ("..........printed here\nF..S\n", "..........printed here\n"),
        (
            "UserTest#test_a = 0.00 s = .\nUserTest#test_wrong = 0.00 s = F\n",
            "UserTest#test_wrong = 0.00 s = F\n",
        ),
    ] {
        let input = format!(
            "Run options: --seed 1\n\n# Running:\n\n{progress}\n{report}\n\
            You have skipped tests. Run with --verbose for details.\n"
        );
        let output = build::dispatch_streams_argv(
            &[b"rake", b"test"],
            input.as_bytes(),
            b"rake aborted!\n",
            1,
            false,
        )
        .unwrap();
        assert_eq!(
            String::from_utf8(output.stdout.clone()).unwrap(),
            format!("Run options: --seed 1\n\n{kept}\n{report}\n")
        );
        assert_eq!(output.stderr, b"rake aborted!\n");
        let rails = test_tools::dispatch_streams_argv(
            &[b"bin/rails", b"test"],
            input.as_bytes(),
            b"",
            1,
            false,
        )
        .unwrap();
        assert_eq!(rails.stdout, output.stdout);
    }
}

#[test]
fn rspec_outline_in_a_script_goes_only_when_it_holds_every_example() {
    let run = |printed: &str, examples: usize| {
        let input = format!(
            "\
env:
  RAILS_ENV: test
bundle exec rspec
Users::Api
  #show
    finds a user
WARN: slow query
    fails for a guest (FAILED - 1)
{printed}Sign in page
  loads

Failures:

  1) Users::Api#show fails for a guest

Finished in 0.5 seconds (files took 1 second to load)
{examples} examples, 1 failure
"
        );
        let output =
            build::dispatch_streams_argv(&[b"rake"], input.as_bytes(), b"", 1, false).unwrap();
        (input, String::from_utf8(output.stdout).unwrap())
    };

    let (input, output) = run("", 3);
    let report = &input[input.find("\nFailures:").unwrap()..];
    assert_eq!(
        output,
        format!(
            "env:\n  RAILS_ENV: test\nbundle exec rspec\nWARN: slow query\nSign in page\n{report}"
        )
    );

    // A line that is not an example makes the outline uncertain.
    let (input, output) = run("    from app/user.rb\n", 3);
    assert_eq!(output, input);
    let (input, output) = run("", 4);
    assert_eq!(output, input);
}

#[test]
fn rspec_documentation_keeps_what_the_examples_printed() {
    let input = "Cart\n  adds\nWARN: slow query\n  removes\n\n\
        Finished in 0.02 seconds\n2 examples, 0 failures\n";
    let output = test_tools::dispatch_streams_argv(
        &[b"rspec", b"-f", b"documentation"],
        input.as_bytes(),
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "WARN: slow query\n\nFinished in 0.02 seconds\n2 examples, 0 failures\n"
    );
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
            EvidenceClass::FactComplete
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
    let expected = String::from_utf8_lossy(&failure[expected_start..])
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| format!("{line}\n"))
        .collect::<String>();
    let output =
        test_tools::dispatch_streams_argv(&[b"dotnet", b"test"], b"", &failure, 42, false).unwrap();
    assert_eq!(output.stderr, expected.as_bytes());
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
        "   app: error : retry\n",
        "   app: error : retry\n",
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
fn dotnet_testing_platform_counts_skipped_tests_by_reason() {
    let input = concat!(
        "Running tests from /r/bin/App.Tests.dll (net10.0|x64)\n",
        "skipped App.CartTests.Save\n  Issue #12\n  from /r/bin/App.Tests.dll (net10.0|x64)\n",
        "failed App.CartTests.Load (1ms)\n",
        "  from /r/bin/App.Tests.dll (net10.0|x64)\n",
        "  Expected 1 but was 2\n",
        "    at App.CartTests.Load() in /r/CartTests.cs:line 5\n",
        "    at System.Reflection.RuntimeMethodInfo.Invoke(Object obj)\n",
        "skipped App.CartTests.Print\n  Needs a printer\n  from /r/bin/App.Tests.dll (net10.0|x64)\n",
        "skipped App.CartTests.Drop\n  Issue #12\n  from /r/bin/App.Tests.dll (net10.0|x64)\n",
        "skipped by the app itself\n",
        "Test run summary: Failed!\n  total: 4\n  failed: 1\n  skipped: 3\n",
    );
    let argv = [&b"dotnet"[..], b"test"];
    let output = test_tools::dispatch_streams_argv(&argv, input.as_bytes(), b"", 2, false).unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        concat!(
            "Running tests from /r/bin/App.Tests.dll (net10.0|x64)\n",
            "failed App.CartTests.Load (1ms)\n",
            "  Expected 1 but was 2\n",
            "    at App.CartTests.Load() in /r/CartTests.cs:line 5\n",
            "skipped by the app itself\n",
            "skipped 2 tests: Issue #12\n",
            "skipped App.CartTests.Print: Needs a printer\n",
            "Test run summary: Failed!\n  total: 4\n  failed: 1\n  skipped: 3\n",
        )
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
            b"Running 2 tests using 2 workers\n  2 passed (1.2s)\n",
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
fn go_test_keeps_what_a_failing_test_printed() {
    let compacted = compact_go_test(concat!(
        "=== RUN   TestAdds\n",
        "adds printed\n",
        "--- PASS: TestAdds (0.00s)\n",
        "=== RUN   TestTotals\n",
        "debug total 30\n",
        "=== RUN   TestTotals/two\n",
        "    cart_test.go:9: mismatch:\n",
        "          want:\n",
        "            qty: 3\n",
        "        \n",
        "          hint: after a blank line\n",
        "--- FAIL: TestTotals (0.00s)\n",
        "    --- FAIL: TestTotals/two (0.00s)\n",
        "FAIL\n",
        "coverage: 40.0% of statements\n",
        "FAIL\texample.com/shop/cart\t0.7s\n",
        "ok printed\n",
        "PASS\n",
        "ok  \texample.com/shop/ok\t0.3s\n",
        "FAIL\n",
    ));

    assert_eq!(
        compacted,
        concat!(
            "debug total 30\n",
            "--- FAIL: TestTotals (0.00s)\n",
            "    cart_test.go:9: mismatch:\n",
            "          want:\n",
            "            qty: 3\n",
            "          hint: after a blank line\n",
            "    --- FAIL: TestTotals/two (0.00s)\n",
            "FAIL\texample.com/shop/cart\t0.7s\tcoverage: 40.0% of statements\n",
            "ok printed\n",
            "ok  \texample.com/shop/ok\t0.3s\n",
            "(tapas: omitted what 1 passed test printed; -run NAME shows it)\n",
        )
    );
}

#[test]
fn go_test_keeps_the_output_of_parallel_tests_apart() {
    let compacted = compact_go_test(concat!(
        "=== RUN   TestA\n",
        "=== PAUSE TestA\n",
        "=== RUN   TestB\n",
        "=== PAUSE TestB\n",
        "=== CONT  TestA\n",
        "a printed\n",
        "=== CONT  TestB\n",
        "b printed\n",
        "--- PASS: TestB (0.00s)\n",
        "=== NAME  TestA\n",
        "    a_test.go:9: wrong\n",
        "--- FAIL: TestA (0.10s)\n",
        "FAIL\n",
        "FAIL\texample.com/shop\t0.7s\n",
    ));
    assert_eq!(
        compacted,
        concat!(
            "a printed\n",
            "    a_test.go:9: wrong\n",
            "--- FAIL: TestA (0.10s)\n",
            "FAIL\texample.com/shop\t0.7s\n",
            "(tapas: omitted what 1 passed test printed; -run NAME shows it)\n",
        )
    );
}

#[test]
fn go_test_keeps_messages_below_their_failed_test() {
    let input = concat!(
        "two printed\n",
        "--- FAIL: TestC (0.00s)\n",
        "    --- FAIL: TestC/two (0.00s)\n",
        "        a_test.go:5: two bad\n",
        "--- FAIL: TestA (0.05s)\n",
        "    a_test.go:3: a wrong\n",
        "FAIL\texample.com/shop\t0.7s\n",
    );
    assert_eq!(compact_go_test(input), input);
}

#[test]
fn passing_go_test_shows_what_did_not_run_and_what_asked_tests_printed() {
    let run = |argv: &[&[u8]], report: &str| {
        let output =
            test_tools::dispatch_streams_argv(argv, report.as_bytes(), b"", 0, false).unwrap();
        String::from_utf8(output.stdout).unwrap()
    };
    let nothing = concat!(
        "testing: warning: no tests to run\n",
        "PASS\n",
        "ok  \texample.com/shop\t0.1s [no tests to run]\n",
    );
    assert_eq!(
        run(&[b"go", b"test", b"-run", b"Typo"], nothing),
        nothing.replace("PASS\n", "")
    );

    let verbose = concat!(
        "=== RUN   TestPays\n",
        "    a_test.go:5: needs a database\n",
        "--- SKIP: TestPays (0.00s)\n",
        "=== RUN   TestBills\n",
        "    a_test.go:5: needs a database\n",
        "--- SKIP: TestBills (0.00s)\n",
        "=== RUN   TestAdds\n",
        "    a_test.go:9: total 41\n",
        "--- PASS: TestAdds (0.00s)\n",
        "database left running\n",
        "PASS\n",
        "ok  \texample.com/shop\t0.7s\tcoverage: 41.2% of statements\n",
    );
    let skipped = "    a_test.go:5: needs a database\n--- SKIP: TestBills, TestPays (2 tests)\n";
    let omitted = "(tapas: omitted what 1 passed test printed; -run NAME shows it)\n";
    let printed = "    a_test.go:9: total 41\n--- PASS: TestAdds (0.00s)\n";
    let rest = "database left running\n\
                ok  \texample.com/shop\t0.7s\tcoverage: 41.2% of statements\n";
    assert_eq!(
        run(&[b"go", b"test", b"-v"], verbose),
        format!("{rest}{skipped}{omitted}")
    );
    assert_eq!(
        run(&[b"go", b"test", b"-v", b"-run=TestAdds"], verbose),
        format!("{printed}{rest}{skipped}")
    );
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
            "\tpanic: runtime error: index out of range [5] with length 3\n",
            "goroutine 18 [running]:\n",
            "example.com/shop.total(...)\n",
            "\t/Users/dev/shop/cart.go:12\n",
            "example.com/shop.TestTotal(0x1400011e9c0?)\n",
            "\t/Users/dev/shop/cart_test.go:9 +0x28\n",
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
            "  example.com/shop.(*Cart).Add()\n",
            "      /Users/dev/shop/cart.go:30 +0x44\n",
            "Previous read at 0x00c000014108 by goroutine 7:\n",
            "  example.com/shop.(*Cart).Len()\n",
            "      /Users/dev/shop/cart.go:35 +0x30\n",
            "--- FAIL: TestConcurrentAdd (0.00s)\n",
            "    testing.go:1490: race detected during execution of test\n",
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
fn pytest_keeps_duration_reports_even_when_configured_outside_argv() {
    for (heading, summary, exit) in [
        ("slowest 1 durations", "1 passed in 0.06s", 0),
        ("slowest durations", "1 failed in 0.06s", 1),
    ] {
        let report =
            format!("===== {heading} =====\n0.05s call     test_fast.py::test_slow\n{summary}\n");
        let output =
            test_tools::dispatch_streams_argv(&[b"pytest"], report.as_bytes(), b"", exit, false)
                .unwrap();
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(
            text.contains(heading) && text.contains("0.05s call     test_fast.py::test_slow\n")
        );
        assert!(text.ends_with(&format!("{summary}\n")));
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
fn pytest_shows_what_passed_tests_printed_above_the_total() {
    for (rows, printed) in [
        (
            "test_a.py::test_one PASSED [ 50%]\ntest_a.py::test_two PASSED [100%]\n",
            "",
        ),
        (
            "test_a.py::test_one total 41\nPASSED [ 50%]\ntest_a.py::test_two PASSED [100%]\n",
            "test_a.py::test_one total 41\n",
        ),
        ("test_a.py total 41\n..\n", "test_a.py total 41\n"),
    ] {
        let report = format!(
            "===== test session starts =====\nplatform linux\nrootdir: /r\n\
             seed: 7\ncollected 2 items\n\n{rows}\n===== 2 passed in 0.01s =====\n"
        );
        let output =
            test_tools::dispatch_streams_argv(&[b"pytest"], report.as_bytes(), b"", 0, false)
                .unwrap();
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!("seed: 7\n{printed}2 passed in 0.01s\n")
        );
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
        assert_eq!(output.stdout, b"4 passed in 0.02s\n");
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

#[test]
fn pytest_drops_the_passed_rows_of_parallel_runs_and_subtests() {
    // Cut from pytest 9.2 runs with pytest-xdist 3.9.
    let rows = "created: 2/2 workers\n2 workers [4 items]\n\nscheduling tests via LoadScheduling\n\n\
        test_s.py::test_ok[a b] \ntest_g.py::test_ok \n\
        [gw1] [ 25%] SUBPASSED[check 0] (i='0') test_s.py::test_ok[a b] \n\
        [gw1] [ 25%] PASSED test_s.py::test_ok[a b] \n\
        [gw0] [ 50%] PASSED test_g.py::test_ok \n\
        test_g.py::test_skip \ntest_s.py::test_last \n\
        [gw0] [ 75%] SKIPPED test_g.py::test_skip \n";
    let start = "============================= test session starts ==============================\n\
        platform linux -- Python 3.12.11, pytest-9.2.0, pluggy-1.7.0\n";
    let shown = "test_g.py::test_skip \n[gw0] [ 75%] SKIPPED test_g.py::test_skip \n";
    let run = |report: &str, exit| {
        let report = report.as_bytes();
        let output =
            test_tools::dispatch_streams_argv(&[b"pytest", b"-v"], report, b"", exit, false);
        String::from_utf8(output.unwrap().stdout).unwrap()
    };

    let passed = run(
        &format!(
            "{start}{rows}[gw1] [100%] PASSED test_s.py::test_last \n\n\
             ==== 3 passed, 1 skipped, 1 subtests passed in 75.31s (0:01:15) ====\n"
        ),
        0,
    );
    assert!(passed.contains(shown), "{passed}");
    assert!(
        !passed.contains("PASSED") && !passed.contains("test_last"),
        "{passed}"
    );

    // A worker that hangs prints only the name of its test.
    let failed = run(
        &format!(
            "{start}{rows}[gw0] [ 75%] FAILED test_g.py::test_bad \n\n\
             ==== FAILURES ====\n____ test_bad ____\nE   assert 2 != 2\n\
             ==== short test summary info ====\n\
             FAILED test_g.py::test_bad - assert 2 != 2\n\
             ==== 1 failed, 2 passed, 1 skipped, 1 subtests passed in 0.14s ====\n"
        ),
        1,
    );
    assert!(
        failed.contains("SKIPPED test_g.py::test_skip\ntest_bad\n")
            && failed.contains("test_s.py::test_last\n"),
        "{failed}"
    );
    assert!(!failed.contains("PASSED"), "{failed}");

    for summary in [
        "2 passed, 3 subtests passed in 0.01s",
        "2 passed in 75.31s (0:01:15)",
    ] {
        let report = format!(
            "{start}collected 2 items\n\ntest_a.py::test_one SUBPASSED[part] (i=0) [ 50%]\n\
             test_a.py::test_one PASSED [ 50%]\ntest_a.py::test_two PASSED [100%]\n\n\
             ==== {summary} ====\n"
        );
        assert_eq!(run(&report, 0), format!("{summary}\n"));
    }
}

#[test]
fn pytest_failures_keep_arguments_printed_output_and_the_chain_of_causes() {
    // Cut from pytest 9.2 runs of the same tests.
    let report = r#"============================= test session starts ==============================
platform linux -- Python 3.12.11, pytest-9.2.0, pluggy-1.7.0
cachedir: .pytest_cache
collected 4 items

test_cart.py::test_ok PASSED                                             [ 25%]
test_cart.py::test_nested FAILED                                         [ 50%]
test_cart.py::test_other FAILED                                          [ 75%]
test_cart.py::test_skip SKIPPED (later)                                  [100%]

=================================== FAILURES ===================================
_________________________________ test_nested __________________________________

    def test_nested():
        print("loading")
        try:
>           load("bad")

test_cart.py:26: 
_ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ 

kind = 'bad'

    def load(kind):
        if kind == "bad":
>           raise ValueError("first line")
E           ValueError: first line
E           
E             second detail

test_cart.py:10: ValueError

The above exception was the direct cause of the following exception:

    def test_nested():
        except ValueError as e:
>           raise KeyError("config") from e
E           KeyError: 'config'

test_cart.py:28: KeyError
----------------------------- Captured stdout call -----------------------------
loading
    indented output
>   printed by the test
=========================== short test summary info ============================
FAILED test_cart.py::test_nested - KeyError: 'config'
FAILED test_cart.py::test_other - a reason shown nowhere else
==================== 2 failed, 1 passed, 1 skipped in 0.01s ====================
"#;
    let shown = r#"platform linux -- Python 3.12.11, pytest-9.2.0, pluggy-1.7.0
collected 4 items
test_cart.py::test_skip SKIPPED (later)                                  [100%]
test_nested
>           load("bad")
test_cart.py:26:
kind = 'bad'
>           raise ValueError("first line")
E           ValueError: first line
E             second detail
test_cart.py:10: ValueError
The above exception was the direct cause of the following exception:
>           raise KeyError("config") from e
E           KeyError: 'config'
test_cart.py:28: KeyError
Captured stdout call
loading
    indented output
>   printed by the test
FAILED test_cart.py::test_nested
FAILED test_cart.py::test_other - a reason shown nowhere else
2 failed, 1 passed, 1 skipped in 0.01s
"#;
    let quiet = r#".F                                                                       [100%]
=================================== FAILURES ===================================
__________________________________ test_total __________________________________
test_cart.py:19: in test_total
    total = load("bad")
            ^^^^^^^^^^^
test_cart.py:10: in load
    return price(kind) + tax(kind)
           ^^^^^^^^^^^
E   ValueError: no price
=========================== short test summary info ============================
FAILED test_cart.py::test_total - ValueError: no price
1 failed, 1 passed, 1 warning in 0.01s
"#;
    let quiet_shown = r#"test_total
test_cart.py:19: in test_total
    total = load("bad")
test_cart.py:10: in load
    return price(kind) + tax(kind)
           ^^^^^^^^^^^
E   ValueError: no price
FAILED test_cart.py::test_total
1 failed, 1 passed, 1 warning in 0.01s
"#;
    for (report, shown) in [(report, shown), (quiet, quiet_shown)] {
        for stderr in [b"".as_slice(), b"plugin warning\n"] {
            let output = test_tools::dispatch_streams_argv(
                &[b"pytest"],
                report.as_bytes(),
                stderr,
                1,
                false,
            )
            .unwrap();
            assert_eq!(String::from_utf8(output.stdout).unwrap(), shown);
            assert_eq!(output.stderr, stderr);
        }
    }
}

#[test]
fn pytest_keeps_the_source_that_a_long_traceback_asks_for() {
    let progress = concat!(
        "============================= test session starts ==============================\n",
        "collected 2 items\n\n",
        "test_x.py::test_ok PASSED                                                [ 50%]\n",
        "test_x.py::test_deep FAILED                                              [100%]\n\n",
    );
    let failures = concat!(
        "=================================== FAILURES ===================================\n",
        "__________________________________ test_deep ___________________________________\n\n",
        "    def test_deep():\n",
        "        total = 12\n",
        ">       assert total < 7\n",
        "E       assert 12 < 7\n\n",
        "test_x.py:9: AssertionError\n",
        "=========================== short test summary info ============================\n",
        "FAILED test_x.py::test_deep - assert 12 < 7\n",
        "========================= 1 failed, 1 passed in 0.01s ==========================\n",
    );
    let report = [progress, failures].concat();
    for (arguments, whole) in [
        (&[b"pytest".as_slice(), b"--tb=long"][..], true),
        (&[b"pytest", b"--tb", b"long"], true),
        (&[b"pytest", b"--tb=short"], false),
    ] {
        let output =
            test_tools::dispatch_streams_argv(arguments, report.as_bytes(), b"", 1, false).unwrap();
        let output = String::from_utf8(output.stdout).unwrap();
        assert_eq!(output.ends_with(failures), whole, "{output}");
        assert!(!output.contains("test_ok"), "{output}");
    }
}

#[test]
fn pytest_shows_a_log_record_once() {
    // A quiet run that hides the summary, with a logging handler on stderr.
    let report = r#"FF                                                                       [100%]
=================================== FAILURES ===================================
___________________________________ test_save ___________________________________
>       assert 1 == 2
E       assert 1 == 2
test_app.py:9: AssertionError
----------------------------- Captured stderr call -----------------------------
INFO:app.db:connected to db1
printed by the test
WARNING:app.db:two
lines
INFO:app.db:connected to db1
INFO:app.db:connected to db1
ERROR:app.db:not in the log
------------------------------ Captured log call -------------------------------
INFO     app.db:test_app.py:5 connected to db1
WARNING  app.db:test_app.py:7 two
lines
INFO     app.db:test_app.py:8 connected to db1
___________________________________ test_load ___________________________________
>       assert 0
E       assert 0
test_app.py:13: AssertionError
----------------------------- Captured stderr call -----------------------------
ERROR:app.db:boom
Traceback (most recent call last):
ZeroDivisionError: division by zero
------------------------------ Captured log call -------------------------------
2026-12-25 10:38:01.204 ERROR    MainThread app.db:test_app.py:12 boom
Traceback (most recent call last):
ZeroDivisionError: division by zero
"#;
    let shown = r#"test_save
>       assert 1 == 2
E       assert 1 == 2
test_app.py:9: AssertionError
Captured stderr call
printed by the test
INFO:app.db:connected to db1
ERROR:app.db:not in the log
Captured log call
INFO     app.db:test_app.py:5 connected to db1
WARNING  app.db:test_app.py:7 two
lines
INFO     app.db:test_app.py:8 connected to db1
test_load
>       assert 0
E       assert 0
test_app.py:13: AssertionError
Captured log call
2026-12-25 10:38:01.204 ERROR    MainThread app.db:test_app.py:12 boom
Traceback (most recent call last):
ZeroDivisionError: division by zero
"#;
    let output =
        test_tools::dispatch_streams_argv(&[b"pytest"], report.as_bytes(), b"", 1, false).unwrap();
    assert_eq!(String::from_utf8(output.stdout).unwrap(), shown);
}

#[test]
fn pytest_folds_a_long_run_of_log_records_from_one_line() {
    let record = |level: &str, entity: usize| {
        format!("10:38:02 {level}     MainThread app.registry:registry.py:18 Added {entity}\n")
    };
    let records = |level: &str, entities: std::ops::RangeInclusive<usize>| {
        entities
            .map(|entity| record(level, entity))
            .collect::<String>()
    };
    let shown = |log: &str| {
        let report = format!(
            "============================= test session starts ==============================\n\
             ................................................................. [   65/12641]\n\
             .....F                                                            [12641/12641]\n\
             =================================== FAILURES ===================================\n\
             ___________________________________ test_save ___________________________________\n\
             >       assert 0\nE       assert 0\ntest_app.py:9: AssertionError\n\
             ------------------------------ Captured log call -------------------------------\n{log}\
             ================== 1 failed, 12640 passed in 61.00s (0:01:01) ==================\n"
        );
        let output =
            test_tools::dispatch_streams_argv(&[b"pytest"], report.as_bytes(), b"", 1, false)
                .unwrap();
        let output = String::from_utf8(output.stdout).unwrap();
        output
            .strip_prefix(
                "test_save\n>       assert 0\nE       assert 0\n\
                 test_app.py:9: AssertionError\nCaptured log call\n",
            )
            .and_then(|log| log.strip_suffix("1 failed, 12640 passed in 61.00s (0:01:01)\n"))
            .unwrap_or_else(|| panic!("{output}"))
            .to_owned()
    };

    assert_eq!(
        shown(&records("INFO", 1..=12)),
        format!(
            "{}[6 more from app.registry:registry.py:18]\n{}",
            records("INFO", 1..=3),
            records("INFO", 10..=12)
        )
    );
    let short = records("INFO", 1..=9);
    let warnings = records("WARNING", 1..=12);
    let interrupted = format!("{short}printed\n{short}");
    for log in [short, warnings, interrupted] {
        assert_eq!(shown(&log), log);
    }
}

#[test]
fn cargo_test_drops_the_passed_tests_after_the_failures_of_deno() {
    let input = "running 2 tests\ntest a.ts ... ok (3ms)\ntest b.ts ... fail (5ms)\nfailures:\n\
                 ---- b.ts ----\ntest printed ... ok\nerror: want 1\nfailed tests:\n    b.ts\n     \
                 Running specs\ntest c.ts ... ok (87ms)\ntest d.ts ... ignored\ntest e.ts ... fail (1ms)\n";
    let output =
        test_tools::dispatch_streams_argv(&[b"cargo", b"test"], input.as_bytes(), b"", 1, false)
            .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "test b.ts ... fail (5ms)\n---- b.ts ----\ntest printed ... ok\nerror: want 1\n\
         test e.ts ... fail (1ms)\n"
    );
}

#[test]
fn scripts_keep_failures_and_printed_text_of_deno_test() {
    let grey = |text: &str| format!("\u{1b}[0m\u{1b}[38;5;245m{text}\u{1b}[0m");
    let ok = |name: &str| {
        format!(
            "{name} ... \u{1b}[0m\u{1b}[32mok\u{1b}[0m {}\n",
            grey("(1ms)")
        )
    };
    let stdout = [
        "Building ...\n",
        &grey("running 4 tests from ./a_test.ts"),
        "\n",
        &ok("adds"),
        "prints ...\n",
        &grey("------- output -------"),
        "\nx ... ok (1ms)\n",
        &grey("----- output end -----"),
        "\n",
        &ok("prints"),
        "group ...\n",
        &ok("  first"),
        "  second ...\n",
        &ok("    inner"),
        &ok("  second"),
        "  bad ... FAILED (0ms)\ngroup ... FAILED (due to 1 failed step) (1ms)\n",
        "running 1 test from ./b_test.ts\ngroup ok ...\n",
        &ok("  step"),
        &ok("group ok"),
        "\n ERRORS \n\ngroup ... bad => ./a_test.ts:10:11\nerror: Error: a !== b\n",
        "    at eq (file:///p/a_test.ts:1:58)\n",
        "    at innerWrapped (ext:cli/40_test.js:300:11)\n",
        "\n FAILURES \n\ngroup ... bad => ./a_test.ts:10:11\n",
        "\nFAILED | 3 passed (4 steps) | 1 failed (1 step) (5ms)\n\n",
        &grey("./c_test.ts => "),
        &ok("in parallel"),
        "uploaded ... ok (1ms)\nCheck http://localhost:3000/health\n",
    ]
    .concat();
    let stderr = "Check a_test.ts\nCheck b_test.ts\nerror: Test failed\n";
    let output = tapas::filters::build::dispatch_streams_argv(
        &[b"make", b"test"],
        stdout.as_bytes(),
        stderr.as_bytes(),
        1,
        false,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "Building ...\nprints ...\n------- output -------\nx ... ok (1ms)\n\
         ----- output end -----\ngroup ...\n  bad ... FAILED (0ms)\n\
         group ... FAILED (due to 1 failed step) (1ms)\n ERRORS\n\
         group ... bad => ./a_test.ts:10:11\nerror: Error: a !== b\n    \
         at eq (file:///p/a_test.ts:1:58)\n\
         FAILED | 3 passed (4 steps) | 1 failed (1 step) (5ms)\nuploaded ... ok (1ms)\n\
         Check http://localhost:3000/health\n"
    );
    assert_eq!(output.stderr, b"error: Test failed\n");
}

#[test]
fn pest_and_artisan_test_keep_failures_skips_and_totals() {
    let report = "\u{1b}[39;1m\u{1b}[0m\n   PASS  Tests\\Unit\\RulesTest\n  \u{1b}[32m✓\u{1b}[39m it adds   0.01s  \n\n\
                  \u{20}  FAIL  Tests\\Unit\\FileTest\n  ⨯ it reads a file   0.02s  \n  ✓ it writes   0.01s  \n\n\
                  \u{20}  WARN  Tests\\Unit\\VideoTest\n  - it converts → No ffmpeg   0.01s  \n  \
                  ────────────────────────────────────────\n   FAILED  Tests\\Unit\\FileTest > it reads a file\n  \
                  Failed asserting that '\n  ✓ expected\n' is true.\n\n  at tests/Unit/FileTest.php:27\n  \
                  ➜  27▕     expect($file)->toBeFile();\n\n\n  Tests:    1 failed, 1 skipped, 2 passed (4 assertions, 1 cached)\n  Duration: 0.21s\n";
    let expected = "   FAIL  Tests\\Unit\\FileTest\n  ⨯ it reads a file   0.02s\n   WARN  Tests\\Unit\\VideoTest\n  \
                    - it converts → No ffmpeg   0.01s\n   FAILED  Tests\\Unit\\FileTest > it reads a file\n  \
                    Failed asserting that '\n  ✓ expected\n' is true.\n\n  at tests/Unit/FileTest.php:27\n  \
                    ➜  27▕     expect($file)->toBeFile();\n\n\n  Tests:    1 failed, 1 skipped, 2 passed (4 assertions, 1 cached)\n  Duration: 0.21s\n";
    for argv in [
        &[b"pest".as_slice()][..],
        &[b"artisan", b"test"],
        &[b"composer", b"test"],
    ] {
        let run = |input: &str| {
            let output = test_tools::dispatch_streams_argv(argv, input.as_bytes(), b"", 1, false);
            String::from_utf8(output.unwrap().stdout).unwrap()
        };
        assert!(run(report).ends_with(expected), "{}", run(report));
        assert!(!run(report).contains("it adds"));
        // The last test of a run that crashed shows where.
        let crashed = report.split("  Tests:").next().unwrap();
        assert!(run(crashed).contains("it writes"));
        let stopped = "   PASS  Tests\\Unit\\ATest\n  ✓ it one\n  ✓ it two\nSegmentation fault\n";
        assert_eq!(
            run(&format!("{stopped}{report}")).split("\n   FAIL").next(),
            Some("   PASS  Tests\\Unit\\ATest\n  ✓ it two\nSegmentation fault")
        );
    }
}

#[test]
fn task_runners_shorten_the_test_reports_between_their_own_lines() {
    let passed = "============================= test session starts ==============================\n\
                  platform linux -- Python 3.12.1, pytest-8.3.2, pluggy-1.5.0\n\
                  collected 3 items\n\n\
                  test_a.py::test_one PASSED                                               [ 33%]\n\
                  test_a.py::test_two SKIPPED (no network)                                 [ 66%]\n\
                  test_a.py::test_three PASSED                                             [100%]\n\n\
                  ========================= 2 passed, 1 skipped in 0.02s =========================\n";
    let failed = "============================= test session starts ==============================\n\
                  collected 2 items\n\n\
                  test_b.py::test_one PASSED                                               [ 50%]\n\
                  test_b.py::test_two FAILED                                               [100%]\n\n\
                  =================================== FAILURES ===================================\n\
                  ___________________________________ test_two ___________________________________\n\
                  >       assert 0\nE       assert 0\ntest_b.py:5: AssertionError\n\
                  ========================= 1 failed, 1 passed in 0.03s ==========================\n";
    let input = format!("pytest unit\n{passed}unit done\npytest e2e\n{failed}uploaded 2 PASSED\n");
    for argv in [
        &[b"make".as_slice(), b"test"][..],
        &[b"just", b"test"],
        &[b"nox"],
        &[b"tox"],
        &[b"deno", b"task", b"test"],
        &[b"nx", b"run-many", b"-t", b"test"],
        &[b"lerna", b"run", b"test"],
        &[b"docker", b"exec", b"api", b"sh", b"-c", b"pytest"],
        &[b"docker", b"compose", b"run", b"api", b"./test"],
        &[b"docker-compose", b"exec", b"api", b"./test"],
        &[b"npm", b"test"],
        &[b"npm", b"run", b"check"],
    ] {
        let dispatch = if argv[0] == b"npm" {
            test_tools::dispatch_streams_argv
        } else {
            tapas::filters::build::dispatch_streams_argv
        };
        let output = dispatch(argv, input.as_bytes(), b"", 1, false).unwrap();
        let output = String::from_utf8(output.stdout).unwrap();
        for gone in ["test_one PASSED", "test_three", "== test session"] {
            assert!(!output.contains(gone), "{gone}: {output}");
        }
        for kept in [
            "pytest unit\n",
            "test_two SKIPPED (no network)",
            "2 passed, 1 skipped in 0.02s",
            "unit done\npytest e2e\n",
            "E       assert 0\ntest_b.py:5: AssertionError\n",
            "1 failed, 1 passed in 0.03s",
            "uploaded 2 PASSED\n",
        ] {
            assert!(output.contains(kept), "{kept}: {output}");
        }
    }
}

#[test]
fn svelte_and_astro_checks_name_each_repeated_finding_once() {
    let for_agents = r#"1798205089051 START "/r"
1798205089051 WARNING "src/A.svelte" 6:1 "`<img>` element should have an \"alt\"\nhttps://svelte.dev/e/a11y_alt"
1798205089051 ERROR "src/A.svelte" 3:7 "Type 'A' is not assignable.\n  Types of 'x' differ."
1798205089052 WARNING "src/B.svelte" 9:2 "`<img>` element should have an \"alt\"\nhttps://svelte.dev/e/a11y_alt"
1798205089052 COMPLETED 92 FILES 1 ERRORS 2 WARNINGS 2 FILES_WITH_PROBLEMS
"#;
    let findings = "src/A.svelte:6:1\n\
                    src/B.svelte:9:2 warning a11y_alt: `<img>` element should have an \"alt\"\n\
                    src/A.svelte:3:7 error Type 'A' is not assignable.\n  Types of 'x' differ.\n";
    let for_people = r#"Loading svelte-check in workspace: /r
Getting Svelte diagnostics...

/r/src/A.svelte:6:1
Warn: `<img>` element should have an "alt"
https://svelte.dev/e/a11y_alt (svelte)

<img src="a.png">
<p>last (ts)</p>

/r/src/A.svelte:3:7
Error: Type 'A' is not assignable.
  Types of 'x' differ. (ts)
let a: A = b;

/r/src/B.svelte:9:2
Warn: `<img>` element should have an "alt"
https://svelte.dev/e/a11y_alt (svelte)
<img src="b.png">

/r/src/B.svelte:9:4
Error: No excerpt (ts)

FATAL ERROR: heap out of memory
 1: node::Abort()

====================================
svelte-check found 1 error and 2 warnings in 2 files
"#;
    let crash = "src/B.svelte:9:4 error No excerpt\n\
                 FATAL ERROR: heap out of memory\n 1: node::Abort()\n";
    let astro = "src/a.astro:5:9 - error ts(2339): No 'foo'.\n\n5 <div>{x.foo}</div>\n          ~~~\n\
                 src/b.astro:7:1 - error ts(2339): No 'foo'.\n\n7 {x.foo}\n     ~~~\n\
                 src/b.astro:3:7 - warning ts(6133): 'unused' is never read.\n\n3 const unused = 1;\n        ~~~~~~\n\n\
                 Result (2 files): \n- 2 errors\n";
    let astro_findings = "src/a.astro:5:9\nsrc/b.astro:7:1 ts(2339): No 'foo'.\n\
                          src/b.astro:3:7 warning ts(6133): 'unused' is never read.\n\
                          Result (2 files):\n- 2 errors\n";
    for (command, input, expected) in [
        (
            "svelte-check",
            for_agents,
            format!("{findings}COMPLETED 92 FILES 1 ERRORS 2 WARNINGS 2 FILES_WITH_PROBLEMS\n"),
        ),
        (
            "svelte-check",
            for_people,
            format!(
                "Getting Svelte diagnostics...\n{findings}{crash}====================================\n\
                 svelte-check found 1 error and 2 warnings in 2 files\n"
            ),
        ),
        ("astro", astro, astro_findings.to_owned()),
    ] {
        let argv = [command.as_bytes(), b"check"];
        let output = test_tools::dispatch_streams_argv(&argv, input.as_bytes(), b"", 1, false);
        assert_eq!(String::from_utf8(output.unwrap().stdout).unwrap(), expected);
    }
}

#[test]
fn reports_in_colour_get_as_short_as_plain_ones() {
    let vitest = " ~32m\u{2713}~39m a.test.ts~2m > ~22madds~32m 1~2mms~22m~39m\n\n\
                  ~2m Test Files ~22m ~1m~32m1 passed~39m~22m~90m (1)~39m\n\
                  ~2m      Tests ~22m ~1m~32m1 passed~39m~22m~90m (1)~39m\n\
                  ~2m   Start at ~22m 14:08:15\n~2m   Duration ~22m 72ms\n";
    let stylelint = "\na.css\n  ~2m1:9~22m  ~31m\u{2716}~39m  Unknown property     ~2mproperty-no-unknown~22m\n\n\
                     ~31m\u{2716}~39m 1 problem (~31m1 error~39m, ~33m0 warnings~39m)\n";
    let playwright = "\n~2mRunning ~22m1~2m test using ~22m1~2m worker~22m\n\n\
                      \x20 ~32m\u{2713}~39m  ~2m1 ~22ma.spec.js:2:1 \u{203a} adds~2m (2ms)~22m\n\n\
                      ~32m  1 passed~39m~2m (346ms)~22m\n";
    let rspec = "~32m.~0m~31mF~0m\n\nFailures:\n\n  1) Cart adds\n     ~31mFailure/Error: ~0mfail\n\n\
                 Finished in ~1m0.01~0m seconds (files took 0.1 seconds to load)\n\
                 ~31m2 examples, 1 failure~0m\n";
    for (argv, report) in [
        ([b"npm".as_slice(), b"run", b"check"], vitest),
        ([b"npm", b"run", b"lint"], stylelint),
        ([b"npm", b"run", b"specs"], rspec),
        ([b"playwright", b"test", b"--workers=1"], playwright),
        ([b"rspec", b"spec", b"--force-color"], rspec),
    ] {
        // `~32m` stands for a colour code.
        let colour = report.replace('~', "\x1b[");
        let mut plain = String::new();
        for (index, part) in report.split('~').enumerate() {
            let code = if index == 0 {
                0
            } else {
                part.find('m').unwrap() + 1
            };
            plain.push_str(&part[code..]);
        }
        let shown = |input: &str| {
            let output = test_tools::dispatch_streams_argv(&argv, input.as_bytes(), b"", 1, false);
            String::from_utf8(output.unwrap().stdout).unwrap()
        };
        assert_eq!(shown(&colour), shown(&plain));
        assert!(shown(&plain).len() < plain.len(), "{plain}");
    }
}

/// CMake's `make test` runs ctest too.
#[test]
fn failed_ctest_runs_drop_only_passed_tests() {
    let kept = [
        "Test project /shop/build\n",
        "13/15 Test #13: cart.total .......................***Failed    0.01 sec\n",
        "Start 9 of 9: expected 3, got 4\n\n",
        "15/15 Test #15: net.skip .........................***Skipped   0.01 sec\n\n",
        "92% tests passed, 1 tests failed out of 14\n\n",
        "The following tests FAILED:\n\t 13 - cart.total (Failed)\n",
    ];
    let report = [
        kept[0],
        "      Start  1: unit.pass1\n",
        " 1/15 Test  #1: unit.pass1 .......................   Passed    0.01 sec\n",
        "      Start 13: cart.total\n",
        kept[1],
        kept[2],
        kept[3],
        kept[4],
        kept[5],
    ]
    .concat();
    let errors = b"Errors while running CTest\n";
    let output =
        test_tools::dispatch_streams_argv(&[b"ctest"], report.as_bytes(), errors, 8, false)
            .unwrap();
    assert_eq!(String::from_utf8(output.stdout).unwrap(), kept.concat());
    assert_eq!(output.stderr, errors);

    // Stopped before the summary, which would name the failed tests.
    let stopped = &report[..report.find("92%").unwrap()];
    let output =
        test_tools::dispatch_streams_argv(&[b"ctest"], stopped.as_bytes(), b"", 1, false).unwrap();
    assert_eq!(output.evidence, EvidenceClass::ByteExact);
}

#[test]
fn playwright_install_keeps_only_the_progress_of_a_stopped_download() {
    let bar = |blocks, percent| format!("|{:<8}| {percent:>3}% of 1.4 MiB\n", "■".repeat(blocks));
    let output = |log: &str| {
        let argv = [&b"playwright"[..], b"install"];
        let output = test_tools::dispatch_streams_argv(&argv, log.as_bytes(), b"", 0, false);
        String::from_utf8(output.unwrap().stdout).unwrap()
    };
    let start =
        "Downloading FFmpeg (playwright ffmpeg v1013) from https://cdn.example/ffmpeg.zip\n";
    let done = "FFmpeg (playwright ffmpeg v1013) downloaded to /cache/ffmpeg-1013\n";
    let finished = [start, &bar(0, 0), &bar(4, 50), &bar(8, 100), done].concat();
    let stopped = [start, &bar(0, 0), &bar(4, 50), "Error: socket hang up\n"].concat();
    assert_eq!(
        output(&(finished + &stopped)),
        [start, done, start, &bar(4, 50), "Error: socket hang up\n"].concat()
    );
}
