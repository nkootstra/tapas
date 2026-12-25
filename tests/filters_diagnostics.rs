use tapas::filters::{EvidenceClass, StreamFilterOutput, diagnostics};
mod common;
use common::fixture;

#[test]
fn mypy_pretty_reports_keep_messages_and_name_the_column() {
    let input = concat!(
        "\x1b[31msrc/a.py:10: error: Incompatible types in assignment (expression has type\x1b[0m\n",
        "\"str\", variable has type \"int\")  [assignment]\n",
        "\x1b[36m    x: int = \"foo\"\x1b[0m\n",
        "\x1b[36m             ^~~~~\x1b[0m\n",
        "src/a.py:14: error: No overload variant of \"get\" matches argument type \"str\"\n",
        "[call-overload]\n",
        "        d.get(\"a\")\n",
        "        ^~~~~~~~~~\n",
        "src/a.py:14: note: Possible overload variants:\n",
        "src/a.py:14: note:     def get(self, int) -> str\n",
        "Found 2 errors in 1 file\n",
    );
    let expected = concat!(
        "src/a.py\n",
        "  10:10 error: Incompatible types in assignment (expression has type\n",
        "\"str\", variable has type \"int\")  [assignment]\n",
        "  14:5 error: No overload variant of \"get\" matches argument type \"str\"\n",
        "[call-overload]\n",
        "    note: Possible overload variants:\n",
        "    note:     def get(self, int) -> str\n",
        "Found 2 errors in 1 file\n",
    );
    assert_eq!(
        diagnostics::dispatch_streams_argv(&[b"mypy", b"src"], input.as_bytes(), b"", 1, false,)
            .unwrap(),
        StreamFilterOutput::new(
            expected.as_bytes().to_vec(),
            Vec::new(),
            EvidenceClass::FactComplete,
        )
    );
}

#[test]
fn mypy_rejects_unknown_preambles_before_recognized_diagnostics() {
    let input = concat!(
        "wrapper: preparing mypy\n",
        "src/a.py:10:5: error: Incompatible types [assignment]\n",
        "Found 1 error in 1 file\n",
    );

    let filtered =
        diagnostics::dispatch_streams_argv(&[b"mypy", b"src"], input.as_bytes(), b"", 1, false)
            .unwrap();

    assert_eq!(filtered.stdout, input.as_bytes());
    assert_eq!(filtered.evidence, EvidenceClass::ByteExact);
}

#[test]
fn ruff_and_mypy_require_recognizable_human_output() {
    for (argv, output) in [
        (
            &[b"ruff".as_slice(), b"check", b"."][..],
            br#"{"diagnostics":[{"filename":"src/app.py","location":{"row":1}}]}"#.as_slice(),
        ),
        (
            &[b"mypy".as_slice(), b"src"][..],
            b"cache_dir = .mypy_cache\nplugins = custom.plugin\n".as_slice(),
        ),
    ] {
        let filtered = diagnostics::dispatch_streams_argv(argv, output, b"", 1, false).unwrap();
        assert_eq!(filtered.stdout, output);
        assert_eq!(filtered.evidence, EvidenceClass::ByteExact);
    }

    let non_utf8 = b"src/app.py:1:1: E999 invalid \xff\n";
    let filtered =
        diagnostics::dispatch_streams_argv(&[b"ruff", b"check", b"."], non_utf8, b"", 1, false)
            .unwrap();
    assert_eq!(filtered.stdout, non_utf8);
    assert_eq!(filtered.evidence, EvidenceClass::ByteExact);
}

#[test]
fn ruff_full_reports_keep_rule_location_and_help_without_source() {
    let input = concat!(
        "F401 [*] `os` imported but unused\n",
        " --> src/app.py:1:8\n",
        "  |\n",
        "1 | import os\n",
        "  |        ^^\n",
        "  |\n",
        "help: Remove unused import: `os`\n",
        "\n",
        "invalid-syntax: Expected `)`, found newline\n",
        " --> src/bad.py:2:2\n",
        "  |\n",
        "1 | def f(x:\n",
        "  |      - opened here\n",
        "2 | a\n",
        "  |  ^\n",
        "  |\n",
        "\n",
        "Found 2 errors.\n",
    );
    let output = diagnostics::dispatch_streams_argv(
        &[b"ruff", b"check", b"."],
        input.as_bytes(),
        b"",
        1,
        false,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        concat!(
            "F401 [*] `os` imported but unused\n",
            "--> src/app.py:1:8\n",
            "help: Remove unused import: `os`\n",
            "invalid-syntax: Expected `)`, found newline\n",
            "--> src/bad.py:2:2\n",
            "line 1 |      - opened here\n",
            "Found 2 errors.\n",
        )
    );
}

#[test]
fn golangci_lint_run_compacts_human_diagnostics_per_stream() {
    let stdout = concat!(
        "level=info msg=\"starting linters\"\n",
        "pkg/a.go:12:4: shadow: declaration of \"err\" shadows declaration (govet)\n",
        "\x1b[36m\tif err := work(); err != nil {\x1b[0m\n",
        "\x1b[36m\t   ^\x1b[0m\n",
        "2 issues:\n",
    );
    let stderr = b"warning: cache directory unavailable\n";
    let output = diagnostics::dispatch_streams_argv(
        &[b"golangci-lint", b"run"],
        stdout.as_bytes(),
        stderr,
        1,
        false,
    )
    .unwrap();
    assert_eq!(
        output.stdout,
        concat!(
            "pkg/a.go:12:4: shadow: declaration of \"err\" shadows declaration (govet)\n",
            "2 issues:\n",
        )
        .as_bytes()
    );
    assert_eq!(output.stderr, stderr);
    assert_eq!(output.evidence, EvidenceClass::FactComplete);
}

#[test]
fn golangci_lint_run_supports_clean_and_rejects_unknown_failure_output() {
    let clean = diagnostics::dispatch_streams_argv(&[b"golangci-lint", b"run"], b"", b"", 0, false)
        .unwrap();
    assert_eq!(clean.evidence, EvidenceClass::FactComplete);

    let failure = b"level=error msg=\"failed to load config\"\n";
    let unknown =
        diagnostics::dispatch_streams_argv(&[b"golangci-lint", b"run"], b"", failure, 3, false)
            .unwrap();
    assert_eq!(unknown.stderr, failure);
    assert_eq!(unknown.evidence, EvidenceClass::ByteExact);
}

#[test]
fn rubocop_keeps_offenses_and_summary() {
    let input = concat!(
        "Inspecting 1 file\n",
        "C\n",
        "\n",
        "An error occurred while Lint/X cop was inspecting /r/b.rb:1:0.\n",
        "\n",
        "Offenses:\n",
        "\n",
        "app/models/user.rb:3:7: C: [Correctable] Style/StringLiterals: Prefer single-quoted strings.\n",
        "puts \"hello\"\n",
        "     ^^^^^^^\n",
        "\n",
        "1 file inspected, 1 offense detected, 1 offense autocorrectable\n",
    );
    let output =
        diagnostics::dispatch_streams_argv(&[b"rubocop"], b"", input.as_bytes(), 1, false).unwrap();
    assert_eq!(
        output.stderr,
        concat!(
            "An error occurred while Lint/X cop was inspecting /r/b.rb:1:0.\n",
            "app/models/user.rb:3:7: C: [Correctable] Style/StringLiterals: Prefer single-quoted strings.\n",
            "1 file inspected, 1 offense detected, 1 offense autocorrectable\n",
        )
        .as_bytes()
    );
    assert_eq!(output.evidence, EvidenceClass::FactComplete);
}

