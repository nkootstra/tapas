use tapas::filters::{EvidenceClass, StreamFilterOutput, git};
mod common;
use common::fixture;

type RouteCase<'a> = (&'a [&'a [u8]], &'a [u8], i32, bool);

#[test]
fn diff_pipe_filter_matches_the_pinned_oracle() {
    let input = fixture("git_diff_simple.txt");

    assert!(git::matches(&input));
    assert_eq!(
        git::apply_matched(&input).unwrap(),
        tapas::filters::FilterOutput::new(
            b"d simple.txt\n@1|1,3\n line one\n+line two\n+line three\n".to_vec(),
            EvidenceClass::FactComplete,
        )
    );
}

#[test]
fn diff_pipe_matcher_finds_a_diff_after_a_preamble() {
    let input = b"preamble\ndiff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-old\n+new\n";

    assert!(git::matches(input));
    assert_eq!(
        git::apply_matched(input).unwrap(),
        tapas::filters::FilterOutput::new(
            b"preamble\nd a.txt\n@1|1\n-old\n+new\n".to_vec(),
            EvidenceClass::FactComplete,
        )
    );
}

#[test]
fn diff_keeps_hunk_lines_that_resemble_file_metadata() {
    let input = b"diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1 +1 @@\n--- a/old\n+++ b/new\n";

    assert!(git::matches(input));
    assert_eq!(
        git::apply_matched(input).unwrap(),
        tapas::filters::FilterOutput::new(
            b"d f\n@1|1\n--- a/old\n+++ b/new\n".to_vec(),
            EvidenceClass::FactComplete,
        )
    );
}

#[test]
fn incomplete_hunks_keep_the_entire_piped_patch() {
    let file = "diff --git a/f b/f\n--- a/f\n+++ b/f\n";
    let commit = "commit 0123456789abcdef0123456789abcdef01234567\n\n    update\n\n";
    for body in [
        "@@ -1 +1 @@\n-old\n",
        "@@ -1 +1 @@\n-old\n+ne",
        "@@ -1 +1 @@\n-old\n+new\n+extra\n",
        "@@ -1,2 +1 @@\n context\n",
        "@@ -1 +1 @@\n-old\n@@ -4 +4 @@\n same\n",
        "@@ -1 +1 @@\n-old\ndiff --git a/g b/g\n",
        "@@ -1 +1 @@\n-old\n\\ No newline at end of file\n",
    ] {
        for prefix in ["", commit] {
            let input = format!("{prefix}{file}{body}");
            let output = git::apply_matched(input.as_bytes()).unwrap();
            assert_eq!(output.evidence, EvidenceClass::ByteExact, "{input}");
            assert_eq!(output.bytes, input.as_bytes());
        }
    }
}

#[test]
fn diff_preserves_unrecognized_file_boundaries_after_a_hunk() {
    let patch = b"diff --git f f\n@@ -1 +1 @@\n-old\n+new\n\
        diff --git g g\nnew file mode 100644\n--- /dev/null\n+++ g\n@@ -0,0 +1 @@\n+added\n";
    let output =
        git::dispatch_argv(&[b"git", b"diff", b"--no-prefix"], patch, b"", 0, false).unwrap();
    assert_eq!(output.bytes, patch);
    assert_eq!(output.evidence, EvidenceClass::ByteExact);
}

#[test]
fn diff_keeps_changed_lines_across_multiple_hunks_and_files() {
    let input = concat!(
        "diff --git a/f b/f\n",
        "index 1111111..2222222 100644\n",
        "--- a/f\n",
        "+++ b/f\n",
        "@@ -1 +1 @@\n",
        "--- a/old\n",
        "+++ b/new\n",
        "@@ -5 +5,2 @@\n",
        " context\n",
        "++ b/added\n",
        "diff --git a/g b/g\n",
        "--- a/g\n",
        "+++ b/g\n",
        "@@ -1 +1 @@\n",
        "--- a/other\n",
        "+++ b/other\n",
        "@@ -6,0 +7 @@\n",
        "+last line\n",
        "\\ No newline at end of file\n",
    )
    .as_bytes();

    assert!(git::matches(input));
    assert_eq!(
        git::apply_matched(input).unwrap(),
        tapas::filters::FilterOutput::new(
            concat!(
                "d f\n",
                "@1|1\n",
                "--- a/old\n",
                "+++ b/new\n",
                "@5|5,2\n",
                " context\n",
                "++ b/added\n",
                "d g\n",
                "@1|1\n",
                "--- a/other\n",
                "+++ b/other\n",
                "@6,0|7\n",
                "+last line\n",
                "\\ No newline at end of file\n",
            )
            .as_bytes()
            .to_vec(),
            EvidenceClass::FactComplete,
        )
    );
}

#[test]
fn combined_diffs_keep_all_parents_and_the_merge_resolution() {
    let commit = "commit 0123456789abcdef0123456789abcdef01234567\nMerge: abcdef0 1234567\n\n    resolve\n\n";
    for marker in ["diff --cc", "diff --combined"] {
        let patch = format!(
            "{marker} file\nindex abc,def..123\n--- a/file\n+++ b/file\n\
             @@@ -1,1 -1,1 +1,1 @@@\n- left\n -right\n++resolution\n"
        );
        let show = format!("{commit}{patch}");
        for (argv, input) in [
            (&[b"git".as_slice(), b"show"][..], show.as_bytes()),
            (
                &[b"git", b"log", b"--diff-merges=combined"],
                show.as_bytes(),
            ),
            (&[b"git", b"diff"], patch.as_bytes()),
        ] {
            let output = git::dispatch_argv(argv, input, b"", 0, false).unwrap();
            assert_eq!(output.bytes, input, "{argv:?}");
            assert_eq!(output.evidence, EvidenceClass::ByteExact);
        }
        assert_eq!(
            git::apply_matched(patch.as_bytes()).unwrap().bytes,
            patch.as_bytes()
        );
    }
}

#[test]
fn diff_checks_rename_and_copy_paths_before_removing_metadata() {
    for (operation, from, to) in [
        ("rename", "a/f", "b/f"),
        ("rename", "f", "b/f"),
        ("copy", "a/f", "f"),
    ] {
        let patch = format!(
            "diff --git a/f b/f\nsimilarity index 100%\n{operation} from {from}\n{operation} to {to}\n"
        );
        let output = git::apply_matched(patch.as_bytes()).unwrap();
        assert_eq!(output.bytes, patch.as_bytes());
        assert_eq!(output.evidence, EvidenceClass::ByteExact);
    }
    let rename = b"diff --git a/a/f b/b/f\nsimilarity index 100%\nrename from a/f\nrename to b/f\n";
    assert_eq!(git::apply_matched(rename).unwrap().bytes, b"d a/f -> b/f\n");
}

#[test]
fn show_preserves_patches_without_standard_file_prefixes() {
    for paths in [
        "f f",
        "a/f a/f",
        "old/f new/f",
        "a/f new/f",
        "a/x b/y a/x b/y",
    ] {
        let input = format!(
            "commit 0123456789abcdef0123456789abcdef01234567\n\n    update\n\n\
             diff --git {paths}\n@@ -1 +1 @@\n-old\n+new\n"
        );
        // Prefixes can come from Git configuration, outside argv.
        let output =
            git::dispatch_argv(&[b"git", b"show"], input.as_bytes(), b"", 0, false).unwrap();
        assert_eq!(output.bytes, input.as_bytes(), "{paths}");
        assert_eq!(output.evidence, EvidenceClass::ByteExact);
    }
}

