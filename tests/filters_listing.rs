use tapas::filters::{EvidenceClass, FilterOutput, listing};
mod common;
use common::fixture;

type RouteCase<'a> = (&'a [&'a [u8]], &'a [u8], i32, bool);

#[test]
fn tree_pipe_filter_matches_the_pinned_oracle() {
    let input = fixture("tree_src.txt");
    let expected = concat!(
        "src/\n",
        "  filters\n",
        "    detect.zig\n",
        "~git_add.zig\n",
        "~git_blame.zig\n",
        "~git_branch.zig\n",
        "~git_checkout.zig\n",
        "~git_commit.zig\n",
        "~git_diff.zig\n",
        "~git_fetch.zig\n",
        "~git_log.zig\n",
        "~git_merge.zig\n",
        "~git_pull.zig\n",
        "~git_push.zig\n",
        "~git_rebase.zig\n",
        "~git_show.zig\n",
        "~git_stash.zig\n",
        "~git_status.zig\n",
        "~rg.zig\n",
        "~sigil_rle.zig\n",
        "~validator.zig\n",
        "  main.zig\n",
        "~pipeline.zig\n",
        "~util.zig\n",
        "\n",
        "2 directories, 22 files\n",
    );

    assert!(listing::matches(&input));
    assert_eq!(
        listing::apply_matched(&input).unwrap(),
        FilterOutput::new(expected.as_bytes().to_vec(), EvidenceClass::FactComplete)
    );
}