#[test]
fn rubocop_counts_new_cops_only_when_the_run_has_a_report() {
    let cops = concat!(
        "The following cops were added to RuboCop, but are not configured.\n",
        "Gemspec/RequireMFA: # new in 1.23\n  Enabled: true\n",
        "Style/SwapValues: # new in 1.1\n  Enabled: true\n",
        "For more information: https://docs.rubocop.org/rubocop/versioning.html\n",
    );
    let stderr = |stdout: &[u8], exit_code| {
        let argv = [&b"rubocop"[..]];
        let output =
            diagnostics::dispatch_streams_argv(&argv, stdout, cops.as_bytes(), exit_code, false);
        String::from_utf8(output.unwrap().stderr).unwrap()
    };
    assert_eq!(
        stderr(b"1 file inspected, no offenses detected\n", 0),
        concat!(
            "The following cops were added to RuboCop, but are not configured.\n",
            "(tapas: omitted the names of 2 new cops)\n",
            "For more information: https://docs.rubocop.org/rubocop/versioning.html\n",
        )
    );
    assert_eq!(stderr(b"", 2), cops);
}

#[test]
fn rubocop_clean_summary_is_fact_complete() {
    let input = b"Inspecting 2 files\n..\n\n2 files inspected, no offenses detected\n";
    let output = diagnostics::dispatch_streams_argv(&[b"rubocop"], input, b"", 0, false).unwrap();
    assert_eq!(output.stdout, b"2 files inspected, no offenses detected\n");
    assert_eq!(output.evidence, EvidenceClass::FactComplete);
}

#[test]
fn dedicated_diagnostics_routes_passthrough_structured_and_unknown_shapes() {
    let cases = [
        (
            &[b"golangci-lint".as_slice(), b"run"][..],
            br#"{"Issues":[{"FromLinter":"govet","Text":"shadow"}]}"#.as_slice(),
        ),
        (
            &[b"golangci-lint".as_slice(), b"run"][..],
            b"<?xml version=\"1.0\"?><checkstyle></checkstyle>\n".as_slice(),
        ),
        (
            &[b"rubocop".as_slice()][..],
            b"::error file=user.rb,line=3,col=7::Style/StringLiterals\n".as_slice(),
        ),
        (
            &[b"rubocop".as_slice()][..],
            b"<!doctype html><html><body>report</body></html>\n".as_slice(),
        ),
    ];
    for (argv, input) in cases {
        let output = diagnostics::dispatch_streams_argv(argv, input, b"", 1, false).unwrap();
        assert_eq!(output.stdout, input);
        assert_eq!(output.evidence, EvidenceClass::ByteExact);
    }
}

#[test]
fn dedicated_diagnostics_preserve_windows_drive_locations() {
    let golangci = b"C:\\repo\\pkg\\a.go:12:4: shadowed variable (govet)\n";
    let golangci_output =
        diagnostics::dispatch_streams_argv(&[b"golangci-lint", b"run"], golangci, b"", 1, false)
            .unwrap();
    assert_eq!(golangci_output.stdout, golangci);
    assert_eq!(golangci_output.evidence, EvidenceClass::FactComplete);

    let rubocop = concat!(
        "C:\\repo\\user.rb:3:7: C: Style/StringLiterals: Prefer single quotes.\n",
        "1 file inspected, 1 offense detected\n",
    );
    let rubocop_output =
        diagnostics::dispatch_streams_argv(&[b"rubocop"], rubocop.as_bytes(), b"", 1, false)
            .unwrap();
    assert_eq!(rubocop_output.stdout, rubocop.as_bytes());
    assert_eq!(rubocop_output.evidence, EvidenceClass::FactComplete);
}

#[test]
fn ruff_groups_diagnostics_by_path_without_losing_locations() {
    let input = concat!(
        "src/app.py:1:8: F401 `os` imported but unused\n",
        "src/app.py:9:1: E501 line too long\n",
        "src/app.py:12:5: F841 local variable assigned but never used\n",
        "src/app.py:20:1: E501 line too long\n",
        "src/util.py:3:5: F841 local variable assigned but never used\n",
        "Found 5 errors.\n",
    );
    let expected = concat!(
        "src/app.py\n",
        "  1:8 F401 `os` imported but unused\n",
        "  9:1, 20:1 E501 line too long\n",
        "  12:5 F841 local variable assigned but never used\n",
        "src/util.py:3:5: F841 local variable assigned but never used\n",
        "Found 5 errors.\n",
    );
    assert_eq!(
        diagnostics::dispatch_streams_argv(
            &[b"ruff", b"check", b"."],
            input.as_bytes(),
            b"",
            1,
            false,
        )
        .unwrap()
        .stdout,
        expected.as_bytes(),
    );
}

#[test]
fn eslint_keeps_whole_messages_and_the_fix_hint_directly_and_in_scripts() {
    let report = concat!(
        "\n/repo/src/app.ts\n",
        "  1:7   error    'a  b' is assigned a value but never used  no-unused-vars\n",
        "  2:10  \x1b[33mwarning\x1b[39m  Cannot access refs during render\n",
        "\n",
        "  > 2 |   ref.current\n",
        "Pass the value instead  react-hooks/refs\n",
        "\n✖ 2 problems (1 error, 1 warning)\n",
        "  1 error and 0 warnings potentially fixable with the `--fix` option.\n\n",
    );
    let shown = concat!(
        "/repo/src/app.ts\n",
        "1:7 error 'a  b' is assigned a value but never used no-unused-vars\n",
        "2:10 warning Cannot access refs during render\n",
        "  > 2 |   ref.current\n",
        "Pass the value instead  react-hooks/refs\n",
        "✖ 2 problems (1 error, 1 warning)\n",
        "  1 error and 0 warnings potentially fixable with the `--fix` option.\n",
    );
    let output =
        diagnostics::dispatch_streams_argv(&[b"eslint", b"."], report.as_bytes(), b"", 1, false)
            .unwrap();
    assert_eq!(output.evidence, EvidenceClass::FactComplete);
    assert_eq!(String::from_utf8(output.stdout).unwrap(), shown);

    let script = tapas::filters::test_tools::dispatch_streams_argv(
        &[b"npm", b"run", b"lint"],
        report.as_bytes(),
        b"",
        1,
        false,
    )
    .unwrap();
    assert_eq!(String::from_utf8(script.stdout).unwrap(), shown);
}

#[test]
fn eslint_stylish_keeps_paths_with_spaces_distinct() {
    let input = concat!(
        "/repo/plain.ts\n",
        "  1:1  error  first failure   no-undef\n",
        "/repo/with space.ts\n",
        "  2:2  error  second failure  @typescript-eslint/no-unused-vars\n",
        "✖ 2 problems (2 errors, 0 warnings)\n",
    );

    let output =
        diagnostics::dispatch_streams_argv(&[b"eslint", b"."], input.as_bytes(), b"", 1, false)
            .unwrap();

    assert_eq!(output.evidence, EvidenceClass::FactComplete);
    assert_eq!(
        output.stdout,
        concat!(
            "/repo/plain.ts\n",
            "1:1 error first failure no-undef\n",
            "/repo/with space.ts\n",
            "2:2 error second failure @typescript-eslint/no-unused-vars\n",
            "✖ 2 problems (2 errors, 0 warnings)\n",
        )
        .as_bytes(),
    );
}

