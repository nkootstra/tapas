from __future__ import annotations

import contextlib
import io
import json
import pathlib
import sqlite3
import sys
import tempfile
import unittest
from unittest.mock import patch


SCRIPTS = pathlib.Path(__file__).resolve().parents[2] / "scripts"
sys.path.insert(0, str(SCRIPTS))

import usage_report  # noqa: E402


class UsageReportTests(unittest.TestCase):
    def test_normalization_removes_wrappers_and_reads_shell_scripts(self) -> None:
        self.assertEqual(
            usage_report.normalize_invocation("BUILD=1 smll --raw -- git status"),
            [("git", ["status"])],
        )
        self.assertEqual(
            usage_report.normalize_invocation("bash -lc 'cargo test --locked'"),
            [("cargo", ["test", "--locked"])],
        )
        self.assertEqual(
            usage_report.normalize_invocation("cd project && git diff"),
            [("git", ["diff"])],
        )

    def test_normalization_handles_continuations_groups_and_unknown_programs(self) -> None:
        cases = {
            "cd x && \\\ngrep foo": [("grep", ["foo"])],
            "grep \\\n  -n foo": [("grep", ["-n", "foo"])],
            "(cd web && bun test)": [("bun", ["test"])],
            "{ cd web; bun test; }": [("bun", ["test"])],
            "echo 'a \\\nb' && ls": [("echo", ["a \\\nb"]), ("ls", [])],
            "git log $(git merge-base HEAD main)..HEAD": [
                ("git", ["log", "$(git", "merge-base", "HEAD", "main)..HEAD"])
            ],
            "$B run && ls": [("ls", [])],
        }
        for command, expected in cases.items():
            self.assertEqual(usage_report.normalize_invocation(command), expected, command)
        # A function definition introduces names the report cannot resolve.
        self.assertIsNone(usage_report.normalize_invocation("f(){ echo; }; f"))
        self.assertIsNone(usage_report.normalize_invocation("f() { echo; }; f"))

    def test_normalization_reads_compound_commands_without_splitting_quoted_text(self) -> None:
        self.assertEqual(
            usage_report.normalize_invocation("git status && cargo test"),
            [("git", ["status"]), ("cargo", ["test"])],
        )
        self.assertEqual(
            usage_report.normalize_invocation("git status&&cargo test"),
            [("git", ["status"]), ("cargo", ["test"])],
        )
        self.assertEqual(
            usage_report.normalize_invocation("git log --format='status && test' && cargo test"),
            [
                ("git", ["log", "--format=status && test"]),
                ("cargo", ["test"]),
            ],
        )
        self.assertEqual(
            usage_report.normalize_invocation("bash -lc 'git status && cargo test'"),
            [("git", ["status"]), ("cargo", ["test"])],
        )

    def test_heredoc_bodies_are_not_read_as_commands(self) -> None:
        payload = "SYNTHETIC_SECRET_DO_NOT_USE"
        commands = [
            f"cat <<EOF\n{payload}\nEOF",
            f"cat <<'EOF'\n{payload}\nEOF",
            f'cat <<"EOF"\n{payload}\nEOF',
            f"cat <<-EOF\n\t{payload}\n\tEOF",
            f"cat <<EOF\n{payload}\nEOF\nls",
        ]
        for command in commands:
            self.assertIsNone(usage_report.normalize_invocation(command), command)

        # A here-string has no body and is still read.
        self.assertIsNotNone(usage_report.normalize_invocation('cat <<< "text"'))

        rows = usage_report.normalize_rows(
            [("opencode", commands[0]), ("opencode", "git status")]
        )
        report = usage_report.build_report(
            rows,
            usage_report.parse_catalog(
                """
                pub const AUTO_WRAP_COMMANDS: &[&str] = &["git"];
                pub const WRAPPER_COMMANDS: &[&str] = &["git"];
                pub const GIT_SUBCOMMANDS: &[&str] = &["status"];
                pub const TRANSPARENT_RUNNERS: &[&str] = &[];
                pub const COMPACT_ROUTES: &[&str] = &[];
                """
            ),
        )
        rendered = json.dumps(report)
        self.assertNotIn(payload, rendered)
        self.assertNotIn("EOF", rendered)
        self.assertEqual(report["total_invocations"], 1)

    def test_collectors_read_opencode_and_jsonl_tool_calls(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            database = root / "opencode.db"
            with sqlite3.connect(database) as connection:
                connection.execute("CREATE TABLE part (data TEXT NOT NULL)")
                connection.execute(
                    "INSERT INTO part VALUES (?)",
                    (
                        json.dumps(
                            {
                                "type": "tool",
                                "tool": "bash",
                                "state": {"input": {"command": "git status"}},
                            }
                        ),
                    ),
                )
                connection.execute("INSERT INTO part VALUES (?)", ("not-json",))
                connection.commit()

            sessions = root / "sessions"
            sessions.mkdir()
            (sessions / "session.jsonl").write_text(
                json.dumps(
                    {
                        "type": "response_item",
                        "payload": {
                            "type": "function_call",
                            "name": "exec_command",
                            "arguments": json.dumps({"cmd": "cargo test --locked"}),
                        },
                    }
                )
                + "\n",
                encoding="utf-8",
            )

            self.assertEqual(
                usage_report.collect_opencode(database),
                [("opencode", "git status")],
            )
            self.assertEqual(
                usage_report.collect_jsonl(sessions, "codex"),
                [("codex", "cargo test --locked")],
            )

    def test_selected_sources_skip_unrequested_history_and_count_each_source_once(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            database = root / "opencode.db"
            database.touch()
            for source in ("claude", "codex"):
                folder = root / source
                folder.mkdir()
                (folder / "call.jsonl").write_text(
                    json.dumps({"type": "tool_use", "name": "Bash", "input": {"command": "git status"}}),
                    encoding="utf-8",
                )
            args = [
                "--format", "json",
                "--opencode-db", str(database),
                "--codex-root", str(root / "codex"),
                "--claude-root", str(root / "claude"),
                "--source", "codex", "--source", "codex",
            ]
            with patch.object(sqlite3, "connect", side_effect=AssertionError("opened excluded database")):
                for extra, expected in [
                    ([], {"codex": 1}),
                    (["--source", "claude"], {"codex": 1, "claude": 1}),
                ]:
                    output = io.StringIO()
                    with contextlib.redirect_stdout(output):
                        self.assertEqual(usage_report.main(args + extra), 0)
                    self.assertEqual(json.loads(output.getvalue())["sources"], expected)
            output = io.StringIO()
            with contextlib.redirect_stdout(output):
                self.assertEqual(usage_report.main(args + ["--source", "opencode"]), 0)
            self.assertEqual(json.loads(output.getvalue())["sources"], {"codex": 1, "opencode": 0})

    def test_jsonl_extraction_ignores_command_text_outside_known_tool_calls(self) -> None:
        records = [
            {
                "type": "response_item",
                "payload": {
                    "type": "message",
                    "input": "const example = {'command': 'npm test'};",
                },
            },
            {
                "type": "response_item",
                "payload": {
                    "type": "message",
                    "input": "SELECT '{\"cmd\": \"cargo test\"}' AS example;",
                },
            },
            {
                "type": "response_item",
                "payload": {
                    "type": "function_call",
                    "name": "database_query",
                    "arguments": json.dumps({"command": "npm test"}),
                },
            },
        ]

        commands = [
            command
            for record in records
            for command in usage_report.commands_from_json_line(json.dumps(record))
        ]

        self.assertEqual(commands, [])

    def test_jsonl_extraction_reads_known_shell_tool_envelopes(self) -> None:
        records = [
            {
                "type": "assistant",
                "message": {
                    "content": [
                        {
                            "type": "tool_use",
                            "name": "Bash",
                            "input": {"command": "git status"},
                        }
                    ]
                },
            },
            {
                "type": "response_item",
                "payload": {
                    "type": "custom_tool_call",
                    "name": "functions.exec",
                    "input": 'await tools.exec_command({"cmd": "cargo test"})',
                },
            },
        ]

        commands = [
            command
            for record in records
            for command in usage_report.commands_from_json_line(json.dumps(record))
        ]

        self.assertEqual(commands, ["git status", "cargo test"])

    def test_javascript_command_extraction_handles_escaped_quotes(self) -> None:
        cases = [
            (
                r'await tools.exec_command({cmd: "git log --format=\"%h\""})',
                ['git log --format="%h"'],
            ),
            (
                r"await tools.exec_command({cmd: 'echo \'hi\''})",
                ["echo 'hi'"],
            ),
            (
                r'await tools.exec_command({command: "printf \\n"})',
                [r"printf \n"],
            ),
            (
                'await tools.exec_command({cmd: "git status"});\n'
                'await tools.exec_command({cmd: "git diff"});',
                ["git diff", "git status"],
            ),
        ]
        for line, expected in cases:
            record = {
                "type": "custom_tool_call",
                "name": "functions.exec",
                "input": line,
            }
            commands = list(usage_report.commands_from_json_line(json.dumps(record)))
            self.assertEqual(commands, expected, line)

    def test_jsonl_extraction_preserves_repeated_tool_calls(self) -> None:
        tool_calls = [
            {
                "type": "tool_use",
                "id": call_id,
                "name": "Bash",
                "input": {"command": "git status"},
            }
            for call_id in ("call_one", "call_two")
        ]
        records = [
            {"type": "assistant", "message": {"content": tool_calls}},
            {
                "type": "custom_tool_call",
                "name": "functions.exec",
                "input": 'await tools.exec_command({cmd: "git status"});\n'
                'await tools.exec_command({cmd: "git status"});',
            },
        ]
        for record in records:
            with self.subTest(record_type=record["type"]):
                commands = list(usage_report.commands_from_json_line(json.dumps(record)))
                self.assertEqual(commands, ["git status", "git status"])

    def test_report_identifies_catalog_and_git_subcommand_gaps(self) -> None:
        catalog = usage_report.parse_catalog(
            """
            pub const AUTO_WRAP_COMMANDS: &[&str] = &["git", "cargo"];
            pub const WRAPPER_COMMANDS: &[&str] = &["git", "cargo", "node"];
            pub const GIT_SUBCOMMANDS: &[&str] = &["status"];
            pub const TRANSPARENT_RUNNERS: &[&str] = &["npx"];
            pub const COMPACT_ROUTES: &[&str] = &["git:git_status", "pytest:pytest"];
            """
        )
        rows = usage_report.normalize_rows(
            [
                ("opencode", "git status"),
                ("opencode", "git status && cargo test"),
                ("opencode", "git remote -v"),
                ("codex", "mystery-tool --help"),
            ]
        )
        report = usage_report.build_report(rows, catalog)

        self.assertEqual(report["total_invocations"], 5)
        command_counts = {record["command"]: record["count"] for record in report["commands"]}
        self.assertEqual(command_counts["cargo"], 1)
        self.assertEqual(report["unlisted_commands"][0]["command"], "mystery-tool")
        git_counts = {
            record["subcommand"]: record["count"] for record in report["git_subcommands"]
        }
        self.assertEqual(git_counts["status"], 2)
        self.assertEqual(report["unlisted_git_subcommands"][0]["subcommand"], "remote")
        self.assertEqual(report["commands"][0]["coverage"], "auto-wrap")

    def test_transparent_runner_requires_the_declared_subcommand(self) -> None:
        catalog = usage_report.parse_catalog(
            """
            pub const AUTO_WRAP_COMMANDS: &[&str] = &[];
            pub const WRAPPER_COMMANDS: &[&str] = &["uv"];
            pub const GIT_SUBCOMMANDS: &[&str] = &["status"];
            pub const TRANSPARENT_RUNNERS: &[&str] = &["uv run"];
            """
        )
        rows = usage_report.normalize_rows(
            [("opencode", "uv run pytest"), ("opencode", "uv pip install ruff")]
        )
        report = usage_report.build_report(rows, catalog)
        coverage = {record["command"]: record["coverage"] for record in report["commands"]}
        self.assertEqual(coverage["uv"], "mixed")
        self.assertEqual(report["unlisted_commands"], [])

    def test_effective_report_distinguishes_routing_from_compaction(self) -> None:
        catalog = usage_report.parse_catalog(
            """
            pub const AUTO_WRAP_COMMANDS: &[&str] = &["cargo", "vite"];
            pub const WRAPPER_COMMANDS: &[&str] = &["cargo", "vite"];
            pub const GIT_SUBCOMMANDS: &[&str] = &[];
            pub const TRANSPARENT_RUNNERS: &[&str] = &[];
            pub const COMPACT_ROUTES: &[&str] = &["vite:vite_build"];
            """
        )
        report = usage_report.build_report(
            usage_report.normalize_rows(
                [("codex", "cargo build"), ("codex", "vite build")]
            ),
            catalog,
        )
        coverage = {
            row["command"]: row["compaction_coverage"]
            for row in report["effective_commands"]
        }
        self.assertEqual(
            coverage,
            {"cargo": "route-undeclared", "vite": "catalogued-route"},
        )

    def test_report_aggregates_effective_commands_and_runner_chains(self) -> None:
        catalog = usage_report.parse_catalog(
            """
            pub const AUTO_WRAP_COMMANDS: &[&str] = &["git", "pytest"];
            pub const WRAPPER_COMMANDS: &[&str] = &["git", "npx"];
            pub const GIT_SUBCOMMANDS: &[&str] = &["status"];
            pub const TRANSPARENT_RUNNERS: &[&str] = &["npx"];
            pub const COMPACT_ROUTES: &[&str] = &["git:git_status", "pytest:pytest"];
            """
        )
        rows = usage_report.normalize_rows(
            [("codex", "git status"), ("codex", "npx pytest -q")]
        )

        report = usage_report.build_report(rows, catalog)

        self.assertEqual(
            report["effective_commands"],
            [
                {
                    "command": "git",
                    "count": 1,
                    "routing_coverage": "auto-wrap",
                    "compaction_coverage": "catalogued-route",
                    "runtime_dispatchable_count": 1,
                    "runner_chains": [],
                    "measured_invocations": 0,
                    "saved_invocations": 0,
                    "saved_bytes": 0,
                    "saved_tokens": 0,
                },
                {
                    "command": "pytest",
                    "count": 1,
                    "routing_coverage": "transparent-runner",
                    "compaction_coverage": "catalogued-route",
                    "runtime_dispatchable_count": 1,
                    "runner_chains": [{"chain": ["npx"], "count": 1}],
                    "measured_invocations": 0,
                    "saved_invocations": 0,
                    "saved_bytes": 0,
                    "saved_tokens": 0,
                },
            ],
        )
        self.assertEqual(
            report["runner_chains"],
            [{"chain": ["npx"], "count": 1, "runtime_dispatchable_count": 1}],
        )
        self.assertEqual(report["unlisted_effective_commands"], [])

    def test_runner_reporting_matches_runtime_options_and_supports_four_layers(self) -> None:
        catalog = usage_report.parse_catalog(
            """
            pub const AUTO_WRAP_COMMANDS: &[&str] = &["pytest"];
            pub const WRAPPER_COMMANDS: &[&str] = &["npx", "uv"];
            pub const GIT_SUBCOMMANDS: &[&str] = &[];
            pub const TRANSPARENT_RUNNERS: &[&str] = &["npx", "uv run"];
            """
        )
        rows = usage_report.normalize_rows(
            [
                ("codex", "uv run --project repo --offline -- pytest -q"),
                ("codex", "npx --future pytest"),
                ("codex", "npx uv run pytest"),
            ]
        )

        report = usage_report.build_report(rows, catalog)
        effective = {record["command"]: record for record in report["effective_commands"]}

        self.assertEqual(effective["pytest"]["runtime_dispatchable_count"], 2)
        self.assertEqual(
            effective["pytest"]["runner_chains"],
            [
                {"chain": ["npx", "uv run"], "count": 1},
                {"chain": ["uv run"], "count": 1},
            ],
        )
        self.assertEqual(effective["npx"]["routing_coverage"], "wrapper-only")
        self.assertEqual(effective["npx"]["runtime_dispatchable_count"], 0)
        self.assertIn(
            {"chain": ["npx"], "count": 1, "runtime_dispatchable_count": 0},
            report["runner_chains"],
        )

    def test_runner_reporting_fails_closed_after_four_layers(self) -> None:
        catalog = usage_report.parse_catalog(
            """
            pub const AUTO_WRAP_COMMANDS: &[&str] = &["pytest"];
            pub const WRAPPER_COMMANDS: &[&str] = &["npx"];
            pub const GIT_SUBCOMMANDS: &[&str] = &[];
            pub const TRANSPARENT_RUNNERS: &[&str] = &["npx"];
            """
        )
        rows = usage_report.normalize_rows(
            [
                ("codex", "npx npx npx npx pytest"),
                ("codex", "npx npx npx npx npx pytest"),
            ]
        )

        report = usage_report.build_report(rows, catalog)
        effective = {record["command"]: record for record in report["effective_commands"]}

        self.assertEqual(effective["pytest"]["runtime_dispatchable_count"], 1)
        self.assertEqual(effective["npx"]["runtime_dispatchable_count"], 0)
        self.assertIn(
            {
                "chain": ["npx", "npx", "npx", "npx", "npx"],
                "count": 1,
                "runtime_dispatchable_count": 0,
            },
            report["runner_chains"],
        )

    def test_runner_reporting_rejects_unsupported_combined_short_flags(self) -> None:
        catalog = usage_report.parse_catalog(
            """
            pub const AUTO_WRAP_COMMANDS: &[&str] = &[];
            pub const WRAPPER_COMMANDS: &[&str] = &["poetry"];
            pub const GIT_SUBCOMMANDS: &[&str] = &[];
            pub const TRANSPARENT_RUNNERS: &[&str] = &["poetry run"];
            """
        )
        rows = usage_report.normalize_rows([("codex", "poetry -qx run pytest")])

        report = usage_report.build_report(rows, catalog)

        self.assertEqual(report["effective_commands"][0]["command"], "poetry")
        self.assertEqual(
            report["effective_commands"][0]["runtime_dispatchable_count"], 0
        )

    def test_unknown_commands_remain_unlisted_through_transparent_runners(self) -> None:
        catalog = usage_report.parse_catalog(
            """
            pub const AUTO_WRAP_COMMANDS: &[&str] = &[];
            pub const WRAPPER_COMMANDS: &[&str] = &["npx"];
            pub const GIT_SUBCOMMANDS: &[&str] = &[];
            pub const TRANSPARENT_RUNNERS: &[&str] = &["npx"];
            """
        )
        rows = usage_report.normalize_rows(
            [
                ("codex", "mystery-tool --help"),
                ("codex", "npx mystery-tool --help"),
            ]
        )

        report = usage_report.build_report(rows, catalog)

        self.assertEqual(
            report["unlisted_effective_commands"],
            [
                {
                    "command": "mystery-tool",
                    "count": 2,
                    "routing_coverage": "unlisted",
                    "compaction_coverage": "not-catalogued",
                    "runtime_dispatchable_count": 0,
                    "runner_chains": [{"chain": ["npx"], "count": 1}],
                    "measured_invocations": 0,
                    "saved_invocations": 0,
                    "saved_bytes": 0,
                    "saved_tokens": 0,
                }
            ],
        )
        self.assertEqual(
            report["runner_chains"],
            [{"chain": ["npx"], "count": 1, "runtime_dispatchable_count": 0}],
        )

    def test_pnpm_option_led_direct_invocation_is_not_treated_as_exec(self) -> None:
        catalog = usage_report.parse_catalog(
            """
            pub const AUTO_WRAP_COMMANDS: &[&str] = &["pnpm"];
            pub const WRAPPER_COMMANDS: &[&str] = &["pnpm"];
            pub const GIT_SUBCOMMANDS: &[&str] = &[];
            pub const TRANSPARENT_RUNNERS: &[&str] = &["pnpm exec"];
            """
        )
        rows = usage_report.normalize_rows(
            [
                ("codex", "pnpm --recursive test"),
                ("codex", "pnpm --filter exec test"),
                ("codex", "pnpm --recursive -- exec pytest"),
                ("codex", "pnpm --recursive exec pytest"),
                ("codex", "pnpm --future exec pytest"),
            ]
        )

        report = usage_report.build_report(rows, catalog)
        effective = {record["command"]: record for record in report["effective_commands"]}

        self.assertEqual(effective["pnpm"]["routing_coverage"], "auto-wrap")
        self.assertEqual(effective["pnpm"]["runtime_dispatchable_count"], 3)
        self.assertEqual(effective["pytest"]["runtime_dispatchable_count"], 0)
        self.assertEqual(
            report["runner_chains"],
            [{"chain": ["pnpm exec"], "count": 2, "runtime_dispatchable_count": 0}],
        )

    def test_unwrapped_forms_rank_by_frequency_without_counting_runners_twice(self) -> None:
        catalog = usage_report.parse_catalog((SCRIPTS.parent / "src/catalog.rs").read_text())
        rows = usage_report.normalize_rows([
            ("claude", "pytest"),
            ("codex", "uv run pytest"),
            ("opencode", "uv run poetry run pytest"),
            ("claude", "git status"),
            ("claude", "git status"),
            ("codex", "cargo test"),
            ("codex", "cargo test"),
            ("codex", "git diff"),
            ("codex", "uv pip list"),
            ("claude", "uv pip list"),
        ])
        report = usage_report.build_report(rows, catalog, minimum=2)
        self.assertEqual(report["unwrapped_candidates"], [
            {"command": "pytest", "count": 3},
            {"command": "cargo test", "count": 2},
            {"command": "git status", "count": 2},
            {"command": "uv pip list", "count": 2},
        ])
        self.assertEqual(report["unranked_invocations"], 1)
        self.assertEqual(report["total_saved_bytes"], 0)
        text = usage_report.format_text(report)
        self.assertIn("pytest: 3", text)
        self.assertIn("hook rewrites and savings unknown", text)
        self.assertIn("Unranked invocations: 1", text)

    def test_unwrapped_ranking_requires_plain_standalone_catalogued_forms(self) -> None:
        catalog = usage_report.parse_catalog((SCRIPTS.parent / "src/catalog.rs").read_text())
        catalog["COMPACT_ROUTES"].remove("git:git_log")
        rows = usage_report.normalize_rows([
            ("codex", "tapas git status"),
            ("claude", "smll --raw -- uv run pytest"),
            ("opencode", "git status --porcelain"),
            ("codex", "git log"),
            ("codex", "git push"),
            ("codex", "uv pip list --format json"),
            ("codex", "git status | cat"),
            ("claude", "tapas git status && pytest"),
            ("codex", "uv run --unknown pytest"),
            ("claude", "bunx --help pytest"),
            ("claude", "custom"),
        ])
        report = usage_report.build_report(rows, catalog)
        self.assertEqual(report["unwrapped_candidates"], [])
        # Eleven entries plus one extra segment each for the pipeline and chain.
        self.assertEqual(report["unranked_invocations"], 13)

    def test_savings_are_not_reported_without_a_metrics_file(self) -> None:
        catalog = usage_report.parse_catalog(
            """
            pub const AUTO_WRAP_COMMANDS: &[&str] = &["git"];
            pub const WRAPPER_COMMANDS: &[&str] = &["git"];
            pub const GIT_SUBCOMMANDS: &[&str] = &["status"];
            pub const TRANSPARENT_RUNNERS: &[&str] = &[];
            """
        )
        report = usage_report.build_report(
            usage_report.normalize_rows([("opencode", "git status")]), catalog
        )

        self.assertEqual(report["compaction_candidates"], [])
        self.assertEqual(report["total_saved_bytes"], 0)
        self.assertEqual(report["total_saved_tokens"], 0)
        self.assertIn("no metrics recorded", usage_report.format_text(report))

    def test_metrics_are_aggregated_by_command_with_savings(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            path = pathlib.Path(tmp) / "metrics.jsonl"
            path.write_text(
                "\n".join(
                    json.dumps(record)
                    for record in [
                        {
                            "command": "git",
                            "filter_name": "git",
                            "raw_bytes": 1000,
                            "displayed_bytes": 100,
                            "changed": True,
                        },
                        {
                            "command": "git",
                            "filter_name": "git",
                            "raw_bytes": 500,
                            "displayed_bytes": 100,
                            "changed": True,
                        },
                        {
                            "command": "ls",
                            "filter_name": "passthrough",
                            "raw_bytes": 200,
                            "displayed_bytes": 200,
                            "changed": False,
                        },
                    ]
                )
                + "\n",
                encoding="utf-8",
            )

            metrics = usage_report.load_compaction_metrics(path)

        self.assertEqual(metrics["git"]["invocations"], 2)
        self.assertEqual(metrics["git"]["saved_invocations"], 2)
        self.assertEqual(metrics["git"]["saved_bytes"], 1300)
        self.assertEqual(metrics["ls"]["saved_bytes"], 0)
        self.assertEqual(metrics["ls"]["saved_invocations"], 0)

    def test_unchanged_or_expanded_runs_do_not_count_as_savings(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            path = pathlib.Path(tmp) / "metrics.jsonl"
            path.write_text(
                "\n".join(
                    json.dumps(record)
                    for record in [
                        # Flagged changed but no byte delta: nothing saved.
                        {
                            "command": "git",
                            "raw_bytes": 100,
                            "displayed_bytes": 100,
                            "changed": True,
                        },
                        # Output grew; savings must clamp at zero, never negative.
                        {
                            "command": "git",
                            "raw_bytes": 100,
                            "displayed_bytes": 300,
                            "changed": True,
                        },
                    ]
                )
                + "\n",
                encoding="utf-8",
            )
            metrics = usage_report.load_compaction_metrics(path)

        self.assertEqual(metrics["git"]["saved_bytes"], 0)
        self.assertEqual(metrics["git"]["saved_invocations"], 0)

    def test_malformed_metric_lines_are_skipped_without_failing(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            path = pathlib.Path(tmp) / "metrics.jsonl"
            path.write_text(
                '{"command":"git","raw_bytes":100,"displayed_bytes":10,"changed":true}\n'
                "not json at all\n"
                '{"command":"","raw_bytes":1,"displayed_bytes":1}\n'
                '{"command":"git","raw_bytes":"oops","displayed_bytes":10}\n'
                "[1,2,3]\n"
                '{"command":"ls","raw_bytes":50,"displayed_bytes":5,"changed":true}\n',
                encoding="utf-8",
            )
            metrics = usage_report.load_compaction_metrics(path)

        self.assertEqual(sorted(metrics), ["git", "ls"])
        self.assertEqual(metrics["git"]["saved_bytes"], 90)
        self.assertEqual(metrics["ls"]["saved_bytes"], 45)

    def test_rotated_metrics_file_is_included_in_the_totals(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            path = pathlib.Path(tmp) / "metrics.jsonl"
            pathlib.Path(tmp, "metrics.jsonl.1").write_text(
                '{"command":"git","raw_bytes":100,"displayed_bytes":10,"changed":true}\n',
                encoding="utf-8",
            )
            path.write_text(
                '{"command":"git","raw_bytes":50,"displayed_bytes":20,"changed":true}\n',
                encoding="utf-8",
            )
            metrics = usage_report.load_compaction_metrics(path)

        self.assertEqual(metrics["git"]["invocations"], 2)
        self.assertEqual(metrics["git"]["saved_bytes"], 120)

    def test_missing_metrics_file_is_not_an_error(self) -> None:
        self.assertEqual(
            usage_report.load_compaction_metrics(pathlib.Path("/nonexistent/metrics.jsonl")),
            {},
        )
        self.assertEqual(usage_report.load_compaction_metrics(None), {})

    def test_candidates_rank_by_saved_bytes_and_estimate_tokens(self) -> None:
        catalog = usage_report.parse_catalog(
            """
            pub const AUTO_WRAP_COMMANDS: &[&str] = &["git", "ls"];
            pub const WRAPPER_COMMANDS: &[&str] = &["git", "ls"];
            pub const GIT_SUBCOMMANDS: &[&str] = &["status"];
            pub const TRANSPARENT_RUNNERS: &[&str] = &[];
            """
        )
        metrics = {
            "git": {
                "command": "git",
                "invocations": 3,
                "saved_invocations": 3,
                "raw_bytes": 4000,
                "displayed_bytes": 1000,
                "saved_bytes": 3000,
            },
            "ls": {
                "command": "ls",
                "invocations": 5,
                "saved_invocations": 2,
                "raw_bytes": 10000,
                "displayed_bytes": 9500,
                "saved_bytes": 500,
            },
        }
        # Session history is intentionally empty: metrics stand alone.
        report = usage_report.build_report([], catalog, compaction_metrics=metrics)

        self.assertEqual(
            [record["command"] for record in report["compaction_candidates"]],
            ["git", "ls"],
        )
        self.assertEqual(report["total_saved_bytes"], 3500)
        self.assertEqual(
            report["total_saved_tokens"],
            3500 // usage_report.ESTIMATED_BYTES_PER_TOKEN,
        )
        self.assertEqual(report["compaction_candidates"][0]["saved_tokens"], 750)

    def test_text_report_summarizes_savings(self) -> None:
        catalog = usage_report.parse_catalog(
            """
            pub const AUTO_WRAP_COMMANDS: &[&str] = &["git"];
            pub const WRAPPER_COMMANDS: &[&str] = &["git"];
            pub const GIT_SUBCOMMANDS: &[&str] = &["status"];
            pub const TRANSPARENT_RUNNERS: &[&str] = &[];
            """
        )
        metrics = {
            "git": {
                "command": "git",
                "invocations": 2,
                "saved_invocations": 2,
                "raw_bytes": 2000,
                "displayed_bytes": 200,
                "saved_bytes": 1800,
            }
        }
        report = usage_report.build_report([], catalog, compaction_metrics=metrics)
        text = usage_report.format_text(report)

        self.assertIn("Savings:", text)
        self.assertIn("1800 bytes saved of 2000 (90.0%)", text)
        self.assertIn("git: 1800 bytes", text)


if __name__ == "__main__":
    unittest.main()
