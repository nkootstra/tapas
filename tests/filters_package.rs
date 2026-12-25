use tapas::filters::{EvidenceClass, StreamFilterOutput, package};
mod common;
use common::fixture;

/// Command, its output and the expected tree.
type TreeCase<'a> = (&'a [&'a [u8]], &'a [u8], &'a str);

#[test]
fn dependency_trees_keep_every_entry_and_its_level() {
    let nested = concat!(
        " chalk@4.1.2\n",
        "  ansi-styles@4.3.0\n",
        "   color-convert@2.0.1\n",
        "    color-name@1.1.4\n",
        "  supports-color@7.2.0\n",
        "   has-flag@4.0.0\n",
        " debug@4.3.4\n",
        "  ms@2.1.2\n",
    );
    let npm = format!("demo-app@1.0.0 /private/repo\n{nested}");
    let pnpm = format!(
        "demo-app@1.0.0 /private/repo (PRIVATE)\ndependencies:\n{}",
        nested
            .lines()
            .map(|line| format!("{}\n", line[1..].replace('@', " ")))
            .collect::<String>(),
    );
    let cases: &[TreeCase<'_>] = &[
        (&[b"npm", b"ls", b"--all"], &fixture("npm_ls_all.txt"), &npm),
        (
            &[b"pnpm", b"list", b"--depth", b"5"],
            &fixture("pnpm_list_deep.txt"),
            &pnpm,
        ),
        (
            &[b"pnpm", b"list"],
            &fixture("pnpm_list.txt"),
            "demo-app@1.0.0 /private/repo (PRIVATE)\ndependencies:\nchalk 4.1.2\ndebug 4.3.4\n",
        ),
        (
            &[b"yarn", b"list"],
            "yarn list v1.22.22\n├─ asn1@0.2.6\n│  └─ safer-buffer@~2.1.0\n└─ aws4@1.13.2\nDone in 0.05s.\n".as_bytes(),
            "yarn list v1.22.22\n asn1@0.2.6\n  safer-buffer@~2.1.0\n aws4@1.13.2\nDone in 0.05s.\n",
        ),
        (
            &[b"uv", b"tree"],
            "up v0.1.0\n├── requests v2.31.0\n│   └── idna v3.22\n└── pytest v9.2.0 (group: dev)\n    └── pluggy v1.7.0\n".as_bytes(),
            "up v0.1.0\n requests v2.31.0\n  idna v3.22\n pytest v9.2.0 (group: dev)\n  pluggy v1.7.0\n",
        ),
    ];

    for (argv, input, expected) in cases {
        let output =
            package::dispatch_streams_argv(argv, input, b"diagnostic\n", 0, false).unwrap();
        assert_eq!(String::from_utf8(output.stdout).unwrap(), *expected);
        assert_eq!(output.stderr, b"diagnostic\n");
        assert_eq!(output.evidence, EvidenceClass::FactComplete);
    }
}

#[test]
fn pnpm_machine_formats_unknown_shapes_and_failures_stay_exact() {
    type Case<'a> = (&'a [&'a [u8]], &'a [u8], i32);
    let tree = fixture("pnpm_list.txt");
    let table = b"Package Current Latest\nchalk 4.1.2 5.3.0\n";
    let stderr = b"diagnostic\n";
    let exact_cases: &[Case<'_>] = &[
        (&[b"pnpm", b"list", b"--json"], &tree, 0),
        (&[b"pnpm", b"list", b"--parseable"], &tree, 0),
        (&[b"pnpm", b"list", b"--format", b"table"], &tree, 0),
        (&[b"pnpm", b"list", b"--format", b"list"], &tree, 0),
        (&[b"pnpm", b"outdated", b"--format=json"], table, 0),
        (&[b"pnpm", b"outdated", b"--format", b"list"], table, 0),
        (
            &[
                b"pnpm",
                b"outdated",
                b"--format=table",
                b"--reporter",
                b"append-only",
            ],
            table,
            0,
        ),
        (&[b"pnpm", b"outdated"], table, 0),
        (&[b"pnpm", b"list"], b"not a package tree\n", 0),
        (&[b"pnpm", b"list"], &tree, 1),
    ];
    for (argv, stdout, exit_code) in exact_cases {
        let output =
            package::dispatch_streams_argv(argv, stdout, stderr, *exit_code, false).unwrap();
        assert_eq!(
            output,
            StreamFilterOutput::new(stdout.to_vec(), stderr.to_vec(), EvidenceClass::ByteExact),
            "{argv:?}",
        );
    }

    let non_utf8 = b"Legend: dependencies\n\xff\n";
    let output =
        package::dispatch_streams_argv(&[b"pnpm", b"list"], non_utf8, stderr, 0, false).unwrap();
    assert_eq!(output.evidence, EvidenceClass::ByteExact);
    assert_eq!(output.stdout, non_utf8);
    assert_eq!(output.stderr, stderr);
}

#[test]
fn npm_install_fixture_matches_the_pinned_summary_oracle() {
    let input = fixture("npm_install.txt");
    let expected = concat!(
        "deprecated lodash.isequal@4.5.0: This package is deprecated. Use require('node:util').isDeepStrictEqual instead.\n",
        "deprecated rimraf@3.0.2: Rimraf versions prior to v4 are no longer supported\n",
        "deprecated inflight@1.0.6: This module is not supported, and leaks memory.\n",
        "deprecated glob@7.2.3: Glob versions prior to v9 are no longer supported\n",
        "deprecated querystring@0.2.0: The querystring API is considered Legacy.\n",
        "added 847 packages, and audited 848 packages in 12s\n",
        "found 2 vulnerabilities (1 moderate, 1 high)\n",
        "run `npm audit` for details\n",
    );

    assert_eq!(
        package::dispatch_streams_argv(&[b"npm", b"install"], &input, b"", 0, false).unwrap(),
        StreamFilterOutput::new(
            expected.as_bytes().to_vec(),
            Vec::new(),
            EvidenceClass::PotentiallyLossy,
        ),
    );
}

#[test]
fn npm_install_reads_the_lowercase_warnings_of_npm_10_and_later() {
    let merged = concat!(
        "npm warn ERESOLVE overriding peer dependency\n",
        "npm warn deprecated inflight@1.0.6: This module is not supported, and leaks memory.\n",
        "npm warn deprecated glob@7.2.3: Glob versions prior to v9 are no longer supported\n",
        "npm warn deprecated glob@8.1.0: Glob versions prior to v9 are no longer supported\n",
        "\n",
        "added 3 packages, and audited 4 packages in 1s\n",
        "\n",
        "found 0 vulnerabilities\n",
    );

    let output =
        package::dispatch_streams_argv(&[b"npm", b"install"], merged.as_bytes(), b"", 0, false)
            .unwrap();

    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        concat!(
            "deprecated inflight@1.0.6: This module is not supported, and leaks memory.\n",
            "deprecated glob@7.2.3, glob@8.1.0: Glob versions prior to v9 are no longer supported\n",
            "npm warn ERESOLVE overriding peer dependency\n",
            "added 3 packages, and audited 4 packages in 1s\n",
            "found 0 vulnerabilities\n",
        )
    );
}