#[test]
fn precommit_fixture_keeps_failed_hook_and_counts_passes() {
    let input = fixture("pre_commit_failed.txt");
    let output = diagnostics::dispatch_streams_argv(
        &[b"pre-commit", b"run", b"--all-files"],
        &input,
        b"",
        1,
        false,
    )
    .unwrap();
    assert_eq!(output.evidence, EvidenceClass::FactComplete);
    assert!(contains(&output.stdout, b"Check Yaml Failed"));
    assert!(contains(&output.stdout, b"- hook id: check-yaml"));
    assert!(contains(&output.stdout, b"- exit code: 1"));
    assert!(contains(&output.stdout, b"passed:"));
    assert!(!contains(&output.stdout, b"Installing environment"));
}

#[test]
fn precommit_names_skipped_hooks_and_passed_ones_that_printed_something() {
    let stdout = concat!(
        "[WARNING] Unstaged files detected.\n",
        "trim trailing whitespace....................Passed\n",
        "check yaml..............(no files to check)Skipped\n",
        "- hook id: check-yaml\n",
        "unit tests.................................Skipped\n",
        "types......................................Skipped\n",
        "lint........................................Passed\n",
        "- hook id: lint\n",
        "- duration: 0s\n",
        "\n",
        "Applying 0001_initial...Passed\n",
        "warning: deprecated option\n",
        "\n",
    );
    let output = diagnostics::dispatch_streams_argv(
        &[b"pre-commit", b"run", b"--all-files"],
        stdout.as_bytes(),
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "[WARNING] Unstaged files detected.\nlint Passed\nApplying 0001_initial...Passed\nwarning: deprecated option\npassed: 2 hooks\nno files to check: 1 hook\nskipped: unit tests, types\n"
    );
}

#[test]
fn precommit_startup_errors_fail_open() {
    let stderr = b"An error has occurred: InvalidConfigError:\n==> File .pre-commit-config.yaml\n=====> expected a map\nCheck the log at /tmp/pre-commit.log\n";

    assert_eq!(
        diagnostics::dispatch_streams_argv(
            &[b"pre-commit", b"run", b"--all-files"],
            b"",
            stderr,
            1,
            false,
        )
        .unwrap(),
        StreamFilterOutput::new(Vec::new(), stderr.to_vec(), EvidenceClass::ByteExact),
    );
}

#[test]
fn precommit_failed_hook_keeps_its_complete_body() {
    let stdout = b"format........................................Failed\n- hook id: format\n- files were modified by this hook\n";

    let output = diagnostics::dispatch_streams_argv(
        &[b"pre-commit", b"run", b"--all-files"],
        stdout,
        b"",
        1,
        false,
    )
    .unwrap();

    assert_eq!(output.evidence, EvidenceClass::FactComplete);
    assert!(
        contains(&output.stdout, b"files were modified"),
        "{:?}",
        output.stdout
    );
}

#[test]
fn prek_workspaces_and_wide_names_count_hooks_by_project() {
    let row = |name: &str, columns: usize, status: &str| {
        let dots = ".".repeat(79 - columns - status.len());
        format!("{name}{dots}{status}\n")
    };
    let stdout = [
        "× api\n",
        &row("  ✅ 漢字", 9, "Passed"),
        &row("  tests", 7, "Skipped"),
        &row("  ❌ types", 10, "Failed"),
        "  - hook id: types\n  - exit code: 1\n\n    a.py:1: bad type\n",
        &row("  lint", 6, "Passed"),
        "✓ web\n",
        &row("  lint", 6, "Passed"),
        "  - hook id: lint\n  - duration: 0.00s\n\n    1 file checked\n",
        &row("  spelling", 10, "Passed"),
    ]
    .concat();
    let output = diagnostics::dispatch_streams_argv(
        &[b"prek", b"run", b"-a"],
        stdout.as_bytes(),
        b"",
        1,
        false,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "× api\n  ❌ types Failed\n  - hook id: types\n  - exit code: 1\n    a.py:1: bad type\n\
         ✓ web\n  lint Passed\n    1 file checked\npassed: 4 hooks\nskipped: tests\n"
    );
}

#[test]
fn prettier_colored_check_and_write_modes_match_compact_contract() {
    let colored = fixture("prettier_check_color.txt");
    let check = diagnostics::dispatch_streams_argv(
        &[b"prettier", b"--check", b"."],
        b"",
        &colored,
        1,
        false,
    )
    .unwrap();
    assert!(check.stdout.is_empty());
    assert!(contains(&check.stderr, b"[warn] needsfix.ts"));
    assert!(contains(&check.stderr, b"Code style issues found"));
    assert!(!check.stderr.contains(&0x1b));

    let broken = "Checking formatting...\nInvalid configuration for file \"/r/.prettierrc\":\n\
                  [warn] a.ts\n[warn] Code style issues found in the above file.\n";
    let output = diagnostics::dispatch_streams_argv(
        &[b"prettier", b"--check", b"."],
        b"",
        broken.as_bytes(),
        1,
        false,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        broken.replace("Checking formatting...\n", "")
    );

    let write = fixture("prettier_write.txt");
    let output =
        diagnostics::dispatch_streams_argv(&[b"prettier", b"--write", b"."], &write, b"", 0, false)
            .unwrap();
    assert!(contains(&output.stdout, b"formatted 10: f00.ts, "));
    assert!(contains(&output.stdout, b", f09.ts\n"));
    assert!(!contains(&output.stdout, b"26ms"));
}

#[test]
fn prettier_source_and_unknown_output_fail_open() {
    let cases: [(&[&[u8]], &[u8]); 4] = [
        (&[b"prettier".as_slice(), b"app.js"], b"const value = 1;\n"),
        (
            &[b"prettier".as_slice(), b"--list-different", b"."],
            b"needsfix.ts\nother.ts\n",
        ),
        (
            &[b"prettier".as_slice(), b"--stdin-filepath", b"app.js"],
            b"const value=1\n",
        ),
        (
            &[b"prettier".as_slice(), b"--check", b"."],
            b"unexpected checker output\n",
        ),
    ];

    for (argv, stdout) in cases {
        assert_eq!(
            diagnostics::dispatch_streams_argv(argv, stdout, b"", 0, false).unwrap(),
            StreamFilterOutput::new(stdout.to_vec(), Vec::new(), EvidenceClass::ByteExact),
            "{argv:?}"
        );
    }
}

#[test]
fn tofu_plan_fixture_keeps_actionable_diffs_and_drops_refresh_chatter() {
    let input = fixture("tofu_plan_update.txt");
    let output =
        diagnostics::dispatch_streams_argv(&[b"tofu", b"plan"], &input, b"", 0, false).unwrap();
    assert!(contains(
        &output.stdout,
        b"~ input = \"small\" -> \"large\""
    ));
    assert!(contains(&output.stdout, b"# forces replacement"));
    assert!(contains(
        &output.stdout,
        b"Plan: 1 to add, 1 to change, 1 to destroy."
    ));
    assert!(!contains(&output.stdout, b"Refreshing state"));
    assert!(!contains(&output.stdout, b"update in-place (current"));
}

