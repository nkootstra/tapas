import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from compare_output import evaluate, paired, summarize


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

    def test_paired_totals_drop_invalid_runs_from_both_sides(self):
        def run(size, same=True, errors=()):
            return dict(stdout_bytes=0, stderr_bytes=size, same_argv=same, errors=errors)

        cases = {
            "expanded": dict(native=run(20), tapas=run(30), candidate=run(10)),
            "empty": dict(native=run(0), tapas=run(0), candidate=run(5)),
            "lost": dict(native=run(90), tapas=run(1, errors=["missing"]), candidate=run(20)),
            "extra": dict(native=run(90), tapas=run(10), candidate=run(0, same=False)),
            "invalid": dict(native=run(90, errors=["missing"]), tapas=run(1), candidate=run(1)),
        }
        self.assertEqual(
            paired(cases),
            dict(
                included=["expanded", "empty"],
                excluded=["lost", "extra", "invalid"],
                native_bytes=20,
                tapas_bytes=30,
                candidate_bytes=15,
                tapas_reduction=-0.5,
                candidate_reduction=0.25,
            ),
        )
        self.assertIsNone(paired({"empty": cases["empty"]})["candidate_reduction"])

    def test_package_comparison_rejects_replaced_rows_and_lost_diagnostics(self):
        case = {"exit": 0, "package_table": True}
        native = {
            "stdout": b"Package Version\n------- -------\nalpha   1.0\nbeta    2.0\n",
            "stderr": b"warning\n",
        }
        compact = b"alpha 1.0\nbeta 2.0\n"
        self.assertEqual(evaluate(case, compact, b"warning\n", 0, native), [])
        self.assertEqual(
            evaluate(case, b"alpha 1.0\nalpha 1.0\n", b"", 0, native),
            ["changed package rows", "changed stderr"],
        )
