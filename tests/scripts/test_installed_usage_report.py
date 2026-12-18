"""Exercise the standalone report outside the checkout with an empty home."""

import json
import pathlib
import subprocess
import sys
import tempfile
import unittest


INSTALLER = pathlib.Path(__file__).resolve().parents[2] / "scripts/install_usage_report.py"


class InstalledUsageReportTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.home = pathlib.Path(directory.name)
        self.app = self.home / ".local/bin/tapas-discover.pyz"
        install = self.python(INSTALLER, self.app)
        self.assertEqual(install.returncode, 0, install.stderr)

    def python(self, *args):
        return subprocess.run(
            [sys.executable, "-I", *args],
            cwd=self.home,
            env={"HOME": str(self.home), "USERPROFILE": str(self.home)},
            capture_output=True,
            text=True,
        )

    def test_requires_source_before_reading_any_history(self):
        result = self.python(self.app)
        self.assertEqual(result.returncode, 2)
        self.assertIn("--source", result.stderr)
        self.assertEqual(result.stdout, "")

    def test_reports_only_selected_history_against_bundled_catalog(self):
        histories = {
            ".codex/sessions": {
                "type": "function_call",
                "name": "exec_command",
                "arguments": json.dumps({"cmd": "git status && mystery-tool"}),
            },
            ".claude/projects": {"type": "tool_use", "name": "Bash", "input": {"command": "ls"}},
        }
        for folder, record in histories.items():
            root = self.home / folder
            root.mkdir(parents=True)
            (root / "calls.jsonl").write_text(json.dumps(record), encoding="utf-8")
        result = self.python(self.app, "--source", "codex", "--format", "json")
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)
        self.assertEqual(report["sources"], {"codex": 2})
        self.assertEqual([row["command"] for row in report["unlisted_commands"]], ["mystery-tool"])