#[test]
fn argv_show_keeps_hunk_lines_that_resemble_file_headers() {
    let input = concat!(
        "commit 1234567890abcdef1234567890abcdef12345678\n",
        "    subject\n",
        "\n",
        "diff --git a/f b/f\n",
        "--- a/f\n",
        "+++ b/f\n",
        "@@ -1 +1 @@\n",
        "--- a/old\n",
        "+++ b/new\n",
    );

    assert_eq!(
        git::dispatch_argv(&[b"git", b"show"], input.as_bytes(), b"", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(
            b"1234567 subject\n\nd f\n@1|1\n--- a/old\n+++ b/new\n".to_vec(),
            EvidenceClass::PotentiallyLossy,
        )
    );
}

#[test]
fn status_pipe_filter_matches_the_pinned_oracle() {
    let input = fixture("git_status_dirty.txt");

    assert!(git::matches(&input));
    assert_eq!(
        git::apply_matched(&input).unwrap(),
        tapas::filters::FilterOutput::new(
            b"# main =origin/main\nM src/main.zig\nM src/pipeline.zig\n? src/filters/git_status.zig\n? tests/fixtures/git_status_dirty.txt\n".to_vec(),
            EvidenceClass::FactComplete,
        )
    );
}

#[test]
fn log_pipe_filter_matches_the_pinned_oracle() {
    let input = fixture("git_log_linear.txt");

    assert!(git::matches(&input));
    assert_eq!(
        git::apply_matched(&input).unwrap(),
        tapas::filters::FilterOutput::new(
            b"by Alice Anderson, Apr 18 2026\nf0ad49e fix: third line\nf666a84 feat: extend a.txt\n  This body explains why we added a second line.\n  It spans multiple lines and contains punctuation.\n95cbeda feat: add a.txt with one line\n".to_vec(),
            EvidenceClass::PotentiallyLossy,
        )
    );
}

#[test]
fn piped_history_preserves_incomplete_records_and_unparsed_details() {
    let commit = "commit 0123456789abcdef0123456789abcdef01234567\n";
    let log = format!("{commit}\n    first\n");
    let patch = "diff --git a/f b/f\n@@ -1 +1 @@\n-old\n+new\n";
    for input in [
        format!("{} (HEAD -> main)\n\n    first\n", commit.trim_end()),
        format!("{log}\n{commit}"),
        format!("{log}\n{commit}Author: A\n"),
        format!("{log}\n{commit}\n    cut off"),
        format!("{commit}Bad signature\nAuthor: A\n\n    first\n"),
        format!("{log}\nNotes:\n    keep this note\n\n{patch}"),
        format!("{log}\n file | 1 +\n"),
        format!("{log}\n{patch}\n{commit}\n    second\n"),
    ] {
        let output = git::apply_matched(input.as_bytes()).unwrap();
        assert_eq!(output.evidence, EvidenceClass::ByteExact, "{input}");
        assert_eq!(output.bytes, input.as_bytes());
    }
}

#[test]
fn show_wins_before_log_and_matches_the_pinned_oracle() {
    let input = fixture("git_show_body.txt");

    assert_eq!(
        git::apply_matched(&input).unwrap(),
        tapas::filters::FilterOutput::new(
            b"f666a84 feat: extend a.txt\nby Alice Anderson <alice@example.com> Sat Apr 18 09:31:49 2026 +0200\n  This body explains why we added a second line.\n  It spans multiple lines and contains punctuation.\n\nd a.txt\n@1|1,2\n line1\n+line2\n".to_vec(),
            EvidenceClass::PotentiallyLossy,
        )
    );
}

#[test]
fn branch_pipe_filter_matches_the_pinned_oracle() {
    let input = fixture("git_branch_list.txt");

    assert_eq!(
        git::apply_matched(&input).unwrap(),
        tapas::filters::FilterOutput::new(
            b" feature-x\n feature-y\n* main\n".to_vec(),
            EvidenceClass::FactComplete,
        )
    );
}

#[test]
fn reflog_pipe_filter_matches_the_pinned_oracle() {
    let input = fixture("git_reflog.txt");
    let expected = b"1a1f2f7 @0 checkout: moving from main to main\n\
~ @1 pull --ff-only origin main: Fast-forward\n\
1edb490 @2 checkout: moving from harden-workflow-actions to main\n\
a8b4598 @3 commit: ci: pin actions to commit SHAs and harden tag-derived version interpolation\n\
1edb490 @4 checkout: moving from main to harden-workflow-actions\n\
~ @5 pull --ff-only origin main: Fast-forward\n\
78a9d9e @6 checkout: moving from feat/generic-output-optimization to main\n\
474d0d9 @7 commit: fix: preserve actionable gh output\n\
9ce95e8 @8 commit: docs: document generic table fallback\n\
5a7170a @9 commit: feat: optimize generic table output\n\
78a9d9e @10 checkout: moving from main to feat/generic-output-optimization\n\
~ @11 commit: chore: release v1.2.5\n";

    assert_eq!(
        git::apply_matched(&input).unwrap(),
        tapas::filters::FilterOutput::new(expected.to_vec(), EvidenceClass::FactComplete)
    );
}

#[test]
fn commit_pipe_filter_matches_the_pinned_oracle() {
    let input = fixture("git_commit_simple.txt");

    assert_eq!(
        git::apply_matched(&input).unwrap(),
        tapas::filters::FilterOutput::new(
            b"c 6b68b6d main (root-commit) feat: add a.txt\n+1/-0 files=1\n+ a.txt\n".to_vec(),
            EvidenceClass::FactComplete,
        )
    );
}

#[test]
fn merge_pipe_filter_matches_the_pinned_oracle() {
    let input = fixture("git_merge_ff.txt");

    assert_eq!(
        git::apply_matched(&input).unwrap(),
        tapas::filters::FilterOutput::new(
            b"@ ff 81a7b77..af90dc8\nfx.txt |1\n+1/-0 files=1\n+ fx.txt\n".to_vec(),
            EvidenceClass::FactComplete,
        )
    );
}

#[test]
fn commit_keeps_entries_beyond_the_previous_line_limit() {
    let mut input = b"[main abcdef0] subject\n".to_vec();
    for index in 0..4100 {
        input.extend_from_slice(format!(" create mode 100644 f{index:04}\n").as_bytes());
    }
    input.extend_from_slice(b" create mode 100644 last-important-file\n");

    let output = git::dispatch_argv(&[b"git", b"commit"], &input, b"", 0, false).unwrap();

    assert!(
        output
            .bytes
            .windows(b"last-important-file".len())
            .any(|window| window == b"last-important-file"),
        "the last entry was truncated"
    );
}

#[test]
fn merge_keeps_entries_beyond_the_previous_line_limit() {
    let mut input = b"Updating 1111111..2222222\nFast-forward\n".to_vec();
    for index in 0..4100 {
        input.extend_from_slice(format!(" create mode 100644 f{index:04}\n").as_bytes());
    }
    input.extend_from_slice(b" create mode 100644 last-important-file\n");

    let output = git::dispatch_argv(&[b"git", b"merge"], &input, b"", 0, false).unwrap();

    assert!(
        output
            .bytes
            .windows(b"last-important-file".len())
            .any(|window| window == b"last-important-file"),
        "the last entry was truncated"
    );
}

#[test]
fn blame_pipe_filter_matches_the_pinned_oracle() {
    let input = fixture("git_blame_simple.txt");
    // Each commit's header once, then every numbered line.
    let expected = concat!(
        "^17d6c4f (Alice Anderson 2026-01-01 00:00:01 +0000)\n",
        "1) fn init() {\n",
        "2)     // initialise the module\n",
        "3)     setup_defaults();\n",
        "6ac6cdd7 (Alice Anderson 2026-01-01 00:00:02 +0000)\n",
        "4)     configure_logging();\n",
        "5)     configure_metrics();\n",
        "6)     bind_signals();\n",
        "9e6e8fec (Alice Anderson 2026-01-01 00:00:03 +0000)\n",
        "7)     start_event_loop();\n",
        "8)     drain_queue();\n",
        "9)     flush_buffers();\n",
        "f34c3be0 (Alice Anderson 2026-01-01 00:00:04 +0000)\n",
        "10)     persist_state();\n",
        "11)     checkpoint();\n",
        "12)     notify_ready();\n",
        "526c207f (Alice Anderson 2026-01-01 00:00:05 +0000)\n",
        "13)     wait_for_shutdown();\n",
        "14)     teardown();\n",
        "15) }\n",
    );

    assert_eq!(
        git::apply_matched(&input).unwrap(),
        tapas::filters::FilterOutput::new(
            expected.as_bytes().to_vec(),
            EvidenceClass::FactComplete
        )
    );
}

#[test]
fn argv_diff_dispatch_matches_the_pinned_oracle_and_bypasses_summary_modes() {
    let input = fixture("git_diff_simple.txt");
    let expected = b"d simple.txt\n@1|1,3\n line one\n+line two\n+line three\n";

    assert_eq!(
        git::dispatch_argv(&[b"git", b"diff"], &input, b"ignored stderr", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(expected.to_vec(), EvidenceClass::FactComplete)
    );
    assert_eq!(
        git::dispatch_argv(&[b"git", b"diff", b"--stat"], &input, b"", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(input, EvidenceClass::ByteExact)
    );
}

#[test]
fn argv_status_dispatch_matches_long_and_short_oracle_output() {
    let dirty = fixture("git_status_dirty.txt");
    let expected_dirty = b"# main =origin/main\nM src/main.zig\nM src/pipeline.zig\n? src/filters/git_status.zig\n? tests/fixtures/git_status_dirty.txt\n";
    assert_eq!(
        git::dispatch_argv(&[b"git", b"status"], &dirty, b"", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(expected_dirty.to_vec(), EvidenceClass::FactComplete)
    );

    let short = fixture("git_status_short.txt");
    for flag in [b"-s".as_slice(), b"-sb", b"--short"] {
        assert_eq!(
            git::dispatch_argv(&[b"git", b"status", flag], &short, b"", 0, false).unwrap(),
            tapas::filters::FilterOutput::new(short.clone(), EvidenceClass::ByteExact)
        );
    }
    assert_eq!(
        git::dispatch_argv(&[b"git", b"status", b"--porcelain"], &short, b"", 0, false,).unwrap(),
        tapas::filters::FilterOutput::new(short, EvidenceClass::ByteExact)
    );

    let clean = fixture("git_status_clean.txt");
    assert_eq!(
        git::dispatch_argv(&[b"git", b"status"], &clean, b"", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(
            b"# main =origin/main (clean)\n".to_vec(),
            EvidenceClass::FactComplete,
        )
    );
}

#[test]
fn argv_status_dispatch_fails_open_on_unknown_shapes() {
    let input = b"some text that git status never prints\n";

    assert_eq!(
        git::dispatch_argv(&[b"git", b"status"], input, b"", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(input.to_vec(), EvidenceClass::ByteExact),
    );
}

#[test]
fn argv_status_dispatch_marks_a_clean_tree_across_upstream_shapes() {
    // A dirty tree opens with the same branch line a clean one does, so without a marker
    // "clean" and "header emitted, entries lost" are byte-indistinguishable to a reader.
    let cases: &[(&[u8], &str)] = &[
        (
            b"On branch main\n\nnothing to commit, working tree clean\n",
            "# main (clean)\n",
        ),
        (
            concat!(
                "On branch main\n",
                "Your branch is ahead of 'origin/main' by 2 commits.\n",
                "  (use \"git push\" to publish your local commits)\n",
                "\nnothing to commit, working tree clean\n",
            )
            .as_bytes(),
            // write_branch_line suppresses the upstream whenever ahead or behind is set.
            "# main +2 (clean)\n",
        ),
        (
            concat!(
                "On branch main\n",
                "Your branch is behind 'origin/main' by 3 commits, and can be fast-forwarded.\n",
                "\nnothing to commit, working tree clean\n",
            )
            .as_bytes(),
            "# main -3 (clean)\n",
        ),
        (
            concat!(
                "On branch main\n",
                "Your branch and 'origin/main' have diverged,\n",
                "and have 1 and 2 different commits each, respectively.\n",
                "\nnothing to commit, working tree clean\n",
            )
            .as_bytes(),
            "# main +1 -2 (clean)\n",
        ),
        (
            b"HEAD detached at abc1234\n\nnothing to commit, working tree clean\n",
            "# HEAD:abc1234 (clean)\n",
        ),
        (
            // An unrecognized line stays, and git still declared the tree clean, so
            // the marker rests on that claim rather than on the parse succeeding.
            concat!(
                "On branch main\n",
                "Your branch is up to date with 'origin/main'.\n",
                "\nIt took 2.00 seconds to enumerate untracked files.\n",
                "\nnothing to commit, working tree clean\n",
            )
            .as_bytes(),
            "# main =origin/main (clean)\nIt took 2.00 seconds to enumerate untracked files.\n",
        ),
    ];

    for (input, expected) in cases {
        assert_eq!(
            git::dispatch_argv(&[b"git", b"status"], input, b"", 0, false).unwrap(),
            tapas::filters::FilterOutput::new(
                expected.as_bytes().to_vec(),
                EvidenceClass::FactComplete,
            ),
            "clean marker mismatch for {:?}",
            String::from_utf8_lossy(input),
        );
    }
}

#[test]
fn argv_status_dispatch_accepts_every_versioned_spelling_of_the_clean_sentence() {
    // Git spells this three ways across its history: `working tree` since 2.9,
    // `working directory` before it, and a parenthesized form before that.
    for sentence in [
        "nothing to commit, working tree clean",
        "nothing to commit, working directory clean",
        "nothing to commit (working directory clean)",
    ] {
        let input = format!("On branch main\n\n{sentence}\n");
        assert_eq!(
            git::dispatch_argv(&[b"git", b"status"], input.as_bytes(), b"", 0, false).unwrap(),
            tapas::filters::FilterOutput::new(
                b"# main (clean)\n".to_vec(),
                EvidenceClass::FactComplete,
            ),
            "clean sentence not recognized: {sentence}",
        );
    }

    // The three inputs above pair a modern header with each sentence, so the oldest
    // spelling is pinned against a document no single git version emits. That is
    // deliberate -- the predicate is what is under test, not the pairing.
    //
    // On the pipe route a genuinely pre-1.8 document is declined outright, because every
    // line carries a `# ` prefix the matcher does not accept. This says nothing about the
    // argv route: `dispatch_argv` never consults `git::matches`, so there the same
    // document reaches `apply_status`, which recognizes none of its lines. That is a
    // separate pre-existing gap, out of scope here and not pinned as if it were correct.
    let legacy = b"# On branch master\nnothing to commit (working directory clean)\n";
    assert!(!git::matches(legacy));
}

#[test]
fn argv_status_dispatch_forwards_upstream_notes_instead_of_dropping_them() {
    // Both notices compacted to a bare `# main`, indistinguishable from a branch with no
    // upstream at all -- and with the clean marker appended, that bare line asserted the
    // report was complete while git's only statement about the upstream had been dropped.
    for note in [
        "Your branch is based on 'origin/gone-branch', but the upstream is gone.",
        "Your branch and 'origin/main' refer to different commits.",
    ] {
        let input =
            format!("On branch main\n{note}\n  (hint)\n\nnothing to commit, working tree clean\n");
        assert_eq!(
            git::dispatch_argv(&[b"git", b"status"], input.as_bytes(), b"", 0, false).unwrap(),
            tapas::filters::FilterOutput::new(
                format!("# main\n! {note}\n").into_bytes(),
                EvidenceClass::FactComplete,
            ),
            "upstream note dropped or marked clean: {note}",
        );
    }

    // The divergence opening still carries nothing, so it stays dropped and the counts
    // come from the continuation. Forwarding it would duplicate what `+1 -2` says.
    let diverged = concat!(
        "On branch main\n",
        "Your branch and 'origin/main' have diverged,\n",
        "and have 1 and 2 different commits each, respectively.\n",
        "\nnothing to commit, working tree clean\n",
    );
    assert_eq!(
        git::dispatch_argv(&[b"git", b"status"], diverged.as_bytes(), b"", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(
            b"# main +1 -2 (clean)\n".to_vec(),
            EvidenceClass::FactComplete,
        )
    );
}

#[test]
fn argv_status_dispatch_keeps_both_spellings_of_a_detached_head() {
    // Only `HEAD detached at` was recognized. `git checkout HEAD~1` produces the `from`
    // spelling, and on a clean tree that lost the header entirely -- empty output, and
    // the no-output hint reporting "no changes" for a detached HEAD.
    let cases: &[(&str, &str)] = &[
        ("HEAD detached at abc1234", "# HEAD:abc1234 (clean)\n"),
        ("HEAD detached from abc1234", "# HEAD:abc1234+ (clean)\n"),
    ];
    for (header, expected) in cases {
        let input = format!("{header}\n\nnothing to commit, working tree clean\n");
        assert_eq!(
            git::dispatch_argv(&[b"git", b"status"], input.as_bytes(), b"", 0, false).unwrap(),
            tapas::filters::FilterOutput::new(
                expected.as_bytes().to_vec(),
                EvidenceClass::FactComplete,
            ),
            "detached head spelling lost: {header}",
        );
    }

    // The two mean different things -- `from` says commits have landed on top of the
    // reference -- so they must not compact to the same line.
    assert_ne!(cases[0].1, cases[1].1);

    // Dirty, to pin that the header survives alongside entries.
    let dirty =
        "HEAD detached from abc1234\n\nChanges not staged for commit:\n\tmodified:   a.txt\n";
    assert_eq!(
        git::dispatch_argv(&[b"git", b"status"], dirty.as_bytes(), b"", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(
            b"# HEAD:abc1234+\nM a.txt\n".to_vec(),
            EvidenceClass::FactComplete,
        )
    );
}

#[test]
fn argv_status_dispatch_keeps_the_stash_summary_beside_the_clean_marker() {
    // With status.showStash on, git reports the stash and tapas dropped the line, so
    // `# main (clean)` asserted there was nothing to report over a stash git had just
    // reported. The marker stays: the working tree really is clean and the stash is a
    // separate stack, so both facts are stated rather than one silently winning.
    //
    // Git prints the summary last -- `wt_longstatus_print_stash_summary` is the final call
    // in the long-format printer, after the entries and after the clean sentence -- so both
    // inputs here put it there. An earlier version of this test placed it ahead of the
    // entries, a position git never produces, and passed over a dirty tree that dropped it.
    let clean = concat!(
        "On branch main\n",
        "Your branch is up to date with 'origin/main'.\n",
        "\nnothing to commit, working tree clean\n",
        "Your stash currently has 2 entries\n",
    );
    assert_eq!(
        git::dispatch_argv(&[b"git", b"status"], clean.as_bytes(), b"", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(
            b"# main =origin/main (clean)\n! Your stash currently has 2 entries\n".to_vec(),
            EvidenceClass::FactComplete,
        )
    );

    // Dirty: the summary arrives after the branch line has already been written, which is
    // exactly the case that lost it.
    let dirty = concat!(
        "On branch main\n",
        "Changes not staged for commit:\n",
        "  (use \"git add <file>...\" to update what will be committed)\n",
        "\tmodified:   a.txt\n",
        "\nno changes added to commit (use \"git add\" and/or \"git commit -a\")\n",
        "Your stash currently has 1 entry\n",
    );
    assert_eq!(
        git::dispatch_argv(&[b"git", b"status"], dirty.as_bytes(), b"", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(
            b"# main\nM a.txt\n! Your stash currently has 1 entry\n".to_vec(),
            EvidenceClass::FactComplete,
        )
    );
}

#[test]
fn argv_status_dispatch_lists_paths_that_read_like_state_notices() {
    // Both notice checks run before entry lines are claimed, and both trim before
    // matching, so a path that opens like a notice was reported as one and vanished from
    // the listing. Three untracked files compacted to one, under a completeness claim.
    let input = concat!(
        "On branch main\n",
        "Untracked files:\n",
        "  (use \"git add <file>...\" to include in what will be committed)\n",
        "\tThe current patch is empty.patch\n",
        "\tYou are currently reviewing this.txt\n",
        "\tYour branch and 'x' refer to different commits.\n",
        "\tnormal.txt\n",
        "\nnothing added to commit but untracked files present\n",
    );
    let expected = concat!(
        "# main\n",
        "? The current patch is empty.patch\n",
        "? You are currently reviewing this.txt\n",
        "? Your branch and 'x' refer to different commits.\n",
        "? normal.txt\n",
    );
    assert_eq!(
        git::dispatch_argv(&[b"git", b"status"], input.as_bytes(), b"", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(
            expected.as_bytes().to_vec(),
            EvidenceClass::FactComplete,
        )
    );
}

#[test]
fn argv_status_dispatch_reports_divergence_from_the_continuation_line() {
    // Git wraps divergence across two lines and keeps the counts on the continuation.
    // Reading only the opening line drops them, which understates a status report that
    // claims to be complete -- on a clean tree it would read as "nothing to report" while
    // the branch sits two commits behind.
    let diverged = concat!(
        "On branch main\n",
        "Your branch and 'origin/main' have diverged,\n",
        "and have 1 and 2 different commits each, respectively.\n",
        "  (use \"git pull\" if you want to integrate the remote branch with yours)\n",
    );

    let clean = format!("{diverged}\nnothing to commit, working tree clean\n");
    assert_eq!(
        git::dispatch_argv(&[b"git", b"status"], clean.as_bytes(), b"", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(
            b"# main +1 -2 (clean)\n".to_vec(),
            EvidenceClass::FactComplete,
        )
    );

    // Independent of the clean marker: a dirty diverged tree reports the counts too.
    let dirty = format!("{diverged}\nChanges not staged for commit:\n\tmodified:   a.txt\n");
    assert_eq!(
        git::dispatch_argv(&[b"git", b"status"], dirty.as_bytes(), b"", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(
            b"# main +1 -2\nM a.txt\n".to_vec(),
            EvidenceClass::FactComplete,
        )
    );

    // Some versions keep the sentence on one line; that opening still parses.
    let inline = concat!(
        "On branch main\n",
        "Your branch and 'origin/main' have diverged, and have 4 and 5 different commits each, respectively.\n",
        "\nnothing to commit, working tree clean\n",
    );
    assert_eq!(
        git::dispatch_argv(&[b"git", b"status"], inline.as_bytes(), b"", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(
            b"# main +4 -5 (clean)\n".to_vec(),
            EvidenceClass::FactComplete,
        )
    );
}

#[test]
fn argv_status_dispatch_withholds_the_clean_marker_without_gits_own_claim() {
    // Cleanliness is never inferred from the absence of entries. Piped input can be cut
    // off mid-listing, and `git status` qualifies its own wording when the tree is only
    // conditionally clean -- asserting over either would be a false FactComplete.
    let cases: &[(&[u8], &str)] = &[
        (
            // Truncated mid-listing: unstaged changes exist, the section header was
            // parsed, and the entries never arrived. The pipe route is where this shape
            // actually arises; it is asserted on both routes below.
            concat!(
                "On branch main\n",
                "Your branch is up to date with 'origin/main'.\n",
                "\nChanges not staged for commit:\n",
                "  (use \"git add <file>...\" to update what will be committed)\n",
            )
            .as_bytes(),
            "# main =origin/main\n",
        ),
        (
            // -uno: git qualifies its own wording, having been told not to look for
            // untracked files. It says this whenever tracked files are clean, so it is
            // not evidence that the tree as a whole holds nothing to report.
            b"On branch main\n\nnothing to commit (use -u to show untracked files)\n",
            "# main\nnothing to commit (use -u to show untracked files)\n",
        ),
        (
            // A repo with no commits yet.
            concat!(
                "On branch main\n",
                "\nNo commits yet\n",
                "\nnothing to commit (create/copy files and use \"git add\" to track)\n",
            )
            .as_bytes(),
            "# main\nNo commits yet\nnothing to commit (create/copy files and use \"git add\" to track)\n",
        ),
    ];

    for (input, expected) in cases {
        assert_eq!(
            git::dispatch_argv(&[b"git", b"status"], input, b"", 0, false).unwrap(),
            tapas::filters::FilterOutput::new(
                expected.as_bytes().to_vec(),
                EvidenceClass::FactComplete,
            ),
            "unwarranted clean marker for {:?}",
            String::from_utf8_lossy(input),
        );
    }

    // The argv route cannot actually receive a truncated capture -- streamed, incomplete
    // and overflowed captures all bypass filtering. The pipe route has no such guard, so
    // it is the one that could have shipped a false `(clean)`, and it is asserted here
    // rather than assumed to follow from the loop above.
    let truncated = cases[0].0;
    assert!(git::matches(truncated));
    assert_eq!(
        git::apply_matched(truncated).unwrap(),
        tapas::filters::FilterOutput::new(
            b"# main =origin/main\n".to_vec(),
            EvidenceClass::FactComplete,
        )
    );
}

#[test]
fn argv_status_dispatch_never_marks_an_operation_state_clean() {
    let conflict = fixture("git_status_conflict.txt");
    let expected_conflict = concat!(
        "# main\n",
        "! You have unmerged paths.\n",
        "S src/pipeline.zig\n",
        "UU src/filters/git_status.zig\n",
        "? tests/fixtures/git_status_conflict.txt\n",
    );
    assert_eq!(
        git::dispatch_argv(&[b"git", b"status"], &conflict, b"", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(
            expected_conflict.as_bytes().to_vec(),
            EvidenceClass::FactComplete,
        )
    );

    // Every state notice git prints above the listing, including the ones that do not
    // open with "You are currently ". A clean index does not mean the operation is done,
    // and dropping the notice would report outstanding work as nothing to report.
    for state in [
        "You are currently bisecting.",
        "You are currently cherry-picking commit abc1234.",
        "You are currently reverting commit abc1234.",
        "You are in the middle of an am session.",
        "The current patch is empty.",
        "Cherry-pick currently in progress.",
        "Revert currently in progress.",
        "You are editing the todo file of an ongoing interactive rebase.",
        "You are not currently on a branch.",
        "You are in a sparse checkout with 40% of tracked files present.",
    ] {
        let input =
            format!("On branch main\n{state}\n  (hint)\n\nnothing to commit, working tree clean\n");
        let expected = format!("# main\n! {state}\n");
        assert_eq!(
            git::dispatch_argv(&[b"git", b"status"], input.as_bytes(), b"", 0, false).unwrap(),
            tapas::filters::FilterOutput::new(expected.into_bytes(), EvidenceClass::FactComplete,),
            "operation state marked clean or dropped: {state}",
        );
    }

    // The index is clean mid-rebase, but the rebase itself is outstanding work.
    let rebase = concat!(
        "interactive rebase in progress; onto abc1234\n",
        "Last command done (1 command done):\n",
        "   pick 1234567 feat: a thing\n",
        "No commands remaining.\n",
        "You are currently rebasing branch 'topic' on 'abc1234'.\n",
        "  (all conflicts fixed: run \"git rebase --continue\")\n",
        "\nnothing to commit, working tree clean\n",
    );
    let expected_rebase = concat!(
        "# rebase-in-progress\n",
        "! interactive rebase in progress; onto abc1234\n",
        "Last command done (1 command done):\n",
        "   pick 1234567 feat: a thing\n",
        "No commands remaining.\n",
        "! You are currently rebasing branch 'topic' on 'abc1234'.\n",
    );
    assert_eq!(
        git::dispatch_argv(&[b"git", b"status"], rebase.as_bytes(), b"", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(
            expected_rebase.as_bytes().to_vec(),
            EvidenceClass::FactComplete,
        )
    );
}

#[test]
fn argv_log_dispatch_matches_oracle_and_honors_custom_format_bypasses() {
    let input = fixture("git_log_linear.txt");
    let expected =
        b"by Alice Anderson, Apr 18 2026\nf0ad49e fix: third line\nf666a84 feat: extend a.txt\n  This body explains why we added a second line.\n  It spans multiple lines and contains punctuation.\n95cbeda feat: add a.txt with one line\n";
    assert_eq!(
        git::dispatch_argv(&[b"git", b"log"], &input, b"", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(expected.to_vec(), EvidenceClass::PotentiallyLossy)
    );
    assert_eq!(
        git::dispatch_argv(&[b"git", b"log", b"--graph"], &input, b"", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(input, EvidenceClass::ByteExact)
    );
}

#[test]
fn log_and_show_preserve_unrecognized_or_subjectless_output() {
    let header = "commit 4192ea445d06762d32376533d479652757b64ad0\n";
    let named = "commit 0123456789abcdef0123456789abcdef01234567\n\n    named\n";
    let empty = format!("{header}Author: A\nDate:   yesterday\n\n");
    for (argv, input) in [
        (
            &[b"git".as_slice(), b"log"][..],
            format!("\x1b[33m{}\x1b[m\n\n    subject\n", header.trim_end()),
        ),
        (
            &[b"git", b"show", b"v1"],
            format!("tag v1\nrelease notes\n\n{header}\n    subject\n"),
        ),
        (
            &[b"git", b"log", b"--stat"],
            format!("{header}Author: A <a@example.com>\n\n"),
        ),
        (&[b"git", b"log"], format!("{empty}{named}")),
        (
            &[b"git", b"log", b"--stat"],
            format!("{named}\n{empty} file | 1 +\n"),
        ),
        (
            &[b"git", b"show"],
            format!("{empty}diff --git a/f b/f\n+added\n"),
        ),
        (
            &[b"git", b"show", b"HEAD", b"abc1234"],
            format!("{named}payload from a blob\n"),
        ),
        (&[b"git", b"show"], header.to_owned()),
    ] {
        let output = git::dispatch_argv(argv, input.as_bytes(), b"", 0, false).unwrap();
        assert_eq!(output.evidence, EvidenceClass::ByteExact, "{argv:?}");
        assert_eq!(output.bytes, input.as_bytes(), "{argv:?}");
    }
}

#[test]
fn history_preserves_relationships_notes_and_signatures() {
    let commit = "commit 4192ea445d06762d32376533d479652757b64ad0";
    let unsigned = "commit 0123456789abcdef0123456789abcdef01234567\nAuthor: A\n\n    first\n";
    let related = format!("{commit} 0123456789abcdef0123456789abcdef01234567\n\n    subject\n");
    let plain = format!("{commit}\n\n    subject\n");
    for (argv, input) in [
        (
            &[b"git".as_slice(), b"log", b"--stat"][..],
            format!(
                "{unsigned}\n{commit}\nGood \"git\" signature\nNo principal matched.\nAuthor: B\n\n    second\n"
            ),
        ),
        (
            &[b"git", b"show"],
            format!(
                "{commit}\ngpg: BAD signature\nMerge: abcdef0 1234567\nAuthor: B\n\n    merge\n"
            ),
        ),
        (
            &[b"git".as_slice(), b"log", b"--children"][..],
            related.clone(),
        ),
        (&[b"git", b"show", b"--parents", b"--stat"], related),
        (
            &[b"git", b"log"],
            format!("{plain}\nNotes:\n    reviewed\n"),
        ),
        (
            &[b"git", b"show", b"--stat"],
            format!("{plain}\nNotes (review):\n    approved\n"),
        ),
    ] {
        let output = git::dispatch_argv(argv, input.as_bytes(), b"", 0, false).unwrap();
        assert_eq!(output.bytes, input.as_bytes(), "{argv:?}");
        assert_eq!(output.evidence, EvidenceClass::ByteExact);
    }
}

#[test]
fn explicit_history_details_take_precedence_over_compaction() {
    let header = "commit 4192ea445d06762d32376533d479652757b64ad0\n\n    update\n";
    for (argv, detail) in [
        (
            &[b"git".as_slice(), b"log", b"--numstat", b"-z"][..],
            "1\t2\tfile name\0",
        ),
        (
            &[b"git", b"log", b"--notes=review"],
            "Anmerkungen (review):\n    approved\n",
        ),
        (
            &[b"git", b"show", b"--show-notes"],
            "Anmerkungen:\n    reviewed\n",
        ),
        (&[b"git", b"show", b"--show-signature"], "Good signature\n"),
        (&[b"git", b"show", b"--numstat"], "1\t2\tfile name\n"),
        (
            &[b"git", b"log", b"-wz"],
            "\0commit 0123456789abcdef0123456789abcdef01234567\n",
        ),
        (
            &[b"git", b"log", b"-L1,2:file"],
            "diff --git a/file b/file\n",
        ),
        (&[b"git", b"log", b"-wp"], "diff --git a/file b/file\n"),
        (&[b"git", b"log", b"--dirstat=files,0"], " 100.0% src/\n"),
        (
            &[b"git", b"log", b"--raw"],
            ":100644 100644 abcdef0 1234567 M\tfile\n",
        ),
        (
            &[b"git", b"show", b"--stat", b"-p"],
            " file | 1 +\n\ndiff --git a/file b/file\n",
        ),
        (
            &[b"git", b"log", b"--patch-with-stat"],
            " file | 1 +\n\ndiff --git a/file b/file\n",
        ),
        (
            &[b"git", b"log", b"-U1"],
            "diff --git a/file b/file\n@@ -1 +1 @@\n-old\n+new\n",
        ),
    ] {
        let input = format!("{header}\n{detail}");
        let output = git::dispatch_argv(argv, input.as_bytes(), b"", 0, false).unwrap();
        assert_eq!(output.bytes, input.as_bytes(), "{argv:?}");
        assert_eq!(output.evidence, EvidenceClass::ByteExact);
    }

    let output = git::dispatch_argv(
        &[b"git", b"log", b"-Supdate", b"--", b"--numstat", b"--notes"],
        format!("{header}\n    Notes: ordinary message\n").as_bytes(),
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(output.bytes, b"4192ea4 update\n  Notes: ordinary message\n");
}

#[test]
fn a_long_log_counts_message_lines_but_keeps_issue_references() {
    let commit = concat!(
        "commit 4192ea4fbf5e8d86a7b5ccfd6a02ed1a5a2a1f0e\n\n",
        "    update\n\n    The reason.\n    Fixes: #123\n",
    );
    let output = git::dispatch_argv(
        &[b"git", b"log"],
        [commit; 6].join("\n").as_bytes(),
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(
        output.bytes,
        b"4192ea4 update [Fixes: #123] (+1 lines)\n".repeat(6)
    );
}

#[test]
fn log_stat_groups_paths_without_dropping_files_or_counts() {
    let input = fixture("git_log_stat.txt");
    let expected = concat!(
        "by Alice Anderson, Apr 18 2026\n",
        "abcdef0 round 8 updates\n",
        "  Cache parse trees for repeated queries and make warm runs faster.\n",
        "  Refs: SMLL-42\n",
        "  Fixes: #123\n",
        "  docs/guides/release_08.md      |  2 ++\n",
        "  src/core/\n",
        "    file_025.txt          | 5 +++++\n",
        "    file_027.txt          | 5 +++++\n",
        "    file_029.txt          | 5 +++++\n",
        "    file_031.txt          | 5 +++++\n",
        "    file_033.txt          | 5 +++++\n",
        "    file_035.txt          | 5 +++++\n",
        "  src/ui/\n",
        "    file_024.txt            | 5 +++++\n",
        "    file_026.txt            | 5 +++++\n",
        "    file_028.txt            | 5 +++++\n",
        "    file_030.txt            | 5 +++++\n",
        "    file_032.txt            | 5 +++++\n",
        "    file_034.txt            | 5 +++++\n",
        "  src/{old_name.zig => name.zig} | 10 +++++-----\n",
        "  14 files changed, 67 insertions(+), 5 deletions(-)\n",
        "by Bob Builder, Apr 19 2026\n",
        "b2c3d4e fix: keep count summaries\n",
        "  Drop surrounding prose but keep the summary counters visible.\n",
        "  BREAKING CHANGE: count lines stay visible\n",
        "  src/filters/git_log.zig | 18 ++++++++++++------\n",
        "  src/wrapper_git.zig     |  9 +++++----\n",
        "  2 files changed, 17 insertions(+), 10 deletions(-)\n",
    );

    assert_eq!(
        git::dispatch_argv(&[b"git", b"log", b"--stat"], &input, b"", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(
            expected.as_bytes().to_vec(),
            EvidenceClass::PotentiallyLossy,
        )
    );
}

#[test]
fn log_stat_preserves_paths_that_look_like_message_lines() {
    let spaced = "commit abcdef0123456789abcdef0123456789abcdef01\n\n    update\n\n    spaced | 1 +\n 1 file changed, 1 insertion(+)\n";
    let prose = "commit 2222222222222222222222222222222222222222\n\n    build | test\n\n b | 1 -\n 1 file changed, 1 deletion(-)";
    let history = format!("{spaced}\n{prose}");
    for input in [spaced.as_bytes(), history.as_bytes()] {
        let output =
            git::dispatch_argv(&[b"git", b"log", b"--stat"], input, b"", 0, false).unwrap();
        assert_eq!(output.bytes, input);
        assert_eq!(output.evidence, EvidenceClass::ByteExact);
    }
}

#[test]
fn log_stat_preserves_scaled_graphs_and_literal_path_separators() {
    let rows = "a | 1000 +++++\nb | 1000 +++--\nfile|c | 1000 -----\n";
    let summary = "3 files changed, 1500 insertions(+), 1500 deletions(-)";
    let mut input =
        String::from("commit abcdef0123456789abcdef0123456789abcdef01\n\n    scale\n\n");
    for row in rows.lines() {
        input.push_str(&format!(" src/core/{row}\n"));
    }
    input.push_str(&format!(" {summary}\n"));
    let output = git::dispatch_argv(
        &[b"git", b"show", b"--stat"],
        input.as_bytes(),
        b"",
        0,
        false,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(output.bytes).unwrap(),
        format!(
            "abcdef0 scale\n  src/core/\n    a | 1000 +++++\n    b | 1000 +++--\n    file|c | 1000 -----\n  {summary}\n"
        )
    );
}

#[test]
fn argv_show_dispatch_matches_oracle_and_preserves_blob_specs() {
    let input = fixture("git_show_body.txt");
    let expected = b"f666a84 feat: extend a.txt\nby Alice Anderson <alice@example.com> Sat Apr 18 09:31:49 2026 +0200\n  This body explains why we added a second line.\n  It spans multiple lines and contains punctuation.\n\nd a.txt\n@1|1,2\n line1\n+line2\n";
    for argv in [
        &[b"git".as_slice(), b"show"][..],
        &[b"git", b"show", b"HEAD", b"--", b"a.txt", b"b.txt"],
    ] {
        assert_eq!(
            git::dispatch_argv(argv, &input, b"", 0, false).unwrap(),
            tapas::filters::FilterOutput::new(expected.to_vec(), EvidenceClass::PotentiallyLossy)
        );
    }
    assert_eq!(
        git::dispatch_argv(&[b"git", b"show", b"HEAD:file"], &input, b"", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(input, EvidenceClass::ByteExact)
    );
}

#[test]
fn argv_branch_dispatch_matches_the_pinned_oracle() {
    let input = fixture("git_branch_list.txt");
    assert_eq!(
        git::dispatch_argv(&[b"git", b"branch"], &input, b"", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(
            b" feature-x\n feature-y\n* main\n".to_vec(),
            EvidenceClass::FactComplete,
        )
    );
}

#[test]
fn argv_verbose_branch_preserves_distinct_remote_tips() {
    let input = b"* main abcdef0 local subject\n  remotes/origin/main 1234567 remote subject\n";
    assert_eq!(
        git::dispatch_argv(&[b"git", b"branch", b"-av"], input, b"", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(
            b"* main abcdef0 local subject\nremotes/origin/main 1234567 remote subject\n".to_vec(),
            EvidenceClass::FactComplete,
        )
    );
}

#[test]
fn argv_verbose_branch_preserves_equal_tips_and_other_remotes() {
    let input = b"* main abcdef0 local subject\n  remotes/origin/main abcdef0 remote subject\n  remotes/upstream/main abcdef0 local subject\n";
    assert_eq!(
        git::dispatch_argv(&[b"git", b"branch", b"-avv"], input, b"", 0, false)
            .unwrap()
            .bytes,
        b"* main abcdef0 local subject\nremotes/origin/main abcdef0 remote subject\nremotes/upstream/main abcdef0 local subject\n"
    );
}

#[test]
fn argv_plain_branch_keeps_remote_entries_of_unknown_tips() {
    let input = b"* main\n  remotes/origin/HEAD -> origin/main\n  remotes/origin/main\n";
    assert_eq!(
        git::dispatch_argv(&[b"git", b"branch", b"-a"], input, b"", 0, false)
            .unwrap()
            .bytes,
        b"* main\n remotes/origin/HEAD -> origin/main\n remotes/origin/main\n"
    );
}

#[test]
fn argv_release_and_audit_commands_keep_their_actionable_rows() {
    let tags = fixture("git_tag_list.txt");
    assert_eq!(
        git::dispatch_argv(&[b"git", b"tag", b"--list"], &tags, b"", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(
            b"v0.1.0\nv0.1.0-rc.1\nv0.2.0\nv0.3.0\n".to_vec(),
            EvidenceClass::ByteExact,
        )
    );

    let worktrees = fixture("git_worktree_list.txt");
    let worktree_output =
        git::dispatch_argv(&[b"git", b"worktree", b"list"], &worktrees, b"", 0, false).unwrap();
    assert!(
        worktree_output
            .bytes
            .starts_with(b"/repo/tapas 1e94d59c6b5f8a1e2b3c4d5e6f708192a3b4c5d6 [main]\n")
    );
    assert!(
        worktree_output
            .bytes
            .windows(b"[review/catalog]".len())
            .any(|window| window == b"[review/catalog]")
    );

    let shortlog = fixture("git_shortlog.txt");
    assert_eq!(
        git::dispatch_argv(&[b"git", b"shortlog", b"-sne"], &shortlog, b"", 0, false)
            .unwrap()
            .bytes,
        b"12 Niels Kootstra\n5 Release Bot\n2 Tapas Contributors\n"
    );

    let remotes = fixture("git_remote_verbose.txt");
    assert_eq!(
        git::dispatch_argv(&[b"git", b"remote", b"-v"], &remotes, b"", 0, false)
            .unwrap()
            .bytes,
        b"origin git@github.com:nkootstra/tapas.git (fetch)\norigin git@github.com:nkootstra/tapas.git (push)\nupstream https://github.com/example/tapas.git (fetch)\n"
    );

    let config = fixture("git_config_list.txt");
    assert_eq!(
        git::dispatch_argv(&[b"git", b"config", b"--list"], &config, b"", 0, false)
            .unwrap()
            .bytes,
        b"user.name=Niels Kootstra\nuser.email=niels@example.com\ngpg.format=ssh\ntag.gpgSign=true\n"
    );
}

#[test]
fn log_keeps_the_diffstat_for_every_stat_spelling() {
    // Same defect as the porcelain gate: exact membership matched `--stat` alone, so the
    // valued and `--stat-*` spellings routed to the plain-log compactor and the diffstat
    // was dropped wholesale. All four produce a diffstat in real git (verified 2.54).
    let input = concat!(
        "commit 4192ea445d06762d32376533d479652757b64ad0\n",
        "Author: A <a@example.com>\n",
        "Date:   Mon Jan 1 00:00:00 2026 +0000\n",
        "\n",
        "    feat: add a.txt\n",
        "\n",
        " a.txt | 1 +\n",
        " 1 file changed, 1 insertion(+)\n",
    );
    for form in [
        b"--stat".as_slice(),
        b"--stat=80",
        b"--stat-width=80",
        b"--stat-count=2",
    ] {
        let out =
            git::dispatch_argv(&[b"git", b"log", form], input.as_bytes(), b"", 0, false).unwrap();
        let text = String::from_utf8_lossy(&out.bytes).into_owned();
        assert!(
            text.contains("1 file changed"),
            "diffstat dropped for {}: {text:?}",
            String::from_utf8_lossy(form),
        );
    }
}

#[test]
fn porcelain_bypass_covers_the_valued_spellings() {
    // `--porcelain` also takes a value. Matching the bare flag alone let `--porcelain=v2`
    // reach the long-format parser, which recognizes none of it: every line was dropped,
    // the empty result tripped the no-output hint, and a tree with real changes reported
    // `(tapas: no changes; git status exited 0 with no output)`.
    let v2 = b"1 .M N... 100644 100644 100644 abc def src/a.rs\n? untracked.txt\n".to_vec();
    for form in [
        b"--porcelain".as_slice(),
        b"--porcelain=v1",
        b"--porcelain=v2",
    ] {
        assert_eq!(
            git::dispatch_argv(&[b"git", b"status", form], &v2, b"", 0, false).unwrap(),
            tapas::filters::FilterOutput::new(v2.clone(), EvidenceClass::ByteExact),
            "porcelain spelling not bypassed: {}",
            String::from_utf8_lossy(form),
        );
    }
}

#[test]
fn git_machine_formats_remain_byte_exact() {
    let tags = fixture("git_tag_list.txt");
    assert_eq!(
        git::dispatch_argv(
            &[b"git", b"tag", b"--format=%(refname)"],
            &tags,
            b"",
            0,
            false
        )
        .unwrap(),
        tapas::filters::FilterOutput::new(tags, EvidenceClass::ByteExact)
    );

    let worktrees = fixture("git_worktree_list.txt");
    assert_eq!(
        git::dispatch_argv(
            &[b"git", b"worktree", b"list", b"--porcelain"],
            &worktrees,
            b"",
            0,
            false
        )
        .unwrap(),
        tapas::filters::FilterOutput::new(worktrees, EvidenceClass::ByteExact)
    );

    assert_eq!(
        git::dispatch_argv(
            &[b"git", b"config", b"--get", b"foo.empty"],
            b"\n",
            b"",
            0,
            false,
        )
        .unwrap(),
        tapas::filters::FilterOutput::new(b"\n".to_vec(), EvidenceClass::ByteExact)
    );
}

#[test]
fn argv_reflog_dispatch_uses_shape_guard_and_custom_format_bypass() {
    let input = fixture("git_reflog.txt");
    let oracle = git::apply_matched(&input).unwrap();
    assert_eq!(
        git::dispatch_argv(&[b"git", b"reflog"], &input, b"", 0, false).unwrap(),
        oracle
    );
    assert_eq!(
        git::dispatch_argv(&[b"git", b"reflog", b"--format=%H"], &input, b"", 0, false,).unwrap(),
        tapas::filters::FilterOutput::new(input, EvidenceClass::ByteExact)
    );
    assert_eq!(
        git::dispatch_argv(&[b"git", b"reflog"], b"unexpected\n", b"", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(b"unexpected\n".to_vec(), EvidenceClass::ByteExact)
    );
}

#[test]
fn argv_commit_dispatch_matches_the_pinned_oracle() {
    let input = fixture("git_commit_simple.txt");

    assert_eq!(
        git::dispatch_argv(&[b"git", b"commit"], &input, b"", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(
            b"c 6b68b6d main (root-commit) feat: add a.txt\n+1/-0 files=1\n+ a.txt\n".to_vec(),
            EvidenceClass::FactComplete,
        )
    );
}

#[test]
fn argv_commit_dispatch_preserves_unrecognized_output() {
    for input in [
        b"] hook notice\n[main abcdef0] subject\n".as_slice(),
        b"hook notice\n[main abcdef0] subject\n",
        b"[main abcdef0\n[main 1234567] subject\n",
        b"",
    ] {
        assert_eq!(
            git::dispatch_argv(&[b"git", b"commit"], input, b"", 0, false).unwrap(),
            tapas::filters::FilterOutput::new(input.to_vec(), EvidenceClass::ByteExact)
        );
    }
}

#[test]
fn argv_merge_dispatch_matches_the_pinned_oracle_and_failed_commands_are_byte_exact() {
    let success = fixture("git_merge_ff.txt");
    assert_eq!(
        git::dispatch_argv(&[b"git", b"merge", b"feature-x"], &success, b"", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(
            b"@ ff 81a7b77..af90dc8\nfx.txt |1\n+1/-0 files=1\n+ fx.txt\n".to_vec(),
            EvidenceClass::FactComplete,
        )
    );

    let failed = fixture("git_merge_conflict.stdout.txt");
    assert_eq!(
        git::dispatch_argv(
            &[b"git", b"merge", b"conflicting"],
            &failed,
            b"diagnostic stderr\n",
            1,
            false,
        )
        .unwrap(),
        tapas::filters::FilterOutput::new(failed, EvidenceClass::ByteExact)
    );
}

#[test]
fn argv_blame_dispatch_matches_the_pinned_oracle_and_bypasses_alternate_formats() {
    let input = fixture("git_blame_simple.txt");
    let oracle = git::apply_matched(&input).unwrap();

    assert_eq!(
        git::dispatch_argv(&[b"git", b"blame", b"src/main.zig"], &input, b"", 0, false).unwrap(),
        oracle
    );
    for alternative in [
        b"-s".as_slice(),
        b"--porcelain",
        b"-p",
        b"--line-porcelain",
        b"--incremental",
        b"-e",
        b"--show-email",
    ] {
        assert_eq!(
            git::dispatch_argv(
                &[b"git", b"blame", alternative, b"src/main.zig"],
                &input,
                b"",
                0,
                false,
            )
            .unwrap(),
            tapas::filters::FilterOutput::new(input.clone(), EvidenceClass::ByteExact)
        );
    }
}

#[test]
fn fetch_stream_dispatch_preserves_unknown_notices_and_later_updates() {
    let stderr =
        b"remote: maintenance tomorrow\nFrom example\n   abcdef0..1234567 main -> origin/main\n";

    assert_eq!(
        git::dispatch_streams_argv(&[b"git", b"fetch"], b"", stderr, 0, false).unwrap(),
        StreamFilterOutput::new(Vec::new(), stderr.to_vec(), EvidenceClass::ByteExact),
    );
}

#[test]
fn stream_dispatch_matches_pinned_argv_only_command_helpers() {
    let stderr_cases: &[(&[u8], &str, &str, &[u8])] = &[
        (
            b"add",
            "git_add_error.stdout.txt",
            "git_add_error.stderr.txt",
            b"! nonexistent-path\n",
        ),
        (
            b"checkout",
            "git_checkout_switch.stdout.txt",
            "git_checkout_switch.stderr.txt",
            b"^ feature-x\n",
        ),
        (
            b"fetch",
            "git_fetch_simple.stdout.txt",
            "git_fetch_simple.stderr.txt",
            b"< 2cee6f5..81a7b77 main       -> origin/main\n",
        ),
    ];
    for &(subcommand, stdout_fixture, stderr_fixture, expected) in stderr_cases {
        let output = git::dispatch_streams_argv(
            &[b"git", subcommand],
            &fixture(stdout_fixture),
            &fixture(stderr_fixture),
            0,
            false,
        )
        .unwrap();
        assert!(output.stdout.is_empty(), "subcommand {:?}", subcommand);
        assert_eq!(output.stderr, expected, "subcommand {:?}", subcommand);
        assert_eq!(output.evidence, EvidenceClass::FactComplete);
    }

    let stdout_cases: &[(&[u8], &str, &str, &[u8])] = &[
        (
            b"rebase",
            "git_rebase_simple.txt",
            "git_add_error.stdout.txt",
            b"@ rebased rebase-branch\n",
        ),
        (
            b"stash",
            "git_stash_list.txt",
            "git_add_error.stdout.txt",
            b"$0 main wip: fixture stash entry 2\n$1 main wip: fixture stash entry 1\n",
        ),
    ];
    for &(subcommand, stdout_fixture, stderr_fixture, expected) in stdout_cases {
        let output = git::dispatch_streams_argv(
            &[b"git", subcommand],
            &fixture(stdout_fixture),
            &fixture(stderr_fixture),
            0,
            false,
        )
        .unwrap();
        assert_eq!(output.stdout, expected, "subcommand {:?}", subcommand);
        assert!(output.stderr.is_empty(), "subcommand {:?}", subcommand);
        assert_eq!(output.evidence, EvidenceClass::FactComplete);
    }

    assert_eq!(
        git::dispatch_streams_argv(
            &[b"git", b"pull"],
            &fixture("git_pull_ff.stdout.txt"),
            &fixture("git_pull_ff.stderr.txt"),
            0,
            false,
        )
        .unwrap(),
        StreamFilterOutput::new(
            b"@ fast-forward 43fe7da..2cee6f5\nd.txt | 1 +\ncreate mode 100644 d.txt\n+1/-0 files=1\n".to_vec(),
            b"< 43fe7da..2cee6f5 main       -> origin/main\n".to_vec(),
            EvidenceClass::FactComplete,
        ),
    );
    assert_eq!(
        git::dispatch_streams_argv(
            &[b"git", b"push"],
            &fixture("git_push_simple.stdout.txt"),
            &fixture("git_push_simple.stderr.txt"),
            0,
            false,
        )
        .unwrap(),
        StreamFilterOutput::new(
            Vec::new(),
            b"+ new main -> main\n".to_vec(),
            EvidenceClass::FactComplete,
        ),
    );
}

#[test]
fn pull_and_push_fail_open_only_on_the_unrecognized_source_stream() {
    let pull_stdout = fixture("git_pull_ff.stdout.txt");
    let pull_stderr = fixture("git_pull_ff.stderr.txt");
    let unexpected_stdout = b"server supplied an unexpected success notice\n";
    assert_eq!(
        git::dispatch_streams_argv(
            &[b"git", b"pull"],
            unexpected_stdout,
            &pull_stderr,
            0,
            false,
        )
        .unwrap(),
        StreamFilterOutput::new(
            unexpected_stdout.to_vec(),
            b"< 43fe7da..2cee6f5 main       -> origin/main\n".to_vec(),
            EvidenceClass::FactComplete,
        ),
    );

    let unknown_stderr = b"remote helper supplied an unexpected success notice\n";
    assert_eq!(
        git::dispatch_streams_argv(&[b"git", b"pull"], &pull_stdout, unknown_stderr, 0, false,)
            .unwrap(),
        StreamFilterOutput::new(
            b"@ fast-forward 43fe7da..2cee6f5\nd.txt | 1 +\ncreate mode 100644 d.txt\n+1/-0 files=1\n".to_vec(),
            unknown_stderr.to_vec(),
            EvidenceClass::FactComplete,
        ),
    );

    let push_stderr = fixture("git_push_simple.stderr.txt");
    assert_eq!(
        git::dispatch_streams_argv(
            &[b"git", b"push"],
            b"unexpected stdout\n",
            &push_stderr,
            0,
            false,
        )
        .unwrap(),
        StreamFilterOutput::new(
            b"unexpected stdout\n".to_vec(),
            b"+ new main -> main\n".to_vec(),
            EvidenceClass::FactComplete,
        ),
    );
}

#[test]
fn pull_and_push_preserve_unsafe_variants_byte_exact() {
    let invalid = b"branch 'main' set up to track 'origin/main'.\n\xff";
    let malformed = b"branch 'main' set up to track origin/main.\n";
    let stderr = fixture("git_push_simple.stderr.txt");
    for stdout in [invalid.as_slice(), malformed.as_slice()] {
        let output =
            git::dispatch_streams_argv(&[b"git", b"push"], stdout, &stderr, 0, false).unwrap();
        assert_eq!(output.stdout, stdout);
        assert_eq!(output.stderr, b"+ new main -> main\n");
    }

    for (exit_code, lossless) in [(1, false), (0, true)] {
        let stdout = fixture("git_pull_ff.stdout.txt");
        let stderr = fixture("git_pull_ff.stderr.txt");
        assert_eq!(
            git::dispatch_streams_argv(&[b"git", b"pull"], &stdout, &stderr, exit_code, lossless,)
                .unwrap(),
            StreamFilterOutput::passthrough(&stdout, &stderr),
        );
    }
}

#[test]
fn push_suppresses_each_recognized_tracking_boilerplate_line() {
    let stdout = b"branch 'main' set up to track 'origin/main'.\n\
branch 'feature' set up to track 'origin/feature'.\n";
    assert_eq!(
        git::dispatch_streams_argv(&[b"git", b"push"], stdout, b"", 0, false).unwrap(),
        StreamFilterOutput::new(Vec::new(), Vec::new(), EvidenceClass::FactComplete),
    );
}

#[test]
fn stdout_only_dispatch_compacts_argv_only_helpers_without_owning_stderr() {
    let warning = b"warning: CRLF will be replaced by LF in src/main.rs.\n";
    assert_eq!(
        git::dispatch_argv(&[b"git", b"add"], warning, b"leave stderr alone", 0, false).unwrap(),
        tapas::filters::FilterOutput::new(b"! src/main.rs\n".to_vec(), EvidenceClass::FactComplete,)
    );

    assert_eq!(
        git::dispatch_argv(
            &[b"git", b"switch", b"main"],
            b"M\tsrc/main.rs\nD\told.rs\n",
            b"Switched to branch 'main'\n",
            0,
            false,
        )
        .unwrap(),
        tapas::filters::FilterOutput::new(
            b"M src/main.rs\nd old.rs\n".to_vec(),
            EvidenceClass::FactComplete,
        )
    );

    let pull = fixture("git_pull_ff.stdout.txt");
    assert_eq!(
        git::dispatch_argv(
            &[b"git", b"pull"],
            &pull,
            &fixture("git_pull_ff.stderr.txt"),
            0,
            false,
        )
        .unwrap(),
        tapas::filters::FilterOutput::new(
            b"@ fast-forward 43fe7da..2cee6f5\nd.txt | 1 +\ncreate mode 100644 d.txt\n+1/-0 files=1\n".to_vec(),
            EvidenceClass::FactComplete,
        )
    );

    assert_eq!(
        git::dispatch_argv(
            &[b"git", b"rebase"],
            &fixture("git_rebase_simple.txt"),
            b"",
            0,
            false,
        )
        .unwrap()
        .bytes,
        b"@ rebased rebase-branch\n"
    );
    assert_eq!(
        git::dispatch_argv(
            &[b"git", b"stash", b"list"],
            &fixture("git_stash_list.txt"),
            b"",
            0,
            false,
        )
        .unwrap()
        .bytes,
        b"$0 main wip: fixture stash entry 2\n$1 main wip: fixture stash entry 1\n"
    );
    assert!(
        git::dispatch_argv(
            &[b"git", b"push"],
            &fixture("git_push_simple.stdout.txt"),
            &fixture("git_push_simple.stderr.txt"),
            0,
            false,
        )
        .unwrap()
        .bytes
        .is_empty()
    );
}

#[test]
fn graphite_log_routes_compact_only_recognized_gt_graphs() {
    let default = concat!(
        "\u{25c9} feature/two (current)\n",
        "\u{2502} 8 seconds ago\n",
        "\u{2502}\n",
        "\u{2502} abcdef0 - second change\n",
        "\u{25cb} feature/one\n",
        "\u{2502} 2 minutes ago\n",
        "\u{2502}\n",
        "\u{2502} 1234567 - first change\n",
        "\u{25cb} main\n",
    );
    let expected = concat!(
        "\u{25c9} feature/two (current)\n",
        "\u{2502} abcdef0 - second change\n",
        "\u{25cb} feature/one\n",
        "\u{2502} 1234567 - first change\n",
        "\u{25cb} main\n",
    );
    assert_eq!(
        git::dispatch_streams_argv(&[b"graphite", b"log"], default.as_bytes(), b"", 0, false,)
            .unwrap()
            .stdout,
        expected.as_bytes(),
    );
    assert_eq!(
        git::dispatch_streams_argv(
            &[b"/opt/graphite/bin/gt", b"log"],
            default.as_bytes(),
            b"graphite notice\n",
            0,
            false,
        )
        .unwrap(),
        StreamFilterOutput::new(
            expected.as_bytes().to_vec(),
            b"graphite notice\n".to_vec(),
            EvidenceClass::PotentiallyLossy,
        ),
    );

    let short =
        "\u{25c9} feature/two\n\u{2502} \u{25cb} feature/one\n\u{25cb}\u{2500}\u{2518} main\n";
    assert_eq!(
        git::dispatch_streams_argv(&[b"gt", b"log", b"short"], short.as_bytes(), b"", 0, false,)
            .unwrap(),
        StreamFilterOutput::new(
            short.as_bytes().to_vec(),
            Vec::new(),
            EvidenceClass::PotentiallyLossy,
        ),
    );

    let long = "* abcdef0 - (7 minutes ago) second change - Ada (feature/two)\n* 1234567 - (8 minutes ago) first change - Ada (main)\n";
    assert_eq!(
        git::dispatch_streams_argv(&[b"gt", b"log", b"long"], long.as_bytes(), b"", 0, false)
            .unwrap(),
        StreamFilterOutput::new(
            long.as_bytes().to_vec(),
            Vec::new(),
            EvidenceClass::PotentiallyLossy,
        ),
    );
}

#[test]
fn graphite_status_reuses_git_status_only_after_shape_validation() {
    let status = fixture("git_status_dirty.txt");
    assert_eq!(
        git::dispatch_streams_argv(
            &[b"gt", b"status"],
            &status,
            b"graphite notice\n",
            0,
            false,
        )
        .unwrap(),
        StreamFilterOutput::new(
            b"# main =origin/main\nM src/main.zig\nM src/pipeline.zig\n? src/filters/git_status.zig\n? tests/fixtures/git_status_dirty.txt\n".to_vec(),
            b"graphite notice\n".to_vec(),
            EvidenceClass::FactComplete,
        ),
    );
}

#[test]
fn graphite_unrecognized_alias_malformed_exact_and_failed_routes_are_byte_exact() {
    let graph = "\u{25c9} feature\n\u{25cb} main\n";
    let stderr = b"diagnostic \xff\n";
    let cases: &[RouteCase<'_>] = &[
        (&[b"graphite", b"log"], graph.as_bytes(), 0, false),
        (&[b"gt", b"ls"], graph.as_bytes(), 0, false),
        (&[b"gt", b"log", b"brief"], graph.as_bytes(), 0, false),
        (&[b"gt", b"log"], b"not a graph\n", 0, false),
        (&[b"gt", b"log"], b"\xe2\x97\x89 feature\n\xff", 0, false),
        (&[b"gt", b"log", b"--format=json"], b"{}\n", 0, false),
        (&[b"gt", b"log"], graph.as_bytes(), 1, false),
        (&[b"gt", b"log"], graph.as_bytes(), 0, true),
        (&[b"gt", b"status"], b"unexpected status\n", 0, false),
    ];
    for &(argv, stdout, exit_code, lossless) in cases {
        assert_eq!(
            git::dispatch_streams_argv(argv, stdout, stderr, exit_code, lossless).unwrap(),
            StreamFilterOutput::passthrough(stdout, stderr),
            "argv {argv:?}",
        );
    }
}

#[test]
fn pull_keeps_rename_deletion_and_mode_rows() {
    let stdout = concat!(
        "Updating 1111111..2222222\n",
        "Fast-forward\n",
        " old.txt => new.txt | 0\n",
        " a.txt | 1 -\n",
        " mode change 100644 => 100755 b.sh\n",
        " 3 files changed, 1 deletion(-)\n",
    );

    let output =
        git::dispatch_streams_argv(&[b"git", b"pull"], stdout.as_bytes(), b"", 0, false).unwrap();

    for row in [
        b"old.txt => new.txt".as_slice(),
        b"a.txt | 1 -",
        b"mode change 100644 => 100755 b.sh",
    ] {
        assert!(
            output.stdout.windows(row.len()).any(|window| window == row),
            "{:?}",
            String::from_utf8_lossy(&output.stdout)
        );
    }
}

#[test]
fn diff_stat_groups_deep_paths_only_in_complete_reports() {
    let rows = concat!(
        " packages/app/src/a.rs | 10 +++++-----\n",
        " packages/app/src/b.rs |  1 +\n",
        " packages/app/src/c|d  |  2 --\n",
    );
    let total = " 3 files changed, 6 insertions(+), 7 deletions(-)\n";
    let input = format!("{rows}{total}");
    let argv: &[&[u8]] = &[b"git", b"diff", b"--cached", b"--stat=160"];
    let output = git::dispatch_argv(argv, input.as_bytes(), b"", 0, false).unwrap();
    assert_eq!(output.evidence, EvidenceClass::FactComplete);
    assert_eq!(
        output.bytes,
        format!(
            " packages/app/src/\n   a.rs | 10 +++++-----\n   b.rs | 1 +\n   c|d  | 2 --\n{total}"
        )
        .as_bytes()
    );

    for raw in [
        input.replace("packages/app/src/", "tests/"),
        input.replace("3 files", "4 files"),
        format!("{input}\ndiff --git a/a b/a\n"),
        format!("unexpected\n{input}"),
    ] {
        let output = git::dispatch_argv(argv, raw.as_bytes(), b"", 0, false).unwrap();
        assert_eq!(output.bytes, raw.as_bytes());
        assert_eq!(output.evidence, EvidenceClass::ByteExact);
    }
}

#[test]
fn diff_stat_keeps_binary_sizes_between_text_groups() {
    let binary = " packages/app/src/icon.png | Bin 128 -> 256 bytes\n";
    let total = " 7 files changed, 6 insertions(+)\n";
    let rows = |names: &str, prefix: &str| {
        names
            .chars()
            .map(|name| format!("{prefix}{name}.rs     | 1 +\n"))
            .collect::<String>()
    };
    let full = " packages/app/src/";
    let input = format!("{}{binary}{}{total}", rows("abc", full), rows("xyz", full));
    let expected = format!(
        "{full}\n{}{binary}{full}\n{}{total}",
        rows("abc", "   "),
        rows("xyz", "   ")
    );
    let run = |data: &str| {
        git::dispatch_argv(
            &[b"git", b"diff", b"--stat"],
            data.as_bytes(),
            b"",
            0,
            false,
        )
        .unwrap()
    };
    let output = run(&input);
    assert_eq!(output.bytes, expected.as_bytes());
    assert_eq!(output.evidence, EvidenceClass::FactComplete);

    for invalid in [
        "Bin ? -> 256 bytes",
        "Bin 128 ->  bytes",
        "Bin 128 -> 256 bytes extra",
    ] {
        let raw = input.replace("Bin 128 -> 256 bytes", invalid);
        assert_eq!(run(&raw).bytes, raw.as_bytes());
    }
}

#[test]
fn log_stat_limits_ambiguous_rows_to_their_own_commit() {
    let first = concat!(
        "commit 1111111111111111111111111111111111111111\n\n",
        "    first\n\n",
        " a | 1 +\n 1 file changed, 1 insertion(+)\n",
    );
    let ambiguous = concat!(
        "commit 2222222222222222222222222222222222222222\nAuthor: Dev\n\n",
        "    update\n\n",
        "    spaced | 1 +\n 1 file changed, 1 insertion(+)\n",
    );
    let last = concat!(
        "commit 3333333333333333333333333333333333333333\n\n",
        "    last\n\n",
        " b | 1 -\n 1 file changed, 1 deletion(-)\n",
    );
    let input = format!("{first}\n{ambiguous}\n{last}");
    let output = git::dispatch_argv(
        &[b"git", b"log", b"--stat"],
        input.as_bytes(),
        b"",
        0,
        false,
    )
    .unwrap();
    let expected = format!(
        "1111111 first\n  a | 1 +\n  1 file changed, 1 insertion(+)\n\
         {ambiguous}\n\
         3333333 last\n  b | 1 -\n  1 file changed, 1 deletion(-)\n"
    );
    assert_eq!(output.bytes, expected.as_bytes());
    assert_eq!(output.evidence, EvidenceClass::PotentiallyLossy);
}

fn applied(argv: &[&[u8]], stdout: &str, stderr: &str) -> (String, String) {
    let output =
        git::dispatch_streams_argv(argv, stdout.as_bytes(), stderr.as_bytes(), 0, false).unwrap();
    (
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

#[test]
fn status_keeps_the_directory_of_every_path() {
    let input = concat!(
        "On branch main\n",
        "\n",
        "Changes not staged for commit:\n",
        "  (use \"git add <file>...\" to update what will be committed)\n",
        "\tmodified:   src/app/file_1.txt\n",
        "\tmodified:   src/app/file_2.txt\n",
        "\tmodified:   src/app/file_3.txt\n",
        "\n",
        "Unmerged paths:\n",
        "\tboth added:      src/app/both\n",
        "\n",
        "Ignored files:\n",
        "  (use \"git add -f <file>...\" to include in what will be committed)\n",
        "\ttarget/\n",
    );

    assert_eq!(
        applied(&[b"git", b"status", b"--ignored"], input, "").0,
        "# main\nM src/app/file_1.txt\nM src/app/file_2.txt\nM src/app/file_3.txt\nAA src/app/both\n!! target/\n"
    );
}

#[test]
fn status_verbose_keeps_the_patch_as_git_printed_it() {
    let patch = concat!(
        "diff --git a/code.rs b/code.rs\n",
        "--- a/code.rs\n",
        "+++ b/code.rs\n",
        "@@ -1,3 +1,3 @@\n",
        " \n",
        "-  (old)\n",
        "+  (new)\n",
        "\t\n",
    );
    let input =
        format!("On branch main\n\nChanges to be committed:\n\tmodified:   code.rs\n\n{patch}");

    assert_eq!(
        applied(&[b"git", b"status", b"-v"], &input, "").0,
        format!("# main\nS code.rs\n{patch}")
    );
}

#[test]
fn merge_keeps_every_file_name_and_file_change() {
    let input = concat!(
        "Updating f9295a4..aadc6b2\n",
        "Fast-forward\n",
        " docs/guide_1.md                       | 1 +\n",
        " docs/guide_2.md                       | 1 +\n",
        " logo.png                              | Bin 0 -> 12 bytes\n",
        " src/app/{file_8.txt => renamed_8.txt} | 0\n",
        " 4 files changed, 2 insertions(+)\n",
        " create mode 100644 docs/guide_1.md\n",
        " create mode 100755 run.sh\n",
        " mode change 100644 => 100755 src/app/file_6.txt\n",
        " rename src/app/{file_8.txt => renamed_8.txt} (100%)\n",
    );

    assert_eq!(
        applied(&[b"git", b"merge", b"topic"], input, "").0,
        concat!(
            "@ ff f9295a4..aadc6b2\n",
            "docs/guide_1.md |1\n",
            "docs/guide_2.md |1\n",
            " logo.png                              | Bin 0 -> 12 bytes\n",
            "src/app/{file_8.txt => renamed_8.txt} |0\n",
            "+2/-0 files=4\n",
            "+ docs/guide_1.md\n",
            " create mode 100755 run.sh\n",
            " mode change 100644 => 100755 src/app/file_6.txt\n",
            " rename src/app/{file_8.txt => renamed_8.txt} (100%)\n",
        )
    );
}

#[test]
fn commit_names_every_created_and_deleted_file() {
    let input = concat!(
        "[main (root-commit) 6c9401f] add modules\n",
        " Author: A changed name <a@example.invalid>\n",
        " 3 files changed, 1 insertion(+)\n",
        " create mode 100644 pkg/new/mod_1.py\n",
        " create mode 100644 pkg/new/mod_2.py\n",
        " delete mode 100644 pkg/new/mod_3.py\n",
    );

    assert_eq!(
        applied(&[b"git", b"commit"], input, "").0,
        concat!(
            "c 6c9401f main (root-commit) add modules\n",
            " Author: A changed name <a@example.invalid>\n",
            "+1/-0 files=3\n",
            "+ pkg/new/mod_1.py\n",
            "+ pkg/new/mod_2.py\n",
            "- pkg/new/mod_3.py\n",
        )
    );
}

#[test]
fn checkout_keeps_warnings_and_drops_the_detached_head_advice() {
    let stderr = concat!(
        "warning: unable to rmdir 'vendor/lib': Directory not empty\n",
        "Note: switching to 'ce99f34'.\n",
        "\n",
        "You are in 'detached HEAD' state.\n",
        "Turn off this advice by setting config variable advice.detachedHead to false\n",
        "\n",
        "HEAD is now at ce99f34 initial\n",
    );
    assert_eq!(
        applied(&[b"git", b"checkout", b"ce99f34"], "", stderr).1,
        "warning: unable to rmdir 'vendor/lib': Directory not empty\n^ detached ce99f34 initial\n"
    );
    assert_eq!(
        applied(&[b"git", b"switch", b"main"], "", "Already on 'main'\n").1,
        "Already on 'main'\n"
    );
}

#[test]
fn rebase_keeps_skipped_commit_warnings() {
    let stderr = concat!(
        "warning: skipped previously applied commit 919db1f\n",
        "hint: use --reapply-cherry-picks to include skipped commits\n",
        "hint: Disable this message with \"git config set advice.skippedCherryPicks false\"\n",
        "Rebasing (1/1)\rSuccessfully rebased and updated refs/heads/main.\n",
    );

    assert_eq!(
        applied(&[b"git", b"rebase", b"origin/main"], "", stderr).1,
        "warning: skipped previously applied commit 919db1f\n@ rebased main\n"
    );
}

#[test]
fn global_options_before_the_subcommand_do_not_hide_it() {
    let input = "On branch main\n\nnothing to commit, working tree clean\n";

    for argv in [
        &[b"git".as_slice(), b"-C", b"sub", b"status"][..],
        &[
            b"git",
            b"--no-pager",
            b"-c",
            b"core.quotePath=false",
            b"status",
        ],
        &[b"git", b"--git-dir=.git", b"--work-tree", b".", b"status"],
    ] {
        assert_eq!(applied(argv, input, "").0, "# main (clean)\n", "{argv:?}");
    }
    // An unknown option may take the next word as its value.
    assert_eq!(
        applied(&[b"git", b"--exec-path", b"status"], input, "").0,
        input
    );
}

#[test]
fn git_output_keeps_what_the_file_or_config_stores() {
    let header = "diff --git a/a b/a\n--- a/a\n+++ b/a\n";
    let (diff, _) = applied(
        &[b"git", b"diff"],
        &format!("{header}@@ -1 +1 @@\n-\x1b[31mred\n+\x1b[32mred\n"),
        "",
    );
    assert_eq!(diff, "d a\n@1|1\n-\x1b[31mred\n+\x1b[32mred\n");

    let copy = "diff --git a/a b/b\nsimilarity index 100%\ncopy from a\ncopy to b\n";
    assert_eq!(
        applied(&[b"git", b"diff", b"-C"], copy, "").0,
        "d a -> b\ncopy\n"
    );

    let words = "\x1b[1mdiff --git a/a b/a\x1b[m\n\x1b[36m@@ -1 +1 @@\x1b[m\none \x1b[31mtwo\x1b[m\x1b[32mthree\x1b[m\n";
    let stashes =
        "stash@{0}: WIP on main: 1234567 a\n\n a | 1 +\n 1 file changed, 1 insertion(+)\n";
    let source = format!(
        "commit {}\trefs/heads/main\n\n    subject\n",
        "a".repeat(40)
    );
    let unchanged: [(&[&[u8]], &str); 5] = [
        (&[b"git", b"diff", b"--color-words"], words),
        (&[b"git", b"stash", b"list", b"--stat"], stashes),
        (&[b"git", b"log", b"--source"], &source),
        (&[b"git", b"config", b"--list"], "a.b=one\n\n   two  \n"),
        (
            &[b"git", b"tag", b"-n9"],
            "v1              one\n      two\n",
        ),
    ];
    for (argv, text) in unchanged {
        assert_eq!(applied(argv, text, "").0, text);
    }
}

#[test]
fn show_stat_keeps_the_commit_message() {
    let input = format!(
        "commit {}\nAuthor: A <a@b.c>\nDate:   Today\n\n    subject\n\n    why\n\n a | 1 +\n 1 file changed, 1 insertion(+)\n",
        "a".repeat(40)
    );
    assert_eq!(
        applied(&[b"git", b"show", b"--stat"], &input, "").0,
        "aaaaaaa subject\nby A <a@b.c> Today\n  why\n  a | 1 +\n  1 file changed, 1 insertion(+)\n"
    );
}