#[test]
fn terraform_plan_keeps_the_full_error_block() {
    let stderr = concat!(
        "│ Error: Invalid function argument\n",
        "│\n",
        "│   on main.tf line 12, in locals:\n",
        "│   12: value = file(var.path)\n",
        "│ Invalid value for path parameter: file does not exist.\n",
    );

    let output = diagnostics::dispatch_streams_argv(
        &[b"terraform", b"plan"],
        b"",
        stderr.as_bytes(),
        1,
        false,
    )
    .unwrap();

    assert!(
        contains(&output.stderr, b"on main.tf line 12"),
        "{:?}",
        output.stderr
    );
    assert!(
        contains(&output.stderr, b"file does not exist"),
        "{:?}",
        output.stderr
    );
    assert_eq!(output.evidence, EvidenceClass::FactComplete);
}

#[test]
fn terraform_plan_keeps_nested_block_paths() {
    let stdout = concat!(
        "Terraform will perform the following actions:\n",
        "  # thing.example will be updated in-place\n",
        "  ~ resource \"thing\" \"example\" {\n",
        "      first_block {\n",
        "        ~ value = \"a\" -> \"b\"\n",
        "      }\n",
        "      second_block {\n",
        "        ~ value = \"a\" -> \"c\"\n",
        "      }\n",
        "  }\n",
        "Plan: 0 to add, 1 to change, 0 to destroy.\n",
    );

    let output = diagnostics::dispatch_streams_argv(
        &[b"terraform", b"plan"],
        stdout.as_bytes(),
        b"",
        0,
        false,
    )
    .unwrap();

    assert!(
        contains(&output.stdout, b"first_block {"),
        "{:?}",
        output.stdout
    );
    assert!(
        contains(&output.stdout, b"second_block {"),
        "{:?}",
        output.stdout
    );
    assert!(contains(&output.stdout, b"~ value = \"a\" -> \"b\""));
    assert!(contains(&output.stdout, b"~ value = \"a\" -> \"c\""));
}

#[test]
fn terraform_apply_keeps_unfinished_steps_script_output_and_multi_line_values() {
    let stdout = "\
data.aws_ami.a: Reading...
data.aws_ami.a: Read complete after 1s [id=ami-1]

Terraform used the selected providers to generate the following execution
plan. Resource actions are indicated with the following symbols:
  + create

Terraform will perform the following actions:

  # vm.web will be created
  + resource \"vm\" \"web\" {
      + arn       = (known after apply)
      + id        = (known after apply)
      + name      = \"a  b\"
      + user_data = <<-EOT
            services:

              web:   1
        EOT
      + tags      = {
          + \"env\" = \"dev\"
        }
    }

Plan: 1 to add, 0 to change, 0 to destroy.
vm.web: Creating...
vm.db: Creating...
vm.web: Provisioning with 'local-exec'...
vm.web (local-exec): Creating...
vm.web (local-exec): Creating...
vm.web: Still creating... [10s elapsed]
vm.db: Still creating... [10s elapsed]
vm.web: Creation complete after 12s [id=i-1]
vm.db: Still creating... [20s elapsed]
";
    let stderr = "\
╷
│ Error: quota exceeded
│ 
│   with vm.db,
│   on main.tf line 3, in resource \"vm\" \"db\":
╵
";
    let argv: &[&[u8]] = &[b"terraform", b"-chdir=infra", b"apply"];
    let output =
        diagnostics::dispatch_streams_argv(argv, stdout.as_bytes(), stderr.as_bytes(), 1, false)
            .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "\
1 objects read
# vm.web will be created
+ resource \"vm\" \"web\" {
 + known after apply: arn, id
 + name = \"a  b\"
 + user_data = <<-EOT
            services:

              web:   1
        EOT
 + tags = {
  + \"env\" = \"dev\"
 }
}
Plan: 1 to add, 0 to change, 0 to destroy.
vm.web: Provisioning with 'local-exec'...
vm.web (local-exec): Creating...
vm.web (local-exec): Creating...
vm.web: Creation complete after 12s [id=i-1]
vm.db: Still creating... [20s elapsed]
"
    );
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "\
Error: quota exceeded
  with vm.db,
  on main.tf line 3, in resource \"vm\" \"db\":
"
    );
}

