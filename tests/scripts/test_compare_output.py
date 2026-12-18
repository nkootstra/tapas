import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from compare_output import evaluate, summarize


class OutputComparisonTests(unittest.TestCase):
    def test_correct_status_cannot_mask_a_lost_location_and_false_success(self):
        case = {"exit": 1, "stdout": ["test_sum.py:7"], "forbidden": ["1 passed"]}
        self.assertEqual(
            evaluate(case, b"1 passed", b"", 1, {}),
            ["missing stdout: test_sum.py:7", "unexpected stdout: 1 passed"],
        )

    def test_expansion_offsets_savings_and_changed_invocations_stay_visible(self):
        def row(saved, size, same=True):
            return dict(
                saved_bytes=saved,
                stdout_bytes=size,
                stderr_bytes=0,
                same_argv=same,
                errors=[],
            )

        cases = {
            "compact": {"native": row(0, 100), "tapas": row(60, 40)},
            "expanded": {"native": row(0, 20), "tapas": row(-30, 50)},
            "changed": {"native": row(0, 90), "tapas": row(90, 0, False)},
        }
        self.assertEqual(
            summarize(cases, "tapas"),
            dict(
                comparable=2,
                workloads=3,
                native_bytes=120,
                saved_bytes=30,
                reduction=0.25,
            ),
        )
