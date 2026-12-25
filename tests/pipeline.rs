use std::io::Cursor;

use tapas::filters::{EvidenceClass, FilterError, FilterOutput};
use tapas::pipeline::{self, FilterSpec, MAX_PIPE_INPUT_BYTES};
use tapas::signals::Signals;

fn always(_: &[u8]) -> bool {
    true
}

fn first(_: &[u8]) -> Result<FilterOutput, FilterError> {
    Ok(FilterOutput::new(
        b"first\n".to_vec(),
        EvidenceClass::FactComplete,
    ))
}

fn second(_: &[u8]) -> Result<FilterOutput, FilterError> {
    Ok(FilterOutput::new(
        b"second\n".to_vec(),
        EvidenceClass::FactComplete,
    ))
}

fn fails_after_candidate(_: &[u8]) -> Result<FilterOutput, FilterError> {
    let _discarded_candidate = b"partial compact output".to_vec();
    Err(FilterError::InvalidInput)
}

#[test]
fn empty_and_arbitrary_bytes_pass_through() {
    assert_eq!(pipeline::filter_bytes(b""), b"");

    let bytes: Vec<u8> = (0..=u8::MAX).collect();
    assert_eq!(pipeline::filter_bytes(&bytes), bytes);

    let invalid = b"valid prefix\xff\xfe  repeated   spaces\n";
    assert_eq!(pipeline::filter_bytes(invalid), invalid);
}

#[test]
fn first_match_wins_and_filter_errors_are_transactional() {
    let first_match = [
        FilterSpec::new("first", tapas::filters::generic::always, always, first),
        FilterSpec::new("second", tapas::filters::generic::always, always, second),
    ];
    assert_eq!(
        pipeline::dispatch_with_filters(b"long raw input\n", &first_match),
        b"first\n"
    );

    let failing = [FilterSpec::new(
        "failing",
        tapas::filters::generic::always,
        always,
        fails_after_candidate,
    )];
    assert_eq!(
        pipeline::dispatch_with_filters(b"raw\n", &failing),
        b"raw\n"
    );
}

#[test]
fn inspection_limit_transitions_to_raw_without_duplication() {
    let below = vec![0; MAX_PIPE_INPUT_BYTES - 1];
    let exact = vec![b'x'; MAX_PIPE_INPUT_BYTES];
    let above = vec![b'x'; MAX_PIPE_INPUT_BYTES + 1];

    let mut below_out = Vec::new();
    pipeline::run(&mut Cursor::new(&below), &mut below_out).unwrap();
    assert_eq!(below_out, below);

    for input in [&exact, &above] {
        let mut output = Vec::new();
        pipeline::run(&mut Cursor::new(input), &mut output).unwrap();
        assert_eq!(&output, input);
    }
}

#[test]
fn json_passthrough_and_generic_text_compaction_match_the_oracle() {
    let json = b"{\n  \"message\": \"x y\",\n  \"count\": 2\n}\n";
    assert_eq!(pipeline::filter_bytes(json), json);

    let mut large_json = b"{\n  \"items\": [\n".to_vec();
    large_json.extend(std::iter::repeat_n(b' ', 5 * 1024));
    large_json.extend_from_slice(b"]\n}\n");
    assert_eq!(pipeline::filter_bytes(&large_json), large_json);

    let mut noisy = Vec::new();
    for _ in 0..300 {
        noisy.extend_from_slice(b"\x1b[32mbuild    complete\x1b[0m   \n");
    }
    let compact = pipeline::filter_bytes(&noisy);
    let rendered = String::from_utf8(compact).unwrap();
    assert!(rendered.contains("build complete"));
    assert!(rendered.contains("300"));
    assert!(!rendered.contains("\x1b["));

    let dispatch = pipeline::filter(&noisy);
    assert_eq!(dispatch.filter_name, "generic");
    assert_eq!(dispatch.evidence, EvidenceClass::PotentiallyLossy);

    let repeated_invalid = b"invalid \xff\xfe diagnostic\n".repeat(300);
    assert_eq!(
        pipeline::filter_bytes(&repeated_invalid),
        b"invalid \xff\xfe diagnostic \xc3\x97300\n"
    );
}

#[test]
fn generic_compaction_does_not_double_count_a_line_seen_twice() {
    let pad = " ".repeat(4100);
    for (input, expected) in [
        (format!("A\nB\nA\n{pad}\n"), "A\nB\nA\n\n"),
        (format!("A\nA\nB\n{pad}\n"), "A ×2\nB\n\n"),
        (format!("A\nB\nA\nB\n{pad}\n"), "A\nB\nA\nB\n\n"),
        (format!("A\nB\nA\nC\nA\n{pad}\n"), "A\nB\nA\nC\nA\n\n"),
    ] {
        assert_eq!(
            pipeline::filter_bytes(input.as_bytes()),
            expected.as_bytes(),
            "{input:?}"
        );
    }
}