#[test]
fn lossless_query_unknown_and_invalid_inputs_fail_open() {
    let stdout = b"raw \xff\n";
    let stderr = b"err \xfe\n";
    for argv in [
        &[b"ruff".as_slice(), b"--help"][..],
        &[b"terraform".as_slice(), b"show", b"--json"][..],
        &[b"unknown".as_slice()][..],
    ] {
        assert_eq!(
            diagnostics::dispatch_streams_argv(argv, stdout, stderr, 0, false).unwrap(),
            StreamFilterOutput::new(stdout.to_vec(), stderr.to_vec(), EvidenceClass::ByteExact,),
        );
    }
    assert_eq!(
        diagnostics::dispatch_streams_argv(&[b"mypy"], stdout, stderr, 1, true).unwrap(),
        StreamFilterOutput::new(stdout.to_vec(), stderr.to_vec(), EvidenceClass::ByteExact,),
    );
    assert!(diagnostics::dispatch_streams_argv(&[], stdout, stderr, 0, false).is_err());
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

#[test]
fn failing_lint_without_diagnostics_is_not_reported_as_ok() {
    // A crashed or misconfigured run mentions "error" and "warning" but has
    // no diagnostic lines; claiming "lint ok" would hide the failure.
    let crash = "Oops! Something went wrong! :(\nTypeError: plugin error, see warning above\n";
    for command in [b"eslint".as_slice(), b"biome"] {
        let output =
            diagnostics::dispatch_streams_argv(&[command, b"."], b"", crash.as_bytes(), 2, false)
                .unwrap();
        assert_eq!(output.evidence, EvidenceClass::ByteExact);
        assert_eq!(output.stderr, crash.as_bytes());
    }

    // A clean run still collapses to the short confirmation.
    let clean = "Checked 3 files. No error or warning found.\n";
    let output =
        diagnostics::dispatch_streams_argv(&[b"biome", b"lint"], clean.as_bytes(), b"", 0, false)
            .unwrap();
    assert_eq!(
        output.stdout,
        b"Checked 3 files. No error or warning found.\n"
    );
}

fn lint_stdout(argv: &[&[u8]], stdout: &str) -> (String, EvidenceClass) {
    let output =
        diagnostics::dispatch_streams_argv(argv, stdout.as_bytes(), b"", 1, false).unwrap();
    (String::from_utf8(output.stdout).unwrap(), output.evidence)
}

#[test]
fn ruff_keeps_its_warnings_and_fix_hint_with_merged_streams() {
    let (stdout, _) = lint_stdout(
        &[b"ruff", b"check", b"."],
        concat!(
            "warning: `incorrect-blank-line-before-class` (D203) and `no-blank-line-before-class` (D211) are incompatible. Ignoring `incorrect-blank-line-before-class`.\n",
            "src/app.py:1:8: F401 [*] `os` imported but unused\n",
            "Found 1 error.\n",
            "[*] 1 fixable with the `--fix` option.\n",
        ),
    );

    assert_eq!(
        stdout,
        concat!(
            "warning: `incorrect-blank-line-before-class` (D203) and `no-blank-line-before-class` (D211) are incompatible. Ignoring `incorrect-blank-line-before-class`.\n",
            "src/app.py:1:8: F401 [*] `os` imported but unused\n",
            "Found 1 error.\n",
            "[*] 1 fixable with the `--fix` option.\n",
        )
    );
}

#[test]
fn ruff_and_golangci_lint_pass_unknown_lines_through_unchanged() {
    let ruff = concat!(
        "src/app.py:1:8: F401 `os` imported but unused\n",
        "Something ruff printed that tapas does not know\n",
        "Found 1 error.\n",
    );
    let golangci = concat!(
        "pkg/a.go:12:4: shadow: declaration of \"err\" shadows declaration (govet)\n",
        "\n",
        "Something golangci-lint printed that tapas does not know\n",
        "1 issues:\n",
    );

    for (argv, input) in [
        (&[b"ruff".as_slice(), b"check", b"."][..], ruff),
        (&[b"golangci-lint".as_slice(), b"run"][..], golangci),
    ] {
        let (stdout, evidence) = lint_stdout(argv, input);
        assert_eq!(stdout, input, "{argv:?}");
        assert_eq!(evidence, EvidenceClass::ByteExact, "{argv:?}");
    }
}

#[test]
fn golangci_lint_keeps_warnings_and_linter_counts() {
    let (stdout, _) = lint_stdout(
        &[b"golangci-lint", b"run"],
        concat!(
            "level=info msg=\"starting linters\"\n",
            "level=warning msg=\"[runner] Can't run linter unused: buildir: failed to load package\"\n",
            "WARN [config_reader] The configuration option `run.skip-dirs` is deprecated\n",
            "main.go:3:6: func `unusedHelper` is unused (unused)\n",
            "func unusedHelper() {}\n",
            "     ^\n",
            "1 issues:\n",
            "* unused: 1\n",
        ),
    );

    assert_eq!(
        stdout,
        concat!(
            "level=warning msg=\"[runner] Can't run linter unused: buildir: failed to load package\"\n",
            "WARN [config_reader] The configuration option `run.skip-dirs` is deprecated\n",
            "main.go:3:6: func `unusedHelper` is unused (unused)\n",
            "1 issues:\n",
            "* unused: 1\n",
        )
    );
}

#[test]
fn concise_linter_reports_name_each_file_once() {
    let (stdout, evidence) = lint_stdout(
        &[b"pylint", b"app"],
        concat!(
            "************* Module app.a\n",
            "app/a.py:1:0: C0114: Missing module docstring (missing-module-docstring)\n",
            "app/a.py:6:0: C0116: Missing function docstring (missing-function-docstring)\n",
            "app/a.py:9:0: C0116: Missing function docstring (missing-function-docstring)\n",
            "def run():\n",
            "^\n",
            "app/a.py:1:0: R0801: Similar lines in 2 files\n",
            "==app.a:[1:5]\n",
            "==app.b:[1:5]\n",
            "import os (duplicate-code)\n",
            "\n",
            "------------------------------------------------------------------\n",
            "Your code has been rated at 0.00/10\n",
        ),
    );
    assert_eq!(evidence, EvidenceClass::FactComplete);
    assert_eq!(
        stdout,
        concat!(
            "app/a.py\n",
            "  1:0 C0114: Missing module docstring (missing-module-docstring)\n",
            "  6:0, 9:0 C0116: Missing function docstring (missing-function-docstring)\n",
            "  1:0 R0801: Similar lines in 2 files\n",
            "==app.a:[1:5]\n",
            "==app.b:[1:5]\n",
            "import os (duplicate-code)\n",
            "Your code has been rated at 0.00/10\n",
        )
    );
}

#[test]
fn pyright_reports_do_not_repeat_the_path() {
    // Pyright indents explanations with non-breaking spaces.
    let (stdout, _) = lint_stdout(
        &[b"pyright"],
        concat!(
            "/repo/a.py\n",
            "  /repo/a.py:7:12 - error: Type \"A\" is not assignable to return type \"B\"\n",
            "  \u{a0}\u{a0}\"A\" is not assignable to \"B\" (reportReturnType)\n",
            "  /repo/a.py:9:1 - warning: Expression value is unused (reportUnusedExpression)\n",
            "  /repo/a.py - error: Cycle detected in import chain\n",
            "/repo/b.py\n",
            "  /repo/b.py:2:8 - error: Import \"x\" could not be resolved (reportMissingImports)\n",
            "2 errors, 1 warning, 0 informations\n",
        ),
    );
    assert_eq!(
        stdout,
        concat!(
            "/repo/a.py\n",
            "  7:12 error: Type \"A\" is not assignable to return type \"B\"\n",
            "  \u{a0}\u{a0}\"A\" is not assignable to \"B\" (reportReturnType)\n",
            "  9:1 warning: Expression value is unused (reportUnusedExpression)\n",
            "/repo/a.py - error: Cycle detected in import chain\n",
            "/repo/b.py:2:8: error: Import \"x\" could not be resolved (reportMissingImports)\n",
            "2 errors, 1 warning, 0 informations\n",
        )
    );
}

#[test]
fn shellcheck_reports_show_columns_instead_of_source() {
    let (stdout, _) = lint_stdout(
        &[b"shellcheck", b"run.sh"],
        concat!(
            "\nIn run.sh line 3:\n",
            "\techo $1 $2\n",
            "             ^-- SC2086 (info): Double quote to prevent globbing and word splitting.\n",
            "                ^-- SC2086 (info): Double quote to prevent globbing and word splitting.\n",
            "\nDid you mean:\n",
            "\techo \"$1\" \"$2\"\n",
            "\n\nIn run.sh line 6:\n",
            "cd foo\n",
            "^----^ SC2164 (warning): Use 'cd ... || exit' in case cd fails.\n",
            "\nFor more information:\n",
            "  https://www.shellcheck.net/wiki/SC2086 -- Double quote to prevent globbing ...\n",
        ),
    );
    assert_eq!(
        stdout,
        concat!(
            "run.sh\n",
            "  3:7, 3:10 SC2086 (info): Double quote to prevent globbing and word splitting.\n",
            "  6:1 SC2164 (warning): Use 'cd ... || exit' in case cd fails.\n",
        )
    );
}

#[test]
fn stylelint_rows_lose_only_their_padding() {
    let report = "\nsrc/a.css\n  1:3   ✖  Too many declarations  declaration-block-max\n  1:12  ✖  Unknown property       property-no-unknown\n\n✖ 2 problems (2 errors, 0 warnings)\n";
    let argv = [&b"stylelint"[..], b"src/*.css"];
    let output =
        diagnostics::dispatch_streams_argv(&argv, b"", report.as_bytes(), 2, false).unwrap();
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "src/a.css\n1:3 ✖ Too many declarations declaration-block-max\n1:12 ✖ Unknown property property-no-unknown\n✖ 2 problems (2 errors, 0 warnings)\n"
    );
}

