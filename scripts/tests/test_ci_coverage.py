"""The `unit` job reads the coverage of the lines, and fails under the floor or without a measure."""

import contextlib
import io
from pathlib import Path
import sys
import tempfile
import unittest

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import ci_coverage  # noqa: E402


class CoverageTests(unittest.TestCase):
    def read(self, report):
        with tempfile.TemporaryDirectory() as folder, contextlib.redirect_stdout(io.StringIO()) as out:
            path = Path(folder, "coverage.xml")
            if report is not None:
                path.write_text(report)
            with contextlib.redirect_stderr(io.StringIO()) as err:
                code = ci_coverage.main([str(path), "--min", "90"])
        return code, out.getvalue(), err.getvalue().replace(str(path), "coverage.xml")

    def test_the_floor_itself_passes_and_a_hundredth_under_it_does_not(self):
        for rate, code, said in (
            ("0.9", 0, "coverage: 90.00% of lines, minimum 90.00%\n"),
            ("1", 0, "coverage: 100.00% of lines, minimum 90.00%\n"),
            ("0.8999", 1, "coverage: 89.99% of lines, under the minimum 90.00%\n"),
            ("0.899", 1, "coverage: 89.90% of lines, under the minimum 90.00%\n"),
        ):
            with self.subTest(rate):
                self.assertEqual(self.read(f'<coverage line-rate="{rate}"/>'), (code, said, ""))

    def test_a_report_that_says_nothing_is_no_pass(self):
        for report, said in (
            (None, "no such file"),
            ("", "not well-formed XML"),
            ('<report line-rate="1"/>', "root element is <report>, not <coverage>"),
            ("<coverage/>", "has no line-rate attribute"),
            ('<coverage line-rate="most"/>', "line-rate 'most' is not a number"),
        ):
            with self.subTest(said):
                code, out, err = self.read(report)
                self.assertEqual((code, out), (2, ""))
                self.assertRegex(err, rf"\Acoverage\.xml: .*{said}")

    def test_both_workflows_ask_for_ninety(self):
        for workflow in ("pipeline.yml", "pipeline-post-merge.yml"):
            steps = yaml.safe_load((ROOT / ".github/workflows" / workflow).read_text())["jobs"]["unit"]["steps"]
            with self.subTest(workflow):
                self.assertEqual(steps[-1]["run"], "python3 -I scripts/ci_coverage.py coverage.xml --min 90")


if __name__ == "__main__":
    unittest.main()