fn numbered_prose(prefix: &str, count: usize) -> String {
    (0..count)
        .map(|index| {
            format!("{prefix} paragraph {index} explains one more detail of the change.\n")
        })
        .collect()
}

#[test]
fn generic_compaction_keeps_every_markdown_fence() {
    let mut markdown = String::from("# Guide\n\n");
    for block in 0..5 {
        markdown.push_str(&numbered_prose(&format!("Section {block}"), 20));
        markdown.push_str("\n```rust\n");
        markdown.push_str(&format!("fn example_{block}() {{\n    run();\n}}\n"));
        markdown.push_str("```\n\n");
    }
    assert!(markdown.len() > 4 * 1024);

    let dispatch = pipeline::filter(markdown.as_bytes());
    assert_eq!(dispatch.filter_name, "generic");
    let rendered = String::from_utf8(dispatch.bytes.into_owned()).unwrap();
    assert_eq!(rendered.lines().filter(|line| *line == "```").count(), 5);
    assert_eq!(
        rendered
            .lines()
            .filter(|line| line.starts_with("```"))
            .count(),
        10
    );
    assert_eq!(rendered, markdown);
    assert_eq!(dispatch.evidence, EvidenceClass::FactComplete);
}

#[test]
fn generic_compaction_collapses_only_consecutive_runs_and_keeps_blank_lines() {
    let pad = " ".repeat(4100);
    let input = format!("\nA\nA\nA\n\nB\n\n\nA\nB\n{pad}\n");
    let dispatch = pipeline::filter(input.as_bytes());
    assert_eq!(
        String::from_utf8(dispatch.bytes.into_owned()).unwrap(),
        "\nA ×3\n\nB\n\nA\nB\n\n"
    );
    assert_eq!(dispatch.evidence, EvidenceClass::PotentiallyLossy);
}

#[test]
fn deterministic_random_bytes_fail_open() {
    let mut state = 0x9e37_79b9_u32;
    let mut bytes = Vec::with_capacity(8 * 1024);
    for _ in 0..bytes.capacity() {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        bytes.push((state >> 24) as u8);
    }

    let dispatch = pipeline::filter(&bytes);
    assert_eq!(dispatch.bytes, bytes);
    assert_eq!(dispatch.filter_name, "passthrough");
    assert_eq!(dispatch.evidence, EvidenceClass::ByteExact);
}

#[test]
fn signal_classifier_gates_are_supersets_for_known_needles() {
    let samples = [
        (
            b"test result: FAILED".as_slice(),
            Signals::cargo_test as fn(Signals) -> bool,
        ),
        (b"Test Suites: 1 failed".as_slice(), Signals::jest),
        (b"src/main.ts(1,2): error TS1234".as_slice(), Signals::tsc),
        (
            b"=== RUN TestThing\n--- FAIL: TestThing".as_slice(),
            Signals::go_test,
        ),
        (
            b"test session starts\n1 failed in 0.2s".as_slice(),
            Signals::pytest,
        ),
        (b"added 42 packages".as_slice(), Signals::npm_install),
    ];

    for (input, gate) in samples {
        assert!(
            gate(Signals::compute(input)),
            "missing signal for {input:?}"
        );
    }
}

#[test]
fn signal_classifier_accepts_the_frozen_positive_fixtures() {
    let fixtures = [
        (
            include_bytes!("regression/fixtures/cargo_test_failing.txt").as_slice(),
            Signals::cargo_test as fn(Signals) -> bool,
        ),
        (
            include_bytes!("regression/fixtures/jest_failing.txt").as_slice(),
            Signals::jest,
        ),
        (
            include_bytes!("regression/fixtures/mocha_failing.txt").as_slice(),
            Signals::js_test,
        ),
        (
            include_bytes!("regression/fixtures/node_test_failing.txt").as_slice(),
            Signals::js_test,
        ),
        (
            include_bytes!("regression/fixtures/tsc_errors.txt").as_slice(),
            Signals::tsc,
        ),
        (
            include_bytes!("regression/fixtures/go_test_v.txt").as_slice(),
            Signals::go_test,
        ),
        (
            include_bytes!("regression/fixtures/pytest_failing.txt").as_slice(),
            Signals::pytest,
        ),
        (
            include_bytes!("regression/fixtures/npm_install.txt").as_slice(),
            Signals::npm_install,
        ),
        (
            include_bytes!("regression/fixtures/pnpm_install.txt").as_slice(),
            Signals::npm_install,
        ),
        (
            include_bytes!("regression/fixtures/bun_install.txt").as_slice(),
            Signals::npm_install,
        ),
        (
            include_bytes!("regression/fixtures/yarn_install.txt").as_slice(),
            Signals::npm_install,
        ),
        (
            include_bytes!("regression/fixtures/composer_require.txt").as_slice(),
            Signals::npm_install,
        ),
    ];

    for (input, gate) in fixtures {
        assert!(gate(Signals::compute(input)));
    }
}