#[test]
fn yamllint_and_markdownlint_name_each_file_once() {
    let (stdout, evidence) = lint_stdout(
        &[b"yamllint", b"."],
        concat!(
            "./ci.yml\n",
            "  1:1       warning  missing document start \"---\"  (document-start)\n",
            "  3:81      error    line too long (90 > 80 characters)  (line-length)\n",
            "  7:81      error    line too long (90 > 80 characters)  (line-length)\n",
            "\n",
        ),
    );
    assert_eq!(evidence, EvidenceClass::FactComplete);
    assert_eq!(
        stdout,
        concat!(
            "./ci.yml\n",
            "  1:1 warning missing document start \"---\"  (document-start)\n",
            "  3:81, 7:81 error line too long (90 > 80 characters)  (line-length)\n",
        )
    );
    let (stdout, _) = lint_stdout(
        &[b"markdownlint-cli2", b"*.md"],
        concat!(
            "a.md:3:81 error MD013/line-length Line length [Expected: 80; Actual: 166]\n",
            "a.md:9 error MD040/fenced-code-language Fenced code blocks should have a language\n",
        ),
    );
    assert_eq!(
        stdout,
        concat!(
            "a.md\n",
            "  3:81 error MD013/line-length Line length [Expected: 80; Actual: 166]\n",
            "  9 error MD040/fenced-code-language Fenced code blocks should have a language\n",
        )
    );
}

#[test]
fn ty_reports_keep_the_labels_and_drop_the_source() {
    let (stdout, _) = lint_stdout(
        &[b"ty", b"check"],
        concat!(
            "error[invalid-argument-type]: Argument to bound method `list.index` is incorrect\n",
            "  --> app/a.py:11:24\n",
            "   |\n",
            "11 |     return items.index(key)\n",
            "   |                        ^^^ Expected `str`, found `str | None`\n",
            "info: Method defined here\n",
            "    --> stdlib/builtins.pyi:3034:9\n",
            "     |\n",
            "3034 |     def index(self, value: _T) -> int:\n",
            "     |         ^^^^^       --------- Parameter declared here\n",
            "\n",
            "error[unresolved-reference]: Name `nope` used when not defined\n",
            "  --> app/a.py:24:5\n",
            "   |\n",
            "24 |     nope()\n",
            "   |     ^^^^\n",
            "\n",
            "Found 2 diagnostics\n",
        ),
    );
    assert_eq!(
        stdout,
        concat!(
            "app/a.py\n",
            "  11:24 error[invalid-argument-type]: Argument to bound method `list.index` is incorrect\n",
            "    Expected `str`, found `str | None`\n",
            "    info: Method defined here stdlib/builtins.pyi:3034:9\n",
            "    Parameter declared here\n",
            "  24:5 error[unresolved-reference]: Name `nope` used when not defined\n",
            "Found 2 diagnostics\n",
        )
    );
}

#[test]
fn compiler_reports_keep_suggestions_and_drop_the_source() {
    let report = concat!(
        "In file included from a.c:1:\n",
        "a.c:6:18: warning: format specifies type 'int' but the argument has type 'char *' [-Wformat]\n",
        "    6 |   printf(\"%d\\n\", \"x\");\n",
        "      |           ~~     ^~~\n",
        "      |           %s\n",
        "a.c:8:16: error: too few arguments to function call, expected 2, have 1\n",
        "    8 |   int r = add(1);\n",
        "      |           ~~~  ^\n",
        "1 warning and 1 error generated.\n",
    );
    let output =
        diagnostics::dispatch_streams_argv(&[b"clang", b"a.c"], b"", report.as_bytes(), 1, false)
            .unwrap();
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        concat!(
            "In file included from a.c:1:\n",
            "a.c\n",
            "  6:18 warning: format specifies type 'int' but the argument has type 'char *' [-Wformat]\n",
            "    | %s\n",
            "  8:16 error: too few arguments to function call, expected 2, have 1\n",
            "1 warning and 1 error generated.\n",
        )
    );
}

#[test]
fn ansible_playbook_is_shortened_beside_a_warning() {
    let stdout = concat!(
        "\nPLAY [Web] *********************************************************************\n",
        "\nTASK [Restart] *****************************************************************\n",
        "fatal: [web1]: FAILED! => {\"msg\": \"no service\"}\n",
        "fatal: [web2]: FAILED! => {\"msg\": \"no service\"}\n",
    );
    let warning = b"[WARNING]: Could not match supplied host pattern, ignoring: db\n";
    let output = diagnostics::dispatch_streams_argv(
        &[b"ansible-playbook", b"site.yml"],
        stdout.as_bytes(),
        warning,
        2,
        false,
    )
    .unwrap();
    assert_eq!(output.stderr, warning);
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        concat!(
            "PLAY [Web]\n",
            "TASK [Restart]\n",
            "fatal: [web1], [web2]: FAILED! => {\"msg\": \"no service\"}\n",
        )
    );
}

#[test]
fn ansible_playbook_puts_equal_results_on_one_line() {
    let (stdout, evidence) = lint_stdout(
        &[b"ansible-playbook", b"site.yml"],
        concat!(
            "\nPLAY [Web] *********************************************************************\n",
            "\nTASK [Write config] ************************************************************\n",
            "changed: [web1] => (item=a)\n",
            "changed: [web1] => (item=b)\n",
            "ok: [web2] => (item=a)\n",
            "\nTASK [Motd] ********************************************************************\n",
            "ok: [web1] =>\n    msg: |-\n        first\n\n\n        last\n",
            "\nTASK [Show] ********************************************************************\n",
            "ok: [web1] => {\n",
            "    \"msg\": \"hi\"\n",
            "}\n",
            "ok: [web2] => {\n",
            "    \"msg\": \"hi\"\n",
            "}\n",
            "\nTASK [Check] *******************************************************************\n",
            "skipping: [web1]\n",
            "[ERROR]: Task failed: Module failed: non-zero return code\n",
            "Origin: /srv/site.yml:10:7\n",
            "\n",
            "8       dest: /etc/web\n",
            "9\n",
            "10     - name: Check\n",
            "         ^ column 7\n",
            "\n",
            "fatal: [web2]: FAILED! => {\"rc\": 3, \"stderr\": \"in use\", \"stderr_lines\": [\"in use\"], \"stdout\": \"a]\\n\\\"b\", \"stdout_lines\": [\"a]\", \"\\\"b\"]}\n",
            "\nPLAY RECAP *********************************************************************\n",
            "web1                       : ok=2    changed=1    unreachable=0    failed=0    skipped=1    rescued=0    ignored=0   \n",
            "web2                       : ok=2    changed=0    unreachable=0    failed=1    skipped=0    rescued=0    ignored=0   \n",
            "set retries=0 on db ------- 3.01s\n",
        ),
    );
    assert_eq!(evidence, EvidenceClass::FactComplete);
    assert_eq!(
        stdout,
        concat!(
            "PLAY [Web]\n",
            "TASK [Write config]\n",
            "changed: [web1] => (item=a), (item=b)\n",
            "ok: [web2] => (item=a)\n",
            "TASK [Motd]\n",
            "ok: [web1] =>\n    msg: |-\n        first\n\n\n        last\n",
            "TASK [Show]\n",
            "ok: [web1], [web2] => {\"msg\": \"hi\"}\n",
            "TASK [Check]\n",
            "skipping: [web1]\n",
            "[ERROR]: Task failed: Module failed: non-zero return code\n",
            "Origin: /srv/site.yml:10:7\n",
            "fatal: [web2]: FAILED! => {\"rc\": 3, \"stderr\": \"in use\", \"stdout\": \"a]\\n\\\"b\"}\n",
            "PLAY RECAP\n",
            "web1 : ok=2 changed=1 failed=0 skipped=1\n",
            "web2 : ok=2 failed=1\n",
            "set retries=0 on db ------- 3.01s\n",
        )
    );
}