#[test]
fn grep_compacts_only_large_path_prefixed_multi_file_human_matches() {
    let input = fixture("grep_multifile.txt");
    let output = listing::dispatch_streams_argv(
        &[b"grep", b"-nH", b"needle", b"src/a.rs", b"src/b.rs"],
        &input,
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(output.evidence, EvidenceClass::PotentiallyLossy);
    let mut expected = String::new();
    for (path, text) in [("src/a.rs", "alpha"), ("src/b.rs", "beta")] {
        expected.push_str(path);
        for line in 0..10 {
            expected.push_str(&format!(":{line}: needle {text}\n"));
        }
        expected.push_str(&format!("{path}: ... 100 more matches\n"));
    }
    assert_eq!(output.stdout, expected.as_bytes());

    for argv in [
        &[
            b"grep".as_slice(),
            b"-c",
            b"needle",
            b"src/a.rs",
            b"src/b.rs",
        ][..],
        &[
            b"grep".as_slice(),
            b"-o",
            b"needle",
            b"src/a.rs",
            b"src/b.rs",
        ][..],
        &[
            b"grep".as_slice(),
            b"-A",
            b"2",
            b"needle",
            b"src/a.rs",
            b"src/b.rs",
        ][..],
        &[b"grep".as_slice(), b"needle", b"src/a.rs"][..],
    ] {
        let exact = listing::dispatch_streams_argv(argv, &input, b"", 0, false).unwrap();
        assert_eq!(exact.evidence, EvidenceClass::ByteExact, "{argv:?}");
    }

    let no_match = listing::dispatch_streams_argv(
        &[b"grep", b"needle", b"src/a.rs", b"src/b.rs"],
        b"",
        b"",
        1,
        false,
    )
    .unwrap();
    assert_eq!(no_match.evidence, EvidenceClass::ByteExact);

    let plain = ["src/a.rs", "src/b.rs"]
        .map(|path| format!("{path}:needle  value:42\n").repeat(110))
        .concat();
    let terminated = listing::dispatch_streams_argv(
        &[
            b"grep",
            b"needle",
            b"src/a.rs",
            b"src/b.rs",
            b"--",
            b"--count",
        ],
        plain.as_bytes(),
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(terminated.evidence, EvidenceClass::PotentiallyLossy);
    let expected = ["src/a.rs", "src/b.rs"]
        .map(|path| {
            let hits = ":needle  value:42\n".repeat(10);
            format!("{path}{hits}{path}: ... 100 more matches\n")
        })
        .concat();
    assert_eq!(terminated.stdout, expected.as_bytes());

    let colon_path_input = (0..110)
        .flat_map(|line| {
            [
                format!("src/a:part.rs:{line}: needle alpha\n"),
                format!("src/b.rs:{line}: needle beta\n"),
            ]
        })
        .collect::<String>()
        .into_bytes();
    let colon_path = listing::dispatch_streams_argv(
        &[b"grep", b"-nH", b"needle", b"src/a:part.rs", b"src/b.rs"],
        &colon_path_input,
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(colon_path.evidence, EvidenceClass::ByteExact);
    assert_eq!(colon_path.stdout, colon_path_input);

    let colon_pattern = listing::dispatch_streams_argv(
        &[b"grep", b"-nH", b"needle: alpha", b"src/a.rs", b"src/b.rs"],
        &input,
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(colon_pattern.evidence, EvidenceClass::PotentiallyLossy);
}

#[test]
fn numbered_grep_preserves_every_hit_for_one_matching_file_or_paths_with_spaces() {
    for paths in [["a.log", "empty"], ["a  file.log", "b.log"]] {
        let argv = [
            b"grep".as_slice(),
            b"-n",
            b"event",
            paths[0].as_bytes(),
            paths[1].as_bytes(),
        ];
        let mut input = String::new();
        let mut expected = String::new();
        for path in paths {
            if path == "empty" {
                continue;
            }
            expected.push_str(path);
            for line in 1..=200 {
                let hit = format!(":{line}:event  first\tvalue\n");
                input.push_str(path);
                input.push_str(&hit);
                expected.push_str(&hit);
            }
        }
        let output =
            listing::dispatch_streams_argv(&argv, input.as_bytes(), b"", 0, false).unwrap();
        assert_eq!(output.evidence, EvidenceClass::FactComplete);
        assert_eq!(output.stdout, expected.as_bytes());
    }
}

#[test]
fn numbered_grep_drops_only_repeated_paths_at_any_size() {
    let grep = |arguments: &[&str], stdout: &str| {
        let argv: Vec<_> = std::iter::once(b"grep".as_slice())
            .chain(arguments.iter().map(|argument| argument.as_bytes()))
            .collect();
        let output = listing::dispatch_streams_argv(&argv, stdout.as_bytes(), b"", 0, false);
        String::from_utf8(output.unwrap().stdout).unwrap()
    };
    let input = "src/b.rs:3:let  a\t= x;\nsrc/b.rs:9:x\nBinary file src/c matches\nsrc/b.rs:12:x\nsrc/a b.rs:1:x\nsrc/a b.rs:2:y\n";
    let grouped = "src/b.rs:3:let  a\t= x;\n:9:x\nBinary file src/c matches\nsrc/b.rs:12:x\nsrc/a b.rs:1:x\n:2:y\n";
    for arguments in [
        &["-rn", "x", "src"][..],
        &["-Rn", "x"],
        &[
            "-r",
            "-inE",
            "--include=*.rs",
            "--exclude-dir",
            "target",
            "x",
            "src",
        ],
        &["--recursive", "--line-number", "-e", "x", "-m", "5", "src"],
        &["x", "src", "-rn"],
    ] {
        assert_eq!(grep(arguments, input), grouped, "{arguments:?}");
    }
    assert_eq!(
        grep(
            &["-n", "x", "a.rs", "b.rs"],
            "a.rs:1:x\na.rs:2:x\nb.rs:1:x\n"
        ),
        "a.rs:1:x\n:2:x\nb.rs:1:x\n"
    );
    for arguments in [
        // Without both a filename and a line number, the text could hold either.
        &["-r", "x", "src"][..],
        &["-rhn", "x", "src"],
        &["-rn", "--no-filename", "x", "src"],
        &["-r", "-e", "-n", "src"],
        &["-r", "x", "--", "-n"],
        // Other output shapes stay exact.
        &["-rno", "x", "src"],
        &["-rnZ", "x", "src"],
        &["-rn", "-C2", "--no-group-separator", "x", "src"],
        &["-r", "-C2", "x", "src"],
        &["-rn", "--color=always", "x", "src"],
    ] {
        assert_eq!(grep(arguments, input), input, "{arguments:?}");
    }
}

#[test]
fn numbered_searches_keep_paths_that_could_hold_a_line_number() {
    let input = "logs/app-10:30:15.log:1:x\nlogs/app-10:30:15.log:2:x\nlogs/app-10:30:00.log:1:x\nc/t:5:1:x\nc/t:5:2:x\nc/t:7:1:x\n";
    for argv in [[b"grep".as_slice(), b"-rn", b"x"], [b"rg", b"-n", b"x"]] {
        let output =
            listing::dispatch_streams_argv(&argv, input.as_bytes(), b"", 0, false).unwrap();
        assert_eq!(String::from_utf8(output.stdout).unwrap(), input);
    }
}

#[test]
fn numbered_searches_drop_repeated_paths_from_context_lines() {
    let input = "\
src/a-1-b.rs-9-  one-2-
src/a-1-b.rs-10-
src/a-1-b.rs:11:x
src/a-1-b.rs-12-at 1-13-2
--
src/a-1-b.rs-20-y
src/a-1-b.rs:21:x
--
src/c.rs:1:x
src/c.rs-2-- [ ] y
src/c.rs-3-at 10:30:15
src/c.rs-4-z
src/c.rs:5:x
--
src/d.rs-6-cut off by head
src/d.rs-7-y
";
    let grouped = "\
src/a-1-b.rs-9-  one-2-
-10-
:11:x
-12-at 1-13-2
--
-20-y
:21:x
--
src/c.rs:1:x
-2-- [ ] y
src/c.rs-3-at 10:30:15
src/c.rs-4-z
:5:x
--
src/d.rs-6-cut off by head
src/d.rs-7-y
";
    for command in [
        "grep -rn -C2 x src",
        "grep -rnA2 x src",
        "grep -rnB 2 x src",
        "grep -A 1 -rn x src",
        "grep -rn -2 x src",
        "grep -rn --context=2 x src",
        "grep -rn --after-context 2 x src",
        "grep -n -A3 x src/a-1-b.rs src/c.rs",
        "grep -nC2 x src/a-1-b.rs src/c.rs",
        "rg -n -C2 x src",
    ] {
        let argv: Vec<_> = command.split(' ').map(str::as_bytes).collect();
        let output =
            listing::dispatch_streams_argv(&argv, input.as_bytes(), b"", 0, false).unwrap();
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            grouped,
            "{command}"
        );
    }
}

#[test]
fn numbered_grep_with_context_keeps_lines_of_a_single_file() {
    let input = "8-a-9-b\n9-a-10-b\n10:a:11:b\n11-a:12:b\n--\n20-a-11-b\n21:a:11:b\n";
    let argv = [b"grep".as_slice(), b"-n", b"-C2", b"a", b"src/b.rs"];
    let output = listing::dispatch_streams_argv(&argv, input.as_bytes(), b"", 0, false).unwrap();
    assert_eq!(String::from_utf8(output.stdout).unwrap(), input);
}

#[test]
fn numbered_searches_keep_paths_that_could_hold_a_context_line_number() {
    let without_context = "run:1:x\nrun-2-out.log:1:x\nrun-3-out.log:1:x\nrun:4:x\n";
    let with_context = "t-10:30:15.log-1-y\nt-10:30:15.log-2-y\nt-10:30:15.log:3:x\n--\nt-10:31:00.log-7-y\nt-10:31:00.log:8:x\n";
    for input in [without_context, with_context] {
        for argv in [
            [b"grep".as_slice(), b"-rn", b"-C2", b"x"],
            [b"rg", b"-n", b"-C2", b"x"],
        ] {
            let output =
                listing::dispatch_streams_argv(&argv, input.as_bytes(), b"", 0, false).unwrap();
            assert_eq!(String::from_utf8(output.stdout).unwrap(), input);
        }
    }
}

#[test]
fn grep_does_not_read_line_numbers_from_match_text_in_ungrouped_results() {
    for (argv, input) in [
        (
            &[b"grep".as_slice(), b"event", b"a file", b"empty"][..],
            b"a file:1:event\na file:2:event\n".repeat(100),
        ),
        (
            &[b"grep", b"-n", b"event", b"a file", b"empty"],
            b"a file:ERROR:1:event\na file:ERROR:2:event\n".repeat(100),
        ),
    ] {
        let output = listing::dispatch_streams_argv(argv, &input, b"", 0, false).unwrap();
        assert_eq!(output.stdout, input);
    }
}

#[test]
fn numbered_grep_keeps_all_hits_when_omitting_some_would_save_nothing() {
    // At eleven short hits per file, the notice costs more than the last hit.
    let files: Vec<_> = (0..20).map(|i| format!("file{i:02}")).collect();
    let mut argv = vec![b"grep".as_slice(), b"--line-number", b"x"];
    argv.extend(files.iter().map(String::as_bytes));
    let input: String = files
        .iter()
        .flat_map(|path| (1..=11).map(move |line| format!("{path}:{line}:x\n")))
        .collect();
    let output = listing::dispatch_streams_argv(&argv, input.as_bytes(), b"", 0, false).unwrap();
    let expected: String = files
        .iter()
        .map(|path| {
            let hits: String = (1..=11).map(|line| format!(":{line}:x\n")).collect();
            format!("{path}{hits}")
        })
        .collect();
    assert_eq!(output.evidence, EvidenceClass::FactComplete);
    assert_eq!(output.stdout, expected.as_bytes());
}

#[test]
fn grep_keeps_every_line_of_a_moderate_multi_file_search() {
    let input = (0..14)
        .flat_map(|line| {
            [
                format!("/tmp/bench.old.txt:b{line} 1.{line}ms\n"),
                format!("/tmp/bench.final.txt:b{line} 0.{line}ms\n"),
            ]
        })
        .collect::<String>()
        .into_bytes();
    assert_eq!(input.iter().filter(|byte| **byte == b'\n').count(), 28);
    let output = listing::dispatch_streams_argv(
        &[
            b"grep",
            b"-E",
            b"b6|b16|b13",
            b"/tmp/bench.old.txt",
            b"/tmp/bench.final.txt",
        ],
        &input,
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(output.stdout, input);
    assert_eq!(output.evidence, EvidenceClass::ByteExact);
}

#[test]
fn ls_lists_every_name_of_small_directories_in_a_multi_directory_listing() {
    let names = |prefix: &str| {
        (0..9)
            .map(|index| format!("{prefix}_{index:05}.jpg"))
            .collect::<Vec<_>>()
    };
    let (first, second) = (names("f"), names("g"));
    let input = format!(
        "frames/10:\n{}\n\nframes/11:\n{}\n\nframes/12:\n",
        first.join("\n"),
        second.join("\n")
    );
    let output = listing::dispatch_streams_argv(
        &[b"ls", b"frames/10", b"frames/11"],
        input.as_bytes(),
        b"",
        0,
        false,
    )
    .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    for name in first.iter().chain(&second) {
        assert!(
            stdout.contains(name.as_str()),
            "{name} missing from {stdout}"
        );
    }
    assert!(!stdout.contains("omitted"), "{stdout}");
    assert!(stdout.ends_with("\nframes/12/ (empty)\n"), "{stdout}");
}

#[test]
fn ls_pipe_filter_matches_the_pinned_oracle() {
    let input = fixture("ls_la.txt");
    let expected = b"drwxr-xr-x@ nielskootstra staff 192 Apr 19 08:25 .\n\
        drwxr-xr-x@ ~ 416 Apr 19 08:19 ..\n\
        drwxr-xr-x@ ~ 704 Apr 19 08:21 filters\n\
        -rw-r--r--@ ~ 13205 Apr 19 08:25 main.zig\n\
        -rw-r--r--@ ~ 7517 Apr 18 17:04 pipeline.zig\n\
        -rw-r--r--@ ~ 5224 Apr 18 18:45 util.zig\n";

    assert!(listing::matches(&input));
    assert_eq!(
        listing::apply_matched(&input).unwrap(),
        FilterOutput::new(expected.to_vec(), EvidenceClass::PotentiallyLossy)
    );
}

#[test]
fn find_ls_pipe_filter_matches_the_pinned_oracle() {
    let input = fixture("find_ls.txt");
    let expected = concat!(
        "drwxr-xr-x user staff 64 Apr 23 12:34 ./src\n",
        "-rw-r--r-- ~ 421 Apr 23 12:34 ./src/main.zig\n",
        "-rw-r--r-- ~ 123 Apr 23 12:34 ./src/filter.zig\n",
        "-rw-r--r-- ~ 45 Apr 23 12:34 ./README.md\n",
        "drwxr-xr-x ~ 64 Apr 23 12:34 ./tests\n",
    );

    assert!(listing::matches(&input));
    assert_eq!(
        listing::apply_matched(&input).unwrap(),
        FilterOutput::new(
            expected.as_bytes().to_vec(),
            EvidenceClass::PotentiallyLossy
        )
    );
}

#[test]
fn rg_keeps_match_text_that_looks_like_a_numbered_path() {
    let matches = b"ERROR:1:event-n--\nERROR:2:event-n--\n";
    for argv in [
        &[b"rg".as_slice(), b"event", b"job.log"][..],
        &[b"rg", b"-iI", b"event"],
        &[b"rg", b"-n", b"--no-line-number", b"event", b"job.log"],
        &[b"rg", b"-nN", b"event", b"job.log"],
        &[b"rg", b"-e", b"-n", b"job.log"],
        &[b"rg", b"--", b"-n", b"job.log"],
        &[b"rg", b"-n", b"-e", b"--", b"-N", b"job.log"],
        // Context lines cannot be told apart with other separators.
        &[b"rg", b"-n", b"-C2", b"--no-context-separator", b"event"],
        &[b"rg", b"-n", b"-C2", b"--context-separator=", b"event"],
        &[
            b"rg",
            b"-n",
            b"-C2",
            b"--field-context-separator",
            b":",
            b"event",
        ],
    ] {
        let output = listing::dispatch_streams_argv(argv, matches, b"", 0, false).unwrap();
        assert_eq!(output.stdout, matches, "{argv:?}");
        assert_eq!(output.evidence, EvidenceClass::ByteExact);
    }
}

#[test]
fn rg_pattern_dispatch_elides_only_repeated_paths_losslessly() {
    let stdout = concat!(
        "src/main.rs:7:needle one\n",
        "src/main.rs:12:needle two\n",
        "--\n",
        "src/main.rs:21:needle three\n",
        "src/lib.rs:4:needle four\n",
        "src/lib.rs:9:needle five\n",
    );
    let expected = concat!(
        "src/main.rs:7:needle one\n",
        ":12:needle two\n",
        "--\n",
        ":21:needle three\n",
        "src/lib.rs:4:needle four\n",
        ":9:needle five\n",
    );

    assert_eq!(
        listing::dispatch_streams_argv(
            &[b"rg", b"-n", b"needle"],
            stdout.as_bytes(),
            b"warning \xff\n",
            0,
            false,
        )
        .unwrap(),
        tapas::filters::StreamFilterOutput::new(
            expected.as_bytes().to_vec(),
            b"warning \xff\n".to_vec(),
            EvidenceClass::FactComplete,
        )
    );
}

#[test]
fn rg_machine_file_modes_are_byte_exact() {
    let input = fixture("rg_files.txt");
    for flag in [
        b"--files".as_slice(),
        b"-l".as_slice(),
        b"--files-with-matches".as_slice(),
    ] {
        assert_eq!(
            listing::dispatch_streams_argv(&[b"rg", flag], &input, b"", 0, false).unwrap(),
            tapas::filters::StreamFilterOutput::new(
                input.clone(),
                Vec::new(),
                EvidenceClass::ByteExact,
            ),
            "flag {flag:?}",
        );
    }
}

#[test]
fn find_plain_dispatch_preserves_group_boundaries() {
    let input = fixture("find_plain_many.txt");
    let expected = concat!(
        "README.md\n",
        "build.zig\n",
        "scripts/audit-fixtures.py\n",
        "src/core/ (12 entries: analyzer.zig, cache.zig, config.zig, diagnostics.zig, error.zig, format.zig, main.zig, parser.zig, scanner.zig, token.zig, types.zig, vm.zig)\n",
        "src/filters/ (12 entries: build_output.zig, cargo_test.zig, find_compact.zig, git_diff.zig, git_log.zig, git_show.zig, json_compact.zig, ls_compact.zig, rg.zig, status_compact.zig, tree.zig, validator.zig)\n",
        "tests/fixtures/ (12 entries: build_output.txt, cargo_test_failing.txt, find_plain_many.txt, git_blame_simple.txt, git_diff_simple.txt, git_log_linear.txt, git_log_stat.txt, git_show_stat.txt, pytest_failing.txt, rg_files.txt, status_dirty.txt, tree_large.txt)\n",
    );

    assert_eq!(
        listing::dispatch_streams_argv(&[b"find", b"."], &input, b"", 0, false).unwrap(),
        tapas::filters::StreamFilterOutput::new(
            expected.as_bytes().to_vec(),
            Vec::new(),
            EvidenceClass::PotentiallyLossy,
        )
    );

    let expected_files = expected.replace(" entries:", " files:");
    assert_eq!(
        listing::dispatch_streams_argv(&[b"find", b".", b"-type", b"f"], &input, b"", 0, false,)
            .unwrap()
            .stdout,
        expected_files.as_bytes(),
    );
}

#[test]
fn find_plain_four_entry_group_exposes_every_boundary_byte() {
    let input = b"dir/a\ndir/b\ndir/c\ndir/\xff\n";
    let expected = b"dir/ (4 entries: a, b, c, \xff)\n";

    assert_eq!(
        listing::dispatch_streams_argv(&[b"find", b"."], input, b"", 0, false)
            .unwrap()
            .stdout,
        expected,
    );
}

#[test]
fn tree_dispatch_matches_the_pinned_compact_oracle() {
    let input = fixture("tree_src.txt");
    let expected = concat!(
        "src/\n",
        "  filters/ (19 files: detect.zig, git_add.zig, git_blame.zig, git_branch.zig, git_checkout.zig, git_commit.zig, git_diff.zig, git_fetch.zig, git_log.zig, git_merge.zig, git_pull.zig, git_push.zig, git_rebase.zig, git_show.zig, git_stash.zig, git_status.zig, rg.zig, sigil_rle.zig, validator.zig)\n",
        "  main.zig\n",
        "  pipeline.zig\n",
        "  util.zig\n",
        "2 directories, 22 files\n",
    );

    assert_eq!(
        listing::dispatch_streams_argv(&[b"tree"], &input, b"", 0, false).unwrap(),
        tapas::filters::StreamFilterOutput::new(
            expected.as_bytes().to_vec(),
            Vec::new(),
            EvidenceClass::PotentiallyLossy,
        )
    );
}

#[test]
fn tree_dispatch_preserves_multiple_roots() {
    for (first, second, input, expected) in [
        (
            "src",
            "empty",
            "src\n└── api\n    └── v1\n        ├── a\n        ├── b\n        ├── c\n        └── keys\n            ├── d\n            └── e\nempty\n\n4 directories, 5 files\n",
            "src/\n  api/\n    v1/\n      a\n      b\n      c\n      keys/\n        d\n        e\nempty/\n4 directories, 5 files\n",
        ),
        (
            "first",
            "second",
            "first\n└── a\nsecond\n└── b\n\n2 directories, 2 files\n",
            "first/\n  a\nsecond/\n  b\n2 directories, 2 files\n",
        ),
        (
            "empty",
            "second",
            "empty\nsecond\n└── b\n\n2 directories, 1 file\n",
            "empty/\nsecond/\n  b\n2 directories, 1 file\n",
        ),
        (
            "/work/first",
            "/work/second",
            "/work/first\n└── a\n/work/second\n└── b\n\n2 directories, 2 files\n",
            "/work/first/\n  a\n/work/second/\n  b\n2 directories, 2 files\n",
        ),
    ] {
        assert_eq!(
            listing::dispatch_streams_argv(
                &[b"tree", first.as_bytes(), second.as_bytes()],
                input.as_bytes(),
                b"",
                0,
                false,
            )
            .unwrap(),
            tapas::filters::StreamFilterOutput::new(
                expected.as_bytes().to_vec(),
                Vec::new(),
                EvidenceClass::PotentiallyLossy,
            )
        );
    }
}

#[test]
fn ls_column_dispatch_matches_the_pinned_fixture_output() {
    let input = fixture("ls_columns.txt");
    let expected = concat!(
        "filter_catalog.zig\n",
        "filters\n",
        "history.zig\n",
        "main.zig\n",
        "pipe_filters.zig\n",
        "pipeline.zig\n",
        "setup.zig\n",
        "setup_hooks.zig\n",
        "setup_io.zig\n",
        "setup_json.zig\n",
        "signals.zig\n",
        "stats.zig\n",
        "tee.zig\n",
        "util.zig\n",
        "wrapper.zig\n",
        "wrapper_git.zig\n",
        "wrapper_io.zig\n",
        "wrapper_util.zig\n",
    );

    assert_eq!(
        listing::dispatch_streams_argv(&[b"ls", b"-C"], &input, b"", 0, false).unwrap(),
        tapas::filters::StreamFilterOutput::new(
            expected.as_bytes().to_vec(),
            Vec::new(),
            EvidenceClass::PotentiallyLossy,
        )
    );
}

#[test]
fn ls_block_modes_match_the_pinned_fixture_outputs() {
    let multi = fixture("ls_multi_dir.txt");
    let expected_multi = concat!(
        "docs/ (7 entries: audits, brainstorms, drafts, plans, releases, remediation-plan.md, solutions)\n",
        "src/ (18 entries: filter_catalog.zig, filters, history.zig, main.zig, pipe_filters.zig, ",
        "pipeline.zig, setup_hooks.zig, setup_io.zig, setup_json.zig, setup.zig, signals.zig, ",
        "stats.zig, tee.zig, util.zig, wrapper_git.zig, wrapper_io.zig, wrapper_util.zig, wrapper.zig)\n",
    );
    assert_eq!(
        listing::dispatch_streams_argv(&[b"ls", b"docs", b"src"], &multi, b"", 0, false)
            .unwrap()
            .stdout,
        expected_multi.as_bytes(),
    );

    let recursive = fixture("ls_recursive.txt");
    let expected_recursive = concat!(
        "filter_catalog.zig\nfilters\nhistory.zig\nmain.zig\npipe_filters.zig\n",
        "pipeline.zig\nsetup_hooks.zig\nsetup_io.zig\nsetup_json.zig\nsetup.zig\n",
        "signals.zig\nstats.zig\ntee.zig\nutil.zig\nwrapper_git.zig\nwrapper_io.zig\n",
        "wrapper_util.zig\nwrapper.zig\n",
        "src/filters/ (57 entries: ansi.zig, build_compact.zig, build_output.zig, cargo_test.zig, cat_compact.zig, ",
        "columnar.zig, curl_compact.zig, detect.zig, docker_compact.zig, docker_logs.zig, ",
        "dotnet_compact.zig, du_compact.zig, env_compact.zig, find_compact.zig, generic_compact.zig, ",
        "gh_compact.zig, git_add.zig, git_blame.zig, git_branch.zig, git_checkout.zig, ",
        "git_commit.zig, git_diff.zig, git_fetch.zig, git_log.zig, git_merge.zig, ",
        "git_pull.zig, git_push.zig, git_rebase.zig, git_reflog.zig, git_show.zig, ",
        "git_stash.zig, git_status.zig, go_test.zig, gradle_compact.zig, jest.zig, ",
        "json_compact.zig, kubectl_compact.zig, lint_compact.zig, ls_compact.zig, maven_compact.zig, ",
        "mypy_compact.zig, npm_install.zig, package_tree.zig, pip_compact.zig, plan_compact.zig, ",
        "precommit_compact.zig, prettier_compact.zig, pytest.zig, rg.zig, ruff_compact.zig; 7 omitted; --raw for all)\n",
    );
    assert_eq!(
        listing::dispatch_streams_argv(&[b"ls", b"-R", b"src"], &recursive, b"", 0, false)
            .unwrap()
            .stdout,
        expected_recursive.as_bytes(),
    );
}

#[test]
fn du_all_keeps_exact_sizes_and_shortens_only_consecutive_directories() {
    let input =
        b"12345\troot/a\n  0B\troot/b  c\n234K\troot/sub/d\n5.1M\troot/sub/e\n456K\troot/f\n";
    let output = listing::dispatch_streams_argv(&[b"du", b"-ah"], input, b"", 0, false).unwrap();
    assert_eq!(
        output.stdout,
        b"12345\troot/a\n  0B\t:b  c\n234K\troot/sub/d\n5.1M\t:e\n456K\troot/f\n"
    );
    assert_eq!(output.evidence, EvidenceClass::FactComplete);

    let input = b"12345\troot/a\n12346\troot/b\n";
    for args in [
        &[b"du".as_slice(), b"-a"][..],
        &[b"du", b"--all"],
        &[b"du", b"-ka", b"--", b"-s"],
    ] {
        let output = listing::dispatch_streams_argv(args, input, b"", 0, false).unwrap();
        assert_eq!(output.stdout, b"12345\troot/a\n12346\t:b\n");
    }

    // A literal continuation marker makes the entire listing ambiguous.
    let ambiguous = b"12345\troot/a\n12346\troot/b\n12347\t:actual\n";
    let output = listing::dispatch_streams_argv(&[b"du", b"-a"], ambiguous, b"", 0, false).unwrap();
    assert_eq!(output.stdout, ambiguous);
    assert_eq!(output.evidence, EvidenceClass::ByteExact);
}

#[test]
fn du_preserves_native_block_counts_without_guessing_the_block_size() {
    let input = b"2048\ta\n2048\tb\n2048\tc\n2048\td\n2048\te\n2048\tf\n2048\tg\n2048\th\n2048\ti\n2048\tj\n1024\tk\n4096\tl\n";
    let output = listing::dispatch_streams_argv(&[b"du", b"-s"], input, b"", 0, false).unwrap();
    assert_eq!(
        output.stdout,
        b"4096\tl\n2048\ta\n2048\tb\n2048\tc\n2048\td\n2048\te\n2048\tf\n2048\tg\n2048\th\n2048\ti\n+2 more: 3072 (--raw for all)\n"
    );
}

#[test]
fn du_summary_keeps_earlier_ties_and_counts_displaced_rows_once() {
    let input = b"2K\ta\n2K\tb\n2K\tc\n2K\td\n2K\te\n2K\tf\n2K\tg\n2K\th\n2K\ti\n2K\tj\n1K\tk\n9K\tl\n2K\tm\n";
    let output = listing::dispatch_streams_argv(&[b"du", b"-sh"], input, b"", 0, false).unwrap();
    assert_eq!(
        output.stdout,
        b"9K\tl\n2K\ta\n2K\tb\n2K\tc\n2K\td\n2K\te\n2K\tf\n2K\tg\n2K\th\n2K\ti\n+3 more: 5.0K (--raw for all)\n"
    );
}

#[test]
fn du_dispatch_only_sorts_summarized_output() {
    let input = b"1.2G\t./vendor\n234M\t./build\n17K\t./src\n5G\t./huge\n";
    let expected_in_order = b"1.2G\t./vendor\n234M\t./build\n17K\t./src\n5G\t./huge\n";
    let expected_sorted = b"5G\t./huge\n1.2G\t./vendor\n234M\t./build\n17K\t./src\n";

    assert_eq!(
        listing::dispatch_streams_argv(&[b"du", b"-h"], input, b"", 0, false)
            .unwrap()
            .stdout,
        expected_in_order,
    );
    assert_eq!(
        listing::dispatch_streams_argv(&[b"du", b"-sh"], input, b"", 0, false)
            .unwrap()
            .stdout,
        expected_sorted,
    );
}

#[test]
fn wc_dispatch_collapses_padding_and_preserves_diagnostics() {
    assert_eq!(
        listing::dispatch_streams_argv(
            &[b"wc", b"-l", b"file.txt"],
            b"      12      34     567 file.txt\n",
            b"wc: bad \xff path\n",
            1,
            false,
        )
        .unwrap(),
        tapas::filters::StreamFilterOutput::new(
            b"12 34 567 file.txt\n".to_vec(),
            b"wc: bad \xff path\n".to_vec(),
            EvidenceClass::FactComplete,
        )
    );
}

#[test]
fn env_dispatch_masks_secrets_and_only_filters_listing_forms() {
    let stdout = b"HOME=/tmp/example\nAPI_TOKEN=secret-value\nEMPTY_TOKEN=\nNORMAL=bad-\xff-byte\n";
    let expected =
        b"HOME=/tmp/example\nAPI_TOKEN=se****ue\nEMPTY_TOKEN=****\nNORMAL=bad-\xff-byte\n";
    assert_eq!(
        listing::dispatch_streams_argv(&[b"env"], stdout, b"env: warning\n", 0, false).unwrap(),
        tapas::filters::StreamFilterOutput::new(
            expected.to_vec(),
            b"env: warning\n".to_vec(),
            EvidenceClass::PotentiallyLossy,
        )
    );

    assert_eq!(
        listing::dispatch_streams_argv(&[b"env", b"FOO=bar", b"command"], stdout, b"", 0, false,)
            .unwrap()
            .evidence,
        EvidenceClass::ByteExact,
    );
}

#[test]
fn env_shortens_only_the_color_table() {
    let path = format!("PATH={}/usr/bin\n", "/opt/tool/bin:".repeat(20));
    let stdout = format!("{path}LS_COLORS={}\n", "*.tar=01;31:".repeat(20));
    let output =
        listing::dispatch_streams_argv(&[b"env"], stdout.as_bytes(), b"", 0, false).unwrap();
    let colors = &"*.tar=01;31:".repeat(5)[..50];
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("{path}LS_COLORS={colors}...\n")
    );
}

#[test]
fn env_masks_multiline_secret_values() {
    let stdout = concat!(
        "PRIVATE_KEY=-----BEGIN PRIVATE KEY-----\n",
        "SYNTHETIC_SECRET_BODY\n",
        "-----END PRIVATE KEY-----\n",
        "NORMAL=visible\n",
    );

    let output =
        listing::dispatch_streams_argv(&[b"env"], stdout.as_bytes(), b"", 0, false).unwrap();

    assert!(
        !output
            .stdout
            .windows(b"SYNTHETIC_SECRET_BODY".len())
            .any(|window| window == b"SYNTHETIC_SECRET_BODY"),
        "{:?}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(
        !output
            .stdout
            .windows(b"END PRIVATE KEY".len())
            .any(|window| window == b"END PRIVATE KEY"),
        "{:?}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(
        output
            .stdout
            .windows(b"NORMAL=visible".len())
            .any(|window| window == b"NORMAL=visible"),
        "{:?}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn lossless_exact_modes_unknown_shapes_and_parser_failures_are_byte_exact() {
    type BypassCase<'a> = (&'a [&'a [u8]], &'a [u8], bool);

    let rg = fixture("rg_files.txt");
    let tree = fixture("tree_src.txt");
    let find_ls = fixture("find_ls.txt");
    let ls = fixture("ls_la.txt");
    let du = fixture("du_sh.txt");
    let stderr = b"diagnostic \xff\n";
    let cases: &[BypassCase<'_>] = &[
        (&[b"rg", b"--json"], &rg, false),
        (&[b"find", b".", b"-ls"], &find_ls, false),
        (&[b"tree", b"-J"], &tree, false),
        (&[b"ls", b"-l"], &ls, false),
        (&[b"du", b"--help"], &du, false),
        (&[b"wc", b"--version"], b"      42 file\n", false),
        (&[b"env", b"--help"], b"API_TOKEN=secret\n", false),
        (&[b"tree"], &tree, true),
        (&[b"unknown"], b"raw \xfe\n", false),
        (
            &[b"ls"],
            b"total 8\ndrwxr-xr-x - user 22 Apr 14:30 src\n",
            false,
        ),
        (&[b"du"], b"17K\t./src\nmalformed\n", false),
        (&[b"find", b"."], b" good\n", false),
    ];

    for &(argv, stdout, lossless) in cases {
        assert_eq!(
            listing::dispatch_streams_argv(argv, stdout, stderr, 1, lossless).unwrap(),
            tapas::filters::StreamFilterOutput::new(
                stdout.to_vec(),
                stderr.to_vec(),
                EvidenceClass::ByteExact,
            ),
            "argv {argv:?}",
        );
    }

    assert_eq!(
        listing::dispatch_streams_argv(&[], b"", b"", 0, false),
        Err(tapas::filters::FilterError::InvalidInput),
    );
    assert_eq!(
        listing::apply_matched(b"unrelated \xff bytes\n"),
        Err(tapas::filters::FilterError::InvalidInput),
    );
}

#[test]
fn direct_diff_compacts_recognized_normal_and_unified_human_shapes() {
    let normal = b"1c1\n< old value\n---\n> new value\n";
    assert_eq!(
        listing::dispatch_streams_argv(
            &[b"/usr/bin/diff", b"old.txt", b"new.txt"],
            normal,
            b"locale notice\n",
            1,
            false,
        )
        .unwrap(),
        tapas::filters::StreamFilterOutput::new(
            b"@1c1\n-old value\n+new value\n".to_vec(),
            b"locale notice\n".to_vec(),
            EvidenceClass::FactComplete,
        ),
    );

    let unified = b"--- old.txt\t2026-08-13 10:00:00\n+++ new.txt\t2026-08-13 10:01:00\n@@ -1,2 +1,2 @@\n same\n-old\n+new\n";
    assert_eq!(
        listing::dispatch_streams_argv(
            &[b"diff", b"old.txt", b"new.txt"],
            unified,
            b"",
            1,
            false,
        )
        .unwrap(),
        tapas::filters::StreamFilterOutput::new(
            b"--- old.txt\t2026-08-13 10:00:00\n+++ new.txt\t2026-08-13 10:01:00\n@1,2|1,2\n same\n-old\n+new\n".to_vec(),
            Vec::new(),
            EvidenceClass::FactComplete,
        ),
    );
}

#[test]
fn direct_diff_owns_unknown_exact_non_utf8_and_failed_shapes_as_passthrough() {
    let stderr = b"diff diagnostic \xff\n";
    let cases: &[RouteCase<'_>] = &[
        (&[b"diff", b"a", b"b"], b"1c1\nmalformed\n", 1, false),
        (
            &[b"diff", b"a", b"b"],
            b"Binary files a and b differ\n",
            1,
            false,
        ),
        (&[b"diff", b"a", b"b"], b"1c1\n< \xff\n---\n> x\n", 1, false),
        (
            &[b"diff", b"--unified", b"a", b"b"],
            b"--- a\n+++ b\n",
            1,
            false,
        ),
        (&[b"diff", b"a", b"b"], b"diff: trouble\n", 2, false),
        (&[b"diff", b"a", b"b"], b"1a2\n> x\n", 1, true),
    ];
    for &(argv, stdout, exit_code, lossless) in cases {
        assert_eq!(
            listing::dispatch_streams_argv(argv, stdout, stderr, exit_code, lossless).unwrap(),
            tapas::filters::StreamFilterOutput::passthrough(stdout, stderr),
            "argv {argv:?}",
        );
    }
}

#[test]
fn direct_head_and_tail_pass_file_text_through_byte_exact() {
    let input = b"one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\n";
    for command in [b"head".as_slice(), b"tail"] {
        assert_eq!(
            listing::dispatch_streams_argv(
                &[command, b"notes.txt"],
                input,
                b"read warning\n",
                0,
                false,
            )
            .unwrap(),
            tapas::filters::StreamFilterOutput::passthrough(input, b"read warning\n"),
            "command {command:?}",
        );
    }
}

#[test]
fn direct_head_and_tail_own_flags_unknown_binary_non_utf8_and_failures_as_passthrough() {
    let text = b"one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\n";
    let stderr = b"diagnostic \xff\n";
    let cases: &[RouteCase<'_>] = &[
        (&[b"head", b"-n", b"5", b"file"], text, 0, false),
        (&[b"tail", b"-n5", b"file"], text, 0, false),
        (&[b"head"], text, 0, false),
        (&[b"tail", b"a", b"b"], text, 0, false),
        (&[b"head", b"file"], b"short text\n", 0, false),
        (&[b"tail", b"file"], b"one\n\xff\n", 0, false),
        (&[b"head", b"file"], b"one\0two\n", 0, false),
        (&[b"tail", b"file"], text, 1, false),
        (&[b"head", b"file"], text, 0, true),
    ];
    for &(argv, stdout, exit_code, lossless) in cases {
        assert_eq!(
            listing::dispatch_streams_argv(argv, stdout, stderr, exit_code, lossless).unwrap(),
            tapas::filters::StreamFilterOutput::passthrough(stdout, stderr),
            "argv {argv:?}",
        );
    }
}

#[test]
fn find_plain_distinguishes_current_directory_from_root() {
    let input = b"/c\nb\n/a\n./a\n/b\nc\n";
    assert_eq!(
        listing::dispatch_streams_argv(&[b"find", b"."], input, b"", 0, false)
            .unwrap()
            .stdout,
        b"./ (3 entries: a, b, c)\n/ (3 entries: a, b, c)\n",
    );
}
