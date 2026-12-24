"""The review job is not a required job at the protected merge boundary (owner rule 2026-10-29)."""

from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import ci_resolver  # noqa: E402
from ci_pipeline_run import validate_jobs  # noqa: E402


def resolver():
    return vars(ci_resolver)


def completed_jobs(*extra):
    # Source: the canonical test categories, their aggregate merge and the three-OS matrices.
    names = ["contract", "unit", "regression", "proof / proof", "e2e", "merge", *extra]
    names += [
        f"{kind} ({os})"
        for kind in ("environment", "install")
        for os in ("ubuntu-latest", "macos-latest", "windows-latest")
    ]
    return [
        {"name": name, "status": "completed", "conclusion": "success"} for name in names
    ]


class ReviewIsNotRequiredTests(unittest.TestCase):
    def test_resolver_accepts_tests_and_merge_without_any_review_job(self):
        validate_jobs(completed_jobs())

    def test_resolver_ignores_the_review_job_in_every_state(self):
        for conclusion in ("failure", "cancelled", "skipped", None):
            for status in ("completed", "in_progress", "queued"):
                with self.subTest(status=status, conclusion=conclusion):
                    jobs = completed_jobs("review")
                    review = next(job for job in jobs if job["name"] == "review")
                    review.update(status=status, conclusion=conclusion)
                    validate_jobs(jobs)

    def test_a_red_test_job_still_blocks_with_a_green_review(self):
        namespace = resolver()
        for name in (
            "contract",
            "unit",
            "regression",
            "proof / proof",
            "e2e",
            "merge",
            "install (macos-latest)",
        ):
            with (
                self.subTest(name=name),
                self.assertRaises(namespace["PostMergeError"]),
            ):
                jobs = completed_jobs("review")
                next(job for job in jobs if job["name"] == name)["conclusion"] = (
                    "failure"
                )
                validate_jobs(jobs)

    def test_a_test_job_that_goes_on_blocks_whatever_conclusion_is_given_with_it(self):
        jobs = completed_jobs()
        next(job for job in jobs if job["name"] == "unit")["status"] = "in_progress"
        with self.assertRaises(ci_resolver.PostMergeError) as refused:
            validate_jobs(jobs)
        self.assertEqual(str(refused.exception), "source merge gate requires completed unit")

    def test_a_job_that_is_named_like_a_matrix_is_not_of_it(self):
        self.assertIs(validate_jobs(completed_jobs("environment", "environment-of-the-docs", "install notes")), True)

    def test_the_resolver_source_names_no_review_job(self):
        source = (ROOT / "scripts/ci_resolver.py").read_text()
        for forbidden in ('"review"', "merge pending review", "review_pending"):
            self.assertNotIn(forbidden, source)

    def test_the_pipeline_has_no_review_job(self):
        # ADR-1120: the reviewer is claude-review.yml, never a Pipeline job.
        text = (ROOT / ".github/workflows/pipeline.yml").read_text()
        self.assertNotIn("\n  review:\n", text)
        merge = text.split("\n  merge:\n", 1)[1].split("\n  tag:\n", 1)[0]
        needs = next(x for x in merge.splitlines() if x.startswith("    needs:"))
        self.assertNotIn("review", needs)


if __name__ == "__main__":
    unittest.main()