#[test]
fn quoted_code_in_reports_keeps_the_lines_that_only_the_report_has() {
    // Terraform: file content, also behind a comment on its first line.
    let (stdout, _) = lint_stdout(
        &[b"terraform", b"plan"],
        concat!(
            "  # aws_instance.web must be replaced\n",
            "-/+ resource \"aws_instance\" \"web\" {\n",
            "      ~ user_data = <<-EOT # forces replacement\n",
            "            write_files:\n",
            "\n",
            "              - port   = 80\n",
            "        EOT\n",
            "    }\n",
            "\n",
            "Plan: 1 to add, 0 to change, 1 to destroy.\n",
        ),
    );
    assert!(
        stdout.contains("            write_files:\n\n              - port   = 80\n        EOT\n"),
        "{stdout}"
    );

    // Ty: the line of a label elsewhere, a suggested edit, an error without a place.
    let (stdout, _) = lint_stdout(
        &[b"ty", b"check"],
        concat!(
            "error[invalid-return-type]: Return type does not match\n",
            " --> a.py:3:12\n",
            "  |\n",
            "2 | def f(a: int) -> str:\n",
            "  |                  --- Expected `str` because of return type\n",
            "3 |     return a\n",
            "  |            ^ expected `str`, found `int`\n",
            "help: Remove the unused comment\n",
            "  - x = 1  # ty: ignore\n",
            "1 + x = 1\n",
            "2 +\n",
            "\n",
            "error[io]: Failed to read `b.py`\n",
            "\n",
            "Found 2 diagnostics\n",
        ),
    );
    assert_eq!(
        stdout,
        concat!(
            "a.py:3:12: error[invalid-return-type]: Return type does not match\n",
            "    line 2: Expected `str` because of return type\n",
            "    expected `str`, found `int`\n",
            "    help: Remove the unused comment\n",
            "    - x = 1  # ty: ignore\n",
            "    + x = 1\n",
            "    +\n",
            "error[io]: Failed to read `b.py`\n",
            "Found 2 diagnostics\n",
        )
    );

    // Mypy prints a tab as eight spaces, which hides the real column.
    let (stdout, _) = lint_stdout(
        &[b"mypy", b"--pretty", b"tab.py"],
        "tab.py:2: error: Unsupported operand types  [operator]\n            return 1 + \"a\"\n                       ^~~\ntab.py:3: error: Bad  [arg-type]\n            f(a, b, a)\n              ^\nFound 1 error in 1 file (checked 1 source file)\n",
    );
    assert_eq!(
        stdout,
        "tab.py\n  2 error: Unsupported operand types  [operator]\n    at \"a\"\n  3 error: Bad  [arg-type]\n    at a, b, a)\nFound 1 error in 1 file (checked 1 source file)\n"
    );
}

const BIOME_CHECK: &str = "src/blocks/index.ts:28:1 suppressions/unused ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━

  ! Suppression comment has no effect. Remove the suppression or make sure you are suppressing the correct rule.
  
    27 │ // biome-ignore lint/style/noDefaultExport: public entry point
  > 28 │ export default Blocks;
       │ ^^^^^^^^^^^^^^^^^^^^^^
  