#[test]
fn npm_install_keeps_unprefixed_vulnerability_summaries() {
    for summary in [
        b"2 vulnerabilities (1 moderate, 1 high)\n".as_slice(),
        b"0 vulnerabilities\n",
        b"3 vulnerabilities (1 low, 2 critical)\n",
    ] {
        let mut stdout = b"added 10 packages, and audited 11 packages in 1s\n\n".to_vec();
        stdout.extend_from_slice(summary);

        let output =
            package::dispatch_streams_argv(&[b"npm", b"install"], &stdout, b"", 0, false).unwrap();

        assert!(contains(&output.stdout, summary), "{:?}", output.stdout);
    }
}

#[test]
fn npm_install_keeps_audit_remediation_text() {
    let stdout = concat!(
        "added 10 packages, and audited 11 packages in 1s\n",
        "\n",
        "found 2 vulnerabilities (1 moderate, 1 high)\n",
        "\n",
        "To address all issues (including breaking changes), run:\n",
        "  npm audit fix --force\n",
        "\n",
        "Run `npm audit` for details.\n",
    );

    let output =
        package::dispatch_streams_argv(&[b"npm", b"install"], stdout.as_bytes(), b"", 0, false)
            .unwrap();

    assert!(
        contains(&output.stdout, b"To address all issues"),
        "{:?}",
        output.stdout
    );
    assert!(
        contains(&output.stdout, b"npm audit fix --force"),
        "{:?}",
        output.stdout
    );
    assert!(
        contains(&output.stdout, b"Run `npm audit` for details."),
        "{:?}",
        output.stdout
    );
}

#[test]
fn pnpm_bun_yarn_and_composer_install_fixtures_match_the_pinned_oracles() {
    let cases: &[(&[&[u8]], &str, &str)] = &[
        (
            &[b"pnpm", b"install"],
            "pnpm_install.txt",
            concat!(
                "deprecated lodash.isequal@4.5.0: This package is deprecated. Use require('node:util').isDeepStrictEqual instead.\n",
                "deprecated rimraf@3.0.2: Rimraf versions prior to v4 are no longer supported\n",
                "deps +2: react 18.2.0, react-dom 18.2.0\n",
                "dev +1: vite 5.0.0\n",
            ),
        ),
        (
            &[b"pnpm", b"i"],
            "pnpm9_install.txt",
            concat!(
                "The following dependencies have build scripts that were ignored: esbuild\n",
                "To allow the execution of build scripts for these packages, add their names to \"pnpm.onlyBuiltDependencies\" in your \"package.json\", then run \"pnpm rebuild\"\n",
                "deps +2: react 18.2.0 (19.2.7 is available), react-dom 18.2.0 (19.2.7 is available)\n",
                "dev +1: vite 5.0.0 (8.0.16 is available)\n",
            ),
        ),
        (
            &[b"bun", b"add", b"react"],
            "bun_install.txt",
            concat!(
                "warn: deprecated lodash.isequal@4.5.0: This package is deprecated.\n",
                "warn: deprecated rimraf@3.0.2: Rimraf versions prior to v4 are no longer supported.\n",
                "deps +3: react@18.2.0, react-dom@18.2.0, vite@5.0.0\n",
                "3 packages installed [1.23s]\n",
            ),
        ),
        (
            &[b"yarn", b"add", b"react"],
            "yarn_install.txt",
            concat!(
                "warning \" > eslint-config-react@1.0.0\" has unmet peer dependency \"eslint@^8.0.0\".\n",
                "warning Workspaces can only be enabled in private projects.\n",
                "deps +3: react@18.2.0, react-dom@18.2.0, vite@5.0.0\n",
                "success Saved 3 new dependencies.\n",
                "Done in 5.32s.\n",
            ),
        ),
        (
            &[b"composer", b"require", b"guzzlehttp/guzzle"],
            "composer_require.txt",
            concat!(
                "Lock file operations: 4 installs, 0 updates, 0 removals\n",
                "Package operations: 4 installs, 0 updates, 0 removals\n",
                "No security vulnerability advisories found.\n",
                "Using version ^7.8 for guzzlehttp/guzzle\n",
                "deps +4: guzzlehttp/guzzle (7.8.0), guzzlehttp/promises (2.0.1), guzzlehttp/psr7 (2.6.1), psr/http-client (1.0.3)\n",
            ),
        ),
    ];

    for (argv, fixture_name, expected) in cases {
        let input = fixture(fixture_name);
        assert_eq!(
            package::dispatch_streams_argv(argv, &input, b"", 0, false).unwrap(),
            StreamFilterOutput::new(
                expected.as_bytes().to_vec(),
                Vec::new(),
                EvidenceClass::PotentiallyLossy,
            ),
            "fixture {fixture_name}",
        );
    }
}