#[test]
fn pipe_chain_matches_container_package_and_curl_oracles() {
    let kubectl = include_bytes!("regression/fixtures/kubectl_pods.txt");
    let kubectl_output = pipeline::filter_bytes(kubectl);
    assert!(kubectl_output.starts_with(b"NAME READY STATUS RESTARTS AGE\n"));

    let docker = pipeline::filter_bytes(include_bytes!("regression/fixtures/docker_ps.txt"));
    assert!(docker.starts_with(b"CONTAINER ID IMAGE COMMAND CREATED STATUS PORTS NAMES\n"));

    let npm = include_bytes!("regression/fixtures/npm_install.txt");
    assert_eq!(
        pipeline::filter_bytes(npm),
        concat!(
            "deprecated lodash.isequal@4.5.0: This package is deprecated. Use require('node:util').isDeepStrictEqual instead.\n",
            "deprecated rimraf@3.0.2: Rimraf versions prior to v4 are no longer supported\n",
            "deprecated inflight@1.0.6: This module is not supported, and leaks memory.\n",
            "deprecated glob@7.2.3: Glob versions prior to v9 are no longer supported\n",
            "deprecated querystring@0.2.0: The querystring API is considered Legacy.\n",
            "added 847 packages, and audited 848 packages in 12s\n",
            "found 2 vulnerabilities (1 moderate, 1 high)\n",
            "run `npm audit` for details\n",
        )
        .as_bytes()
    );

    // Text that only mentions the words of an installer, or only has the shape
    // of a listing, is not a report.
    let numbered = (1..=20)
        .map(|id| format!("{id}\tcustomer {id}\n"))
        .collect::<String>();
    for text in [
        "4f1c2ab added support for scoped packages\n9d3e001 fix the login page\n",
        "When npm WARN appears, ignore it.\n",
        "1 Alice paid 40 EUR to Bob for the rent of flat 7\n",
        &numbered,
    ] {
        assert_eq!(pipeline::filter_bytes(text.as_bytes()), text.as_bytes());
    }

    let curl = include_bytes!("regression/fixtures/curl_v_example.stderr.txt");
    assert_eq!(
        pipeline::filter_bytes(curl),
        concat!(
            "* Connected to example.com (93.184.216.34) port 443\n",
            "* SSL connection using TLSv1.3 / TLS_AES_256_GCM_SHA384\n",
            "*   subject: CN=example.com\n",
            "*   start date: Apr  1 00:00:00 2024 GMT\n",
            "*   expire date: Jun 30 23:59:59 2024 GMT\n",
            "*   issuer: C=US; O=Let's Encrypt; CN=R3\n",
            "> GET / HTTP/2\n",
            "> Host: example.com\n",
            "> User-Agent: curl/8.0.1\n",
            "> accept: */*\n",
            "< HTTP/2 200\n",
            "< content-type: text/html; charset=UTF-8\n",
            "< content-length: 182\n",
            "< date: Mon, 22 Apr 2024 12:00:00 GMT\n",
        )
        .as_bytes()
    );
}

#[test]
fn pipe_mode_preserves_non_curl_marked_up_text() {
    let cases: &[&[u8]] = &[
        b"* first task\nsecond descriptive line\n",
        b"> quoted line\n* bullet\n",
        b"<html><body>hello</body></html>\n* bullet\n",
    ];

    for input in cases {
        assert_eq!(
            tapas::pipeline::filter_bytes(input),
            input.to_vec(),
            "input: {}",
            String::from_utf8_lossy(input),
        );
    }
}

#[test]
fn fused_default_routes_preserve_filter_identity_and_evidence() {
    for (input, expected_filter, expected_evidence) in [
        (
            include_bytes!("regression/fixtures/git_status_conflict.txt").as_slice(),
            "git",
            EvidenceClass::FactComplete,
        ),
        (
            include_bytes!("regression/fixtures/cargo_test_failing.txt").as_slice(),
            "test-tools",
            EvidenceClass::FactComplete,
        ),
        (
            include_bytes!("regression/fixtures/ls_la.txt").as_slice(),
            "listing",
            EvidenceClass::PotentiallyLossy,
        ),
    ] {
        let dispatch = pipeline::filter(input);
        assert_eq!(dispatch.filter_name, expected_filter);
        assert_eq!(dispatch.evidence, expected_evidence);
        assert_ne!(dispatch.bytes.as_ref(), input);
    }
}

#[test]
fn a_drawn_table_is_not_taken_for_a_tree() {
    let table = "┌───┬─────┐\n│ a │  b  │\n├───┼─────┤\n│ 1 │ x y │\n└───┴─────┘\n";
    assert_eq!(pipeline::filter_bytes(table.as_bytes()), table.as_bytes());
}