src/normalize.ts format ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━

  × Formatter would have printed the following content:
  
     9  9 │             const kept = style
    10 10 │               .split(\";\")
    11    │ - ············.filter((decl)·=>·!/^(width|height):/.test(decl));
       11 │ + ············.filter(
       12 │ + ··············(decl)·=>·!/^(width|height):/.test(decl),
       13 │ + ············);
    12 14 │             return kept;
  

src/main.ts:3:5 lint/style/useConst  FIXABLE  ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━

  × This let declares a variable that is only assigned once.
  
    1 │ import { render } from \"./render\";
    2 │ 
  > 3 │ let root = document.getElementById(\"root\");
      │ ^^^
  
  i 'root' is never reassigned.
  
  i Safe fix: Use const instead.
  
    3 │ - let·root·=·document.getElementById(\"root\");
      3 │ + const·root·=·document.getElementById(\"root\");
  

The number of diagnostics exceeds the limit allowed. Use --max-diagnostics to increase it.
Diagnostics not shown: 12.
Checked 342 files in 31ms. No fixes applied.
Found 14 errors.
Found 1 warning.
check ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━

  × Some errors were emitted while running checks.
  

";

#[test]
fn biome_check_keeps_each_diagnostic_header_with_its_message_and_the_summary() {
    let output = diagnostics::dispatch_streams_argv(
        &[b"biome", b"check", b"."],
        BIOME_CHECK.as_bytes(),
        b"",
        1,
        false,
    )
    .unwrap();
    let expected = concat!(
        "src/blocks/index.ts:28:1 suppressions/unused ! Suppression comment has no effect. Remove the suppression or make sure you are suppressing the correct rule.\n",
        "src/normalize.ts format × Formatter would have printed the following content:\n",
        "src/main.ts:3:5 lint/style/useConst  FIXABLE × This let declares a variable that is only assigned once.\n",
        "  i 'root' is never reassigned.\n",
        "  i Safe fix: Use const instead.\n",
        "The number of diagnostics exceeds the limit allowed. Use --max-diagnostics to increase it.\n",
        "Diagnostics not shown: 12.\n",
        "Checked 342 files in 31ms. No fixes applied.\n",
        "Found 14 errors.\n",
        "Found 1 warning.\n",
        "check × Some errors were emitted while running checks.\n",
    );
    assert_eq!(
        output,
        StreamFilterOutput::new(
            expected.as_bytes().to_vec(),
            Vec::new(),
            EvidenceClass::FactComplete,
        )
    );
}

#[test]
fn biome_hints_name_the_other_place_and_are_printed_once() {
    let finding = |path: &str, line: u8, first: u8| {
        format!(
            "{path}:{line}:3 lint/suspicious/noDuplicateObjectKeys ━━━━━━━━━━\n\n  × This property is overwritten.\n  \n    2 │ a │ b\n  > {line} │   b: 1,\n      │   ^^^^\n  \n  i The first b was here:\n  \n    2 │ const a = {{\n  > {first} │   b: 0,\n      │   ^^^^\n    5 │ }}\n  \n  i Remove one of them.\n  \n\n"
        )
    };
    let report = format!(
        "{}{}Found 2 errors.\n",
        finding("a.js", 9, 3),
        finding("b.js", 8, 4)
    );
    let output =
        diagnostics::dispatch_streams_argv(&[b"biome", b"lint"], report.as_bytes(), b"", 1, false)
            .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "a.js:9:3 lint/suspicious/noDuplicateObjectKeys × This property is overwritten.\n  i The first b was here: (line 3)\n  i Remove one of them.\nb.js:8:3 lint/suspicious/noDuplicateObjectKeys × This property is overwritten.\n  i The first b was here: (line 4)\nFound 2 errors.\n"
    );
}

#[test]
fn biome_clean_runs_split_across_streams_stay_as_they_are() {
    let stdout = b"Checked 3 files in 27ms. No fixes applied.\n";
    let output =
        diagnostics::dispatch_streams_argv(&[b"biome", b"lint", b"src"], stdout, b"", 0, false)
            .unwrap();
    assert_eq!(output.stdout.as_slice(), stdout);
    assert!(output.stderr.is_empty());
}

#[test]
fn biome_report_cut_by_tail_keeps_the_first_lines_and_shortens_the_rest() {
    let cut = "    2 │ - let·a\n      2 │ + const·a\n  \n\n";
    let rest = "src/b.ts format ━━━━━━━━━━\n\n  × Formatter would have printed the following content:\n  \n    1 │ - x\n  \n\nFound 2 errors.\n";
    let filter = |report: &str| {
        let argv = [&b"biome"[..], b"check", b"."];
        let output =
            diagnostics::dispatch_streams_argv(&argv, report.as_bytes(), b"", 1, false).unwrap();
        String::from_utf8(output.stdout).unwrap()
    };
    assert_eq!(
        filter(&format!("{cut}{rest}")),
        "    2 │ - let·a\n      2 │ + const·a\nsrc/b.ts format × Formatter would have printed the following content:\nFound 2 errors.\n"
    );
    // Without a whole diagnostic nothing shows that this is Biome's report.
    let unknown = format!("{cut}Found 2 errors.\n");
    assert_eq!(filter(&unknown), unknown);
}

#[test]
fn biome_unknown_shapes_and_other_reporters_pass_through() {
    let unknown = "src/a.ts lint ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\n\n  × boom\n\nsomething biome never printed before\n";
    let output = diagnostics::dispatch_streams_argv(
        &[b"biome", b"check", b"."],
        unknown.as_bytes(),
        b"",
        1,
        false,
    )
    .unwrap();
    assert_eq!(output.stdout.as_slice(), unknown.as_bytes());

    let output = diagnostics::dispatch_streams_argv(
        &[b"biome", b"check", b"--reporter=summary", b"."],
        BIOME_CHECK.as_bytes(),
        b"",
        1,
        false,
    )
    .unwrap();
    assert_eq!(output.stdout.as_slice(), BIOME_CHECK.as_bytes());
}

#[test]
fn biome_reports_are_shortened_in_color_and_inside_scripts() {
    // Cut from Biome 2.6 runs; `biome ci` colors its report in a pipe.
    let report = "\x1b[0msrc/a.ts\x1b[0m:\x1b[0m6:20 \x1b]8;;https://biomejs.dev/linter/rules/no-debugger\x1b\\lint/suspicious/noDebugger\x1b]8;;\x1b\\ ━━━━━━━━━━\x1b[0m\n\n  \x1b[31m✖\x1b[0m This is an unexpected use of the debugger statement.\n  \n  > 6 │   debugger;\n      │   ^^^^^^^^^\n  \n\nChecked 3 files in 6ms. No fixes applied.\n\x1b[31mFound 1 error.\x1b[0m\nci ━━━━━━━━━━\n\n  ✖ Some errors were emitted while running checks.\n  \n\n";
    let short = "src/a.ts:6:20 lint/suspicious/noDebugger ✖ This is an unexpected use of the debugger statement.\nChecked 3 files in 6ms. No fixes applied.\nFound 1 error.\nci ✖ Some errors were emitted while running checks.\n";
    let direct =
        diagnostics::dispatch_streams_argv(&[b"biome", b"ci"], b"", report.as_bytes(), 1, false)
            .unwrap();
    assert_eq!(String::from_utf8(direct.stderr).unwrap(), short);

    let other = "  3 routes built\nerror: script \"lint\" exited with code 1\n";
    let script = tapas::filters::test_tools::dispatch_streams_argv(
        &[b"bun", b"run", b"check"],
        format!("$ biome ci && build\n{report}{other}").as_bytes(),
        b"",
        1,
        false,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(script.stdout).unwrap(),
        format!("$ biome ci && build\n{short}{other}")
    );
}

#[test]
fn task_runners_shorten_each_lint_report_and_keep_one_with_unknown_lines() {
    let ruff = "F401 [*] `os` imported but unused\n --> a.py:1:8\n  |\n1 | import os\n  |        ^^\n  |\n\
                help: Remove unused import\n  |\n  - import os\n  |\n\nFound 1 error.\n";
    let mypy = "a.py:5: error: Bad type  [operator]\na.py:9: error: Bad name  [name-defined]\n\
                Found 2 errors in 1 file (checked 3 source files)\n";
    let pyright = "/r/a.py\n  /r/a.py:5:9 - error: Bad type (reportCall)\n\
                   1 error, 0 warnings, 0 informations \n";
    let golangci = "a.go:4:2: unused variable (govet)\n\tx := 1\n\t^\n1 issues:\n* govet: 1\n";
    let mixed = "b.py:5: error: Bad type  [operator]\nplugin crashed\n\
                 Found 1 error in 1 file (checked 1 source file)\n";
    let short_ruff = "F401 [*] `os` imported but unused\n--> a.py:1:8\n\
                      help: Remove unused import\nFound 1 error.\n";
    let report = format!("ruff check\n{ruff}mypy .\n{mypy}{pyright}{golangci}{mixed}make: done\n");
    let output = tapas::filters::build::dispatch_streams_argv(
        &[b"make", b"lint"],
        report.as_bytes(),
        b"",
        2,
        false,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!(
            "ruff check\n{short_ruff}mypy .\n\
             a.py\n  5 error: Bad type  [operator]\n  9 error: Bad name  [name-defined]\n\
             Found 2 errors in 1 file (checked 3 source files)\n\
             /r/a.py:5:9: error: Bad type (reportCall)\n1 error, 0 warnings, 0 informations \n\
             a.go:4:2: unused variable (govet)\n1 issues:\n* govet: 1\n{mixed}make: done\n"
        )
    );

    let hooks = format!(
        "ruff.....................................................................Failed\n\
         - hook id: ruff\n- exit code: 1\n\n{ruff}\n\
         mypy.....................................................................Passed\n"
    );
    let output =
        diagnostics::dispatch_streams_argv(&[b"pre-commit"], hooks.as_bytes(), b"", 1, false)
            .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("ruff Failed\n- hook id: ruff\n- exit code: 1\n{short_ruff}passed: 1 hook\n")
    );
}

#[test]
fn scripts_count_passed_hooks_and_keep_what_the_last_failure_printed() {
    let input = "Checking database....Passed\nChecking cache.......Passed\n\
        pre-commit run --all-files\n\
        trim trailing whitespace.................................................Passed\n\
        fix end of files.........................................................Passed\n\
        check json...........................................(no files to check)Skipped\n\
        ruff.....................................................................Failed\n\
        - hook id: ruff\n- exit code: 1\n\nF401 unused import\n\nmake: *** [lint] Error 1\n";
    let output = tapas::filters::build::dispatch_streams_argv(
        &[b"make", b"lint"],
        input.as_bytes(),
        b"",
        2,
        false,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "Checking database....Passed\nChecking cache.......Passed\n\
         pre-commit run --all-files\npassed: 2 hooks\nno files to check: 1 hook\n\
         ruff.....................................................................Failed\n\
         - hook id: ruff\n- exit code: 1\n\nF401 unused import\n\nmake: *** [lint] Error 1\n"
    );
}