/// pnpm writes errors and warnings to stdout, padded with thin spaces.
#[test]
fn pnpm_install_keeps_errors_and_peer_warnings() {
    let peers = concat!(
        ".\n",
        "└─┬ react-dom 18.2.0\n",
        "  └── ✕ unmet peer react@^18.2.0: found 17.0.2\n",
    );
    let failed = format!(
        concat!(
            "Progress: resolved 1, reused 0, downloaded 0, added 0\n",
            "Packages: +6\n",
            "++++++\n",
            "\u{2009}ERR_PNPM_PEER_DEP_ISSUES\u{2009} Unmet peer dependencies\n",
            "\n{}",
            "hint: To disable failing on peer dependency issues, add the following to pnpm-workspace.yaml in your project root:\n",
            "\n",
            "  strictPeerDependencies: false\n",
        ),
        peers
    );
    let installed = format!(
        concat!(
            "\u{2009}WARN\u{2009} deprecated left-pad@1.3.0: use String.prototype.padStart()\n",
            "\u{2009}WARN\u{2009} 2 deprecated subdependencies found: har-validator@5.1.5, uuid@3.4.0\n",
            "\u{2009}WARN\u{2009} Issues with peer dependencies found\n",
            "{}\n",
            "dependencies:\n",
            "+ left-pad 1.3.0 deprecated\n",
            "- lodash 4.17.15\n",
            "\n",
            "Done in 1.1s using pnpm v10.19.0\n",
        ),
        peers
    );
    for (input, exit_code, expected) in [
        (
            failed,
            1,
            format!(
                "ERR_PNPM_PEER_DEP_ISSUES Unmet peer dependencies\n{peers}{}  strictPeerDependencies: false\nPackages: +6\n",
                "hint: To disable failing on peer dependency issues, add the following to pnpm-workspace.yaml in your project root:\n",
            ),
        ),
        (
            installed,
            0,
            format!(
                "WARN 2 deprecated subdependencies found: har-validator@5.1.5, uuid@3.4.0\nWARN Issues with peer dependencies found\n{peers}deprecated left-pad@1.3.0: use String.prototype.padStart()\ndeps -1: lodash 4.17.15\ndeps +1: left-pad 1.3.0\n",
            ),
        ),
    ] {
        let output = package::dispatch_streams_argv(
            &[b"pnpm", b"install"],
            input.as_bytes(),
            b"",
            exit_code,
            false,
        )
        .unwrap();
        assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
    }
}

#[test]
fn pip_list_and_outdated_tables_preserve_every_row_fact() {
    let list = concat!(
        "Package    Version\n",
        "---------- -------\n",
        "requests   2.31.0\n",
        "urllib3    2.0.7\n",
    );
    assert_eq!(
        package::dispatch_streams_argv(&[b"pip", b"list"], list.as_bytes(), b"", 0, false).unwrap(),
        StreamFilterOutput::new(
            b"requests 2.31.0\nurllib3 2.0.7\n".to_vec(),
            Vec::new(),
            EvidenceClass::FactComplete,
        ),
    );

    let outdated = concat!(
        "Package Version Latest Type\n",
        "------- ------- ------ -----\n",
        "pip     23.0    24.0   wheel\n",
    );
    assert_eq!(
        package::dispatch_streams_argv(
            &[b"pip3", b"list", b"--outdated"],
            outdated.as_bytes(),
            b"warning from index\n",
            0,
            false,
        )
        .unwrap(),
        StreamFilterOutput::new(
            b"Package Version Latest Type\npip 23.0 24.0 wheel\n".to_vec(),
            b"warning from index\n".to_vec(),
            EvidenceClass::FactComplete,
        ),
    );
}

#[test]
fn pip_list_keeps_distributions_named_package() {
    for (argv, table, expected) in [
        (
            &[b"pip".as_slice(), b"list", b"--path", b"env"][..],
            b"Package    Version\n---------- -------\npackage    1.0\nother      2.0\n".as_slice(),
            b"package 1.0\nother 2.0\n".as_slice(),
        ),
        (
            &[b"pip3", b"list", b"--outdated"],
            b"Package Version Latest Type\n------- ------- ------ -----\nPackage 1.0     2.0    wheel\n",
            b"Package Version Latest Type\nPackage 1.0 2.0 wheel\n",
        ),
    ] {
        assert_eq!(
            package::dispatch_streams_argv(argv, table, b"notice\n", 0, false).unwrap(),
            StreamFilterOutput::new(expected.to_vec(), b"notice\n".to_vec(), EvidenceClass::FactComplete)
        );
    }
}

#[test]
fn pip_list_preserves_editable_paths_and_unrecognized_tables_exactly() {
    for table in [
        b"Package Version Editable project location\n------- ------- -------------------------\nother   1.0     /tmp/test  location\npackage 1.0\n".as_slice(),
        b"Package Version\n------- -------\nother   1.0\npackage 2.0 extra\n",
        b"Package Version\n------- -------\nother   1.0\npackage 2",
        b"Package Version Latest Type\n------- ------- ------ -----\nother   1.0     2.0\n",
        b"Package Version Latest Type\n------- ------- ------ -----\nother   1.0     2.0    egg\n",
        b"other   1.0\npackage 2.0\n",
    ] {
        assert_eq!(
            package::dispatch_streams_argv(&[b"pip3", b"list"], table, b"notice\n", 0, false).unwrap(),
            StreamFilterOutput::new(table.to_vec(), b"notice\n".to_vec(), EvidenceClass::ByteExact)
        );
    }
}

#[test]
fn pip_list_skips_compaction_on_failure_lossless_or_invalid_utf8() {
    let table = b"Package Version\n------- -------\npackage 1.0\n";
    for (status, lossless, stderr) in [
        (2, false, b"error\n".as_slice()),
        (0, true, b"notice\n"),
        (0, false, b"\xff"),
    ] {
        assert_eq!(
            package::dispatch_streams_argv(&[b"pip", b"list"], table, stderr, status, lossless)
                .unwrap(),
            StreamFilterOutput::new(table.to_vec(), stderr.to_vec(), EvidenceClass::ByteExact)
        );
    }
}

#[test]
fn pip_install_summarizes_progress_and_keeps_the_result() {
    let input = concat!(
        "Collecting requests==2.31.0\n",
        "  Downloading requests-2.31.0-py3-none-any.whl (62 kB)\n",
        "     ---- 62.0/62.0 kB 3.2 MB/s eta 0:00:00\n",
        "Requirement already satisfied: urllib3<3,>=1.21.1 in /usr/lib/python3/dist-packages (from requests) (2.0.7)\n",
        "Installing collected packages: requests, urllib3\n",
        "Successfully installed requests-2.31.0 urllib3-2.0.7\n",
    );
    let expected = concat!(
        "Satisfied 1: urllib3<3,>=1.21.1 (2.0.7)\n",
        "Successfully installed requests-2.31.0 urllib3-2.0.7\n",
    );
    assert_eq!(
        package::dispatch_streams_argv(
            &[b"pip", b"install", b"requests"],
            input.as_bytes(),
            b"",
            0,
            false,
        )
        .unwrap(),
        StreamFilterOutput::new(
            expected.as_bytes().to_vec(),
            Vec::new(),
            EvidenceClass::PotentiallyLossy,
        ),
    );
}

#[test]
fn scripts_shorten_finished_pip_installs_and_keep_a_failed_one() {
    let steps = concat!(
        "Collecting markupsafe\n",
        "  Downloading markupsafe-3.0.4.tar.gz (153 kB)\n",
        "  Installing build dependencies: started\n",
        "  Installing build dependencies: finished with status 'done'\n",
    );
    let failed = concat!(
        "Collecting markupsafe\n",
        "  Preparing metadata (pyproject.toml): started\n",
        "  Preparing metadata (pyproject.toml): finished with status 'error'\n",
        "  error: subprocess-exited-with-error\n",
    );
    let input = format!(
        "pip install markupsafe\n{steps}{}pip install idna\n{}Downloading model.bin\n{failed}",
        concat!(
            "Installing collected packages: markupsafe\n",
            "  Attempting uninstall: markupsafe\n",
            "    Found existing installation: MarkupSafe 2.1.5\n",
            "    Uninstalling MarkupSafe-2.1.5:\n",
            "      Successfully uninstalled MarkupSafe-2.1.5\n",
            "WARNING: The script demo is installed in '/x/bin' which is not on PATH.\n",
            "Successfully installed markupsafe-3.0.4\n",
        ),
        "Requirement already satisfied: idna in ./v/lib/python3.12/site-packages (3.22)\n",
    );
    let output = tapas::filters::build::dispatch_streams_argv(
        &[b"make", b"install"],
        input.as_bytes(),
        b"",
        2,
        false,
    )
    .unwrap();
    let expected = format!(
        "pip install markupsafe\n{}pip install idna\n{}Downloading model.bin\n{failed}",
        concat!(
            "Found existing installation: MarkupSafe 2.1.5\n",
            "WARNING: The script demo is installed in '/x/bin' which is not on PATH.\n",
            "Successfully installed markupsafe-3.0.4\n",
        ),
        "Satisfied 1: idna (3.22)\n",
    );
    assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
}

#[test]
fn install_warnings_on_the_other_stream_stay_exact() {
    let report = b"husky - .git cannot be found, hooks NOT installed\n\nadded 53 packages, and audited 54 packages in 433ms\n\n3 packages are looking for funding\n  run `npm fund` for details\n\nfound 0 vulnerabilities\n";
    let warnings = b"npm warn deprecated left-pad@1.3.0:  use String.prototype.padStart()\n";
    let output =
        package::dispatch_streams_argv(&[b"npm", b"ci"], report, warnings, 0, false).unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "husky - .git cannot be found, hooks NOT installed\nadded 53 packages, and audited 54 packages in 433ms\nfound 0 vulnerabilities\n"
    );
    assert_eq!(output.stderr, warnings);
}

#[test]
fn failed_pip_routes_preserve_both_streams_byte_for_byte() {
    let install_stdout = b"Collecting missing-package==1.0\n";
    let install_stderr =
        b"ERROR: Could not find a version that satisfies the requirement missing-package==1.0\n";
    let install = package::dispatch_streams_argv(
        &[b"pip", b"install", b"missing-package==1.0"],
        install_stdout,
        install_stderr,
        1,
        false,
    )
    .unwrap();
    assert_eq!(install.evidence, EvidenceClass::ByteExact);
    assert_eq!(install.stdout, install_stdout);
    assert_eq!(install.stderr, install_stderr);

    let list_stdout = concat!(
        "Package    Version\n",
        "---------- -------\n",
        "requests   2.31.0\n",
    )
    .as_bytes();
    let list_stderr = b"ERROR: interrupted while reading installed distributions\n";
    let list =
        package::dispatch_streams_argv(&[b"pip3", b"list"], list_stdout, list_stderr, 2, false)
            .unwrap();
    assert_eq!(list.evidence, EvidenceClass::ByteExact);
    assert_eq!(list.stdout, list_stdout);
    assert_eq!(list.stderr, list_stderr);
}

#[test]
fn exact_query_machine_and_lossless_requests_preserve_both_streams() {
    let tree = fixture("npm_ls.txt");
    let stderr = b"diagnostic\n";
    let cases: &[&[&[u8]]] = &[
        &[b"npm", b"ls", b"--json"],
        &[b"pnpm", b"list", b"--format", b"json"],
        &[b"yarn", b"list", b"--reporter", b"ndjson"],
        &[b"pip", b"list", b"--format", b"json"],
        &[b"npm", b"ls", b"--help"],
        &[b"npm", b"help"],
        &[b"pip3", b"list", b"-h"],
    ];
    for argv in cases {
        assert_eq!(
            package::dispatch_streams_argv(argv, &tree, stderr, 0, false).unwrap(),
            StreamFilterOutput::new(tree.clone(), stderr.to_vec(), EvidenceClass::ByteExact,),
            "argv {argv:?}",
        );
    }

    let invalid = b"Collecting bad-\xff\n";
    assert_eq!(
        package::dispatch_streams_argv(&[b"pip", b"install", b"bad"], invalid, stderr, 0, true,)
            .unwrap(),
        StreamFilterOutput::new(invalid.to_vec(), stderr.to_vec(), EvidenceClass::ByteExact,),
    );
}

#[test]
fn option_terminator_keeps_later_json_text_from_forcing_exact_mode() {
    let tree = fixture("npm_ls.txt");
    let output =
        package::dispatch_streams_argv(&[b"npm", b"ls", b"--", b"--json"], &tree, b"", 0, false)
            .unwrap();
    assert_eq!(output.evidence, EvidenceClass::FactComplete);
    assert_eq!(
        output.stdout,
        b"demo-app@1.0.0 /private/repo\n chalk@4.1.2\n debug@4.3.4\n"
    );
}

#[test]
fn failed_npm_install_stays_raw() {
    let stdout = b"added 1 package in 1s\n";
    let unrecognized = b"connection closed unexpectedly\n";
    assert_eq!(
        package::dispatch_streams_argv(&[b"npm", b"install"], stdout, unrecognized, 1, false,)
            .unwrap(),
        StreamFilterOutput::new(
            stdout.to_vec(),
            unrecognized.to_vec(),
            EvidenceClass::ByteExact,
        ),
    );

    let recognized = b"npm ERR! code E404\nnpm ERR! 404 Not Found\n";
    assert_eq!(
        package::dispatch_streams_argv(&[b"npm", b"install"], b"", recognized, 1, false).unwrap(),
        StreamFilterOutput::new(Vec::new(), recognized.to_vec(), EvidenceClass::ByteExact),
    );
}

#[test]
fn every_declared_package_action_routes_to_its_family_filter() {
    for action in [b"install".as_slice(), b"i", b"ci", b"add", b"remove", b"rm"] {
        for manager in [b"npm".as_slice(), b"pnpm", b"yarn", b"bun"] {
            let output = package::dispatch_streams_argv(
                &[manager, action],
                b"added 1 packages in 1s\n",
                b"",
                0,
                false,
            )
            .unwrap();
            assert_eq!(output.evidence, EvidenceClass::PotentiallyLossy);
        }
    }

    for action in [
        b"install".as_slice(),
        b"require",
        b"update",
        b"upgrade",
        b"remove",
        b"create-project",
    ] {
        let output = package::dispatch_streams_argv(
            &[b"composer", action],
            b"Nothing to install, update or remove\n",
            b"",
            0,
            false,
        )
        .unwrap();
        assert_eq!(output.evidence, EvidenceClass::PotentiallyLossy);
    }

    for action in [b"install".as_slice(), b"download", b"wheel"] {
        let output = package::dispatch_streams_argv(
            &[b"pip", action],
            b"Collecting example==1.0\n",
            b"",
            0,
            false,
        )
        .unwrap();
        assert_eq!(output.evidence, EvidenceClass::PotentiallyLossy);
    }
}

#[test]
fn composer_remove_names_the_removed_packages_once() {
    let output = package::dispatch_streams_argv(
        &[b"composer", b"remove", b"acme/log"],
        b"Lock file operations: 0 installs, 0 updates, 2 removals\n\
            \x20 - Removing acme/log (3.0.2)\n\
            \x20 - Removing acme/clock (1.0.0)\n\
            Writing lock file\n\
            Package operations: 0 installs, 0 updates, 2 removals\n\
            \x20 - Removing acme/log (3.0.2)\n\
            \x20 - Removing acme/clock (1.0.0)\n",
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "Lock file operations: 0 installs, 0 updates, 2 removals\n\
         Package operations: 0 installs, 0 updates, 2 removals\n\
         deps -2: acme/log (3.0.2), acme/clock (1.0.0)\n"
    );
}

#[test]
fn composer_failed_resolution_keeps_the_conflict_block() {
    let stderr = b"Your requirements could not be resolved to an installable set of packages.\n\n  Problem 1\n    - Root composer.json requires demo/pkg ^2, found demo/pkg[1.0.0].\n";

    assert_eq!(
        package::dispatch_streams_argv(&[b"composer", b"install"], b"", stderr, 1, false).unwrap(),
        StreamFilterOutput::new(Vec::new(), stderr.to_vec(), EvidenceClass::ByteExact),
    );
}

#[test]
fn uv_package_routes_compact_only_recognized_human_output() {
    let input = b"Resolved 5 packages in 20ms\nPrepared 2 packages in 10ms\nInstalled 2 packages in 4ms\n + flask==3.0.0\n + click==8.1.7\n";
    for argv in [
        &[b"uv".as_slice(), b"sync"][..],
        &[b"uv".as_slice(), b"add", b"flask"][..],
        &[b"uv".as_slice(), b"remove", b"flask"][..],
        &[b"uv".as_slice(), b"lock"][..],
        &[b"uv".as_slice(), b"pip", b"install", b"flask"][..],
        &[b"uv".as_slice(), b"pip", b"sync", b"requirements.txt"][..],
        &[b"uv".as_slice(), b"pip", b"compile", b"requirements.in"][..],
    ] {
        let output = package::dispatch_streams_argv(argv, input, b"", 0, false).unwrap();
        assert_eq!(output.evidence, EvidenceClass::PotentiallyLossy, "{argv:?}");
        assert_eq!(output.stdout, input, "{argv:?}");
    }

    for argv in [
        &[b"uv".as_slice(), b"sync", b"--json"][..],
        &[b"uv".as_slice(), b"sync", b"--", b"--json"][..],
        &[b"uvx".as_slice(), b"ruff"][..],
    ] {
        let output = package::dispatch_streams_argv(argv, input, b"", 0, false).unwrap();
        if argv.get(2) == Some(&b"--".as_slice()) {
            assert_eq!(output.evidence, EvidenceClass::PotentiallyLossy);
        } else {
            assert_eq!(output.evidence, EvidenceClass::ByteExact, "{argv:?}");
        }
    }
}

#[test]
fn uv_sync_drops_only_build_and_download_progress() {
    let input = concat!(
        "Using CPython 3.11.15 interpreter at: /usr/bin/python3.11\n",
        "Creating virtual environment at: .venv\n",
        "Resolved 20 packages in 170ms\n",
        "warning: The package `six==1.17.0` does not have an extra named `nothing`\n",
        "   Building up @ file:///work/up\n",
        "Downloading pygments (1.2MiB)\n",
        " Downloading pygments\n",
        "      Built up @ file:///work/up\n",
        "Prepared 1 package in 150ms\n",
        " ~ up==0.1.0 (from file:///work/up)\n",
    );
    let expected = concat!(
        "Using CPython 3.11.15 interpreter at: /usr/bin/python3.11\n",
        "Creating virtual environment at: .venv\n",
        "Resolved 20 packages in 170ms\n",
        "warning: The package `six==1.17.0` does not have an extra named `nothing`\n",
        "Prepared 1 package in 150ms\n",
        " ~ up==0.1.0 (from file:///work/up)\n",
    );

    let output =
        package::dispatch_streams_argv(&[b"uv", b"sync"], b"", input.as_bytes(), 0, false).unwrap();

    assert_eq!(String::from_utf8(output.stderr).unwrap(), expected);
}

#[test]
fn uv_pip_list_preserves_every_name_version_and_stderr() {
    let table = fixture("uv_pip_list.txt");
    let stderr = b"Using Python 3.12 environment at: /tmp/my  env\n";
    for argv in [
        &[b"uv".as_slice(), b"pip", b"list"][..],
        &[b"uv", b"pip", b"list", b"--system"],
        &[b"uv", b"pip", b"list", b"--exclude-editable"],
        &[b"uv", b"pip", b"list", b"--system", b"--exclude-editable"],
        &[b"uv", b"pip", b"list", b"--python", b"/tmp/my  env"],
        &[
            b"uv",
            b"pip",
            b"list",
            b"-p",
            b"3.12",
            b"--exclude-editable",
        ],
        &[b"uv", b"pip", b"list", b"--python=.venv"],
    ] {
        assert_eq!(
            package::dispatch_streams_argv(argv, &table, stderr, 0, false).unwrap(),
            StreamFilterOutput::new(
                b"click 8.1.7\npackage 1.0rc1\ntyping-extension 4.12.2\n".to_vec(),
                stderr.to_vec(),
                EvidenceClass::FactComplete
            )
        );
    }
}

#[test]
fn uv_pip_list_preserves_exact_modes_failures_and_unfamiliar_tables() {
    let table = fixture("uv_pip_list.txt");
    let argv: &[&[u8]] = &[b"uv", b"pip", b"list"];
    let stderr = b"warning: no environment\n";
    for (args, stdout, exit, lossless) in [
        (argv, table.as_slice(), 1, false),
        (&[b"uv", b"pip", b"list", b"--python", b"--format=json"], &table, 0, false),
        (&[b"uv", b"pip", b"list", b"--python="], &table, 0, false),
        (&[b"uv", b"pip", b"list", b"--python", b".venv", b"--format=freeze"], &table, 0, false),
        (&[b"uv", b"pip", b"list", b"--exclude-editable", b"--outdated"], &table, 0, false),
        (&[b"uv", b"pip", b"list", b"-p", b".venv"], &table, 1, false),
        (argv, &table, 0, true),
        (&[b"uv", b"pip", b"list", b"--format", b"json"], &table, 0, false),
        (argv, b"Package Version\n------- -------\ndemo unknown\n", 0, false),
        (&[b"uv", b"pip", b"list", b"--format=json"], &table, 0, false),
        (&[b"uv", b"pip", b"list", b"--outdated"], &table, 0, false),
        (argv, b"Package Version Editable project location\n------- ------- --------\ndemo 1.0 /my  project\n", 0, false),
        (argv, b"Package Version\n------- -------\ndemo  1.0\ntruncated", 0, false),
        (argv, b"Package Version\n------- -------\ndemo 1.0 extra\n", 0, false),
        (argv, b"Package Version\n------- -------\n", 0, false),
    ] {
        assert_eq!(package::dispatch_streams_argv(args, stdout, stderr, exit, lossless).unwrap(), StreamFilterOutput::new(stdout.to_vec(), stderr.to_vec(), EvidenceClass::ByteExact));
    }
}

#[test]
fn uv_preserves_indented_package_changes_on_either_stream() {
    let changes = b" - demo==1.0.0\n + demo==2.0.0\n + added==3.0.0\n";
    for input in [
        changes.as_slice(),
        b"Installed 2 packages in 4ms\n - demo==1.0.0\n + demo==2.0.0\n + added==3.0.0\n",
    ] {
        for (stdout, stderr) in [(input, b"".as_slice()), (b"".as_slice(), input)] {
            assert_eq!(
                package::dispatch_streams_argv(&[b"uv", b"sync"], stdout, stderr, 0, false)
                    .unwrap(),
                StreamFilterOutput::new(
                    stdout.to_vec(),
                    stderr.to_vec(),
                    EvidenceClass::PotentiallyLossy
                ),
            );
        }
    }
    let unrelated = b" + ordinary text\n - another line\n";
    assert_eq!(
        package::dispatch_streams_argv(&[b"uv", b"sync"], unrelated, b"", 0, false).unwrap(),
        StreamFilterOutput::new(unrelated.to_vec(), Vec::new(), EvidenceClass::ByteExact),
    );
}

#[test]
fn pip_exact_subcommands_and_option_terminators_follow_policy_boundaries() {
    let input = b"Collecting demo==1.0\nSuccessfully installed demo-1.0\n";
    for argv in [
        &[b"pip".as_slice(), b"freeze"][..],
        &[b"pip3".as_slice(), b"show", b"demo"][..],
        &[b"pip".as_slice(), b"check"][..],
        &[b"pip".as_slice(), b"inspect"][..],
        &[b"pip".as_slice(), b"list", b"--format=json"][..],
    ] {
        let output =
            package::dispatch_streams_argv(argv, input, b"diagnostic\n", 0, false).unwrap();
        assert_eq!(output.evidence, EvidenceClass::ByteExact, "{argv:?}");
    }

    let after_terminator = package::dispatch_streams_argv(
        &[b"pip", b"install", b"demo", b"--", b"--format=json"],
        input,
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(after_terminator.evidence, EvidenceClass::PotentiallyLossy);

    let malformed = package::dispatch_streams_argv(
        &[b"uv", b"sync"],
        b"Resolved 1 package\n\xff",
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(malformed.evidence, EvidenceClass::ByteExact);

    let failed = b"error: failed to resolve dependencies\nCaused by: registry unavailable\n";
    let output = package::dispatch_streams_argv(&[b"uv", b"sync"], b"", failed, 1, false).unwrap();
    assert_eq!(output.evidence, EvidenceClass::ByteExact);
    assert_eq!(output.stderr, failed);
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

#[test]
fn scripts_leave_out_installed_packages_unless_something_follows_them() {
    let packages: String = (0..20)
        .map(|n| format!("  - Installing acme/part-{n} (1.0.{n}): Extracting archive\n"))
        .collect();
    let input = "composer install\n\
        Package operations: 22 installs, 0 updates, 0 removals\n\
        \x20 - Downloading psr/log (3.0.2)\n\
        \x20 - Installing psr/log (3.0.2): Extracting archive\n\
        \x20 - Installing acme/hooks (1.0.0): Extracting archive\n\
        Generating autoload files\n\
        poetry install\n\
        Package operations: 3 installs, 1 update, 0 removals\n\
        \x20 \x1b[34;1m-\x1b[39;22m \x1b[39mInstalling \x1b[36mcertifi\x1b[39m (\x1b[32m2026.11.20\x1b[39m)\n\
        \x20 - Updating idna (3.21 -> 3.22)\n\
        \x20 - Installing h11 (0.16.0)\n\
        \x20 - Installing rich (15.0.0)\n\
        pdm install\n\
        \x20 \u{2714} Install h11 0.16.0 successful\n\
        \x20 \u{2716} Install lxml 6.0.0 failed\n\
        bundle install\n\
        Fetching gem metadata from https://rubygems.org/..\n\
        Using rake 13.2.1\n\
        Fetching json 2.9.1\n\
        Installing json 2.9.1 with native extensions\n\
        Fetching prism 1.4.0 (arm64-darwin)\n\
        Installing prism 1.4.0 (arm64-darwin)\n\
        Installing pg 1.5.9 with native extensions\n\
        Gem::Ext::BuildError: ERROR: Failed to build gem native extension.\n\
        Using Ruby 3.4.1 for this build\n\
        docker push acme/app\n\
        4bcff63911fc: Preparing\n\
        4bcff63911fc: Layer already exists\n\
        4bcff63911fc: unexpected EOF\n"
        .replacen("  - Downloading", &format!("{packages}  - Downloading"), 1);
    let output = tapas::filters::build::dispatch_streams_argv(
        &[b"make", b"setup"],
        input.as_bytes(),
        b"",
        2,
        false,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "composer install\n\
        Package operations: 22 installs, 0 updates, 0 removals\n\
        \x20 - Installing acme/hooks (1.0.0): Extracting archive\n\
        Generating autoload files\n\
        poetry install\n\
        Package operations: 3 installs, 1 update, 0 removals\n\
        \x20 - Installing certifi (2026.11.20)\n\
        \x20 - Updating idna (3.21 -> 3.22)\n\
        \x20 - Installing rich (15.0.0)\n\
        pdm install\n\
        \x20 \u{2714} Install h11 0.16.0 successful\n\
        \x20 \u{2716} Install lxml 6.0.0 failed\n\
        bundle install\n\
        Fetching gem metadata from https://rubygems.org/..\n\
        Installing pg 1.5.9 with native extensions\n\
        Gem::Ext::BuildError: ERROR: Failed to build gem native extension.\n\
        Using Ruby 3.4.1 for this build\n\
        docker push acme/app\n\
        4bcff63911fc: unexpected EOF\n"
    );

    // A few packages are what the reader wants to know.
    let added = "Package operations: 2 installs, 0 updates, 0 removals\n\n\
        \x20 - Installing certifi (2026.11.20)\n\
        \x20 - Installing requests (2.31.0)\n\nWriting lock file\n";
    let argv: &[&[u8]] = &[b"poetry", b"add", b"requests"];
    let output =
        tapas::filters::build::dispatch_streams_argv(argv, added.as_bytes(), b"", 0, false)
            .unwrap();
    assert_eq!(String::from_utf8(output.stdout).unwrap(), added);

    // Other programs print similar lines.
    let deploy = "Using Python 3.11.4\nUsing kubectl 1.29.2\nFetching schema 2.1\n\
        \x20 - Installing seed data for tenant (eu-west-1)\n\
        \x20 - Installing seed data for tenant (us-east-1)\n\
        WARNING: the deploy key expires soon\n\
        Requirement already satisfied: six in /x/site-packages (1.16.0)\n";
    let output = tapas::filters::build::dispatch_streams_argv(
        &[b"make", b"deploy"],
        deploy.as_bytes(),
        b"",
        0,
        false,
    )
    .unwrap();
    let kept = deploy.split("Requirement").next().unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("{kept}Satisfied 1: six (1.16.0)\n")
    );
}
