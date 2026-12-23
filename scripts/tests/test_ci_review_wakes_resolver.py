"""The review's completion wakes the resolver too, so the merge does not depend on
which of the review and the Pipeline finishes first (ADR-1127)."""

from pathlib import Path
import sys
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import ci_resolver  # noqa: E402
WORKFLOWS = ROOT / ".github/workflows"
REPO = "cdeust/ai-architect-mcp-codebase"
HEAD = "a" * 40


def resolver():
    return vars(ci_resolver)


def review(**changes):
    run = {
        "name": "PR Review",
        "path": ".github/workflows/claude-review.yml",
        "event": "pull_request",
        "status": "completed",
        "conclusion": "success",
        "head_repository": {"full_name": REPO},
        "head_sha": HEAD,
    }
    return {**run, **changes}


class FakeApi:
    def __init__(self, pipelines):
        self.pipelines, self.paths = pipelines, []

    def records(self, path, key=None):
        self.paths.append(path)
        return self.pipelines


class ReviewWakesResolverTests(unittest.TestCase):
    def pipeline_of(self, source, pipelines):
        api = FakeApi(pipelines)
        return resolver()["_pipeline_of_review"](source, REPO, api), api

    def held(self, source, pipelines, message):
        ns = resolver()
        with self.assertRaises(ns["PostMergeError"]) as caught:
            ns["_pipeline_of_review"](source, REPO, FakeApi(pipelines))
        self.assertIn(message, str(caught.exception))

    def test_the_newest_successful_pipeline_of_the_head_is_the_source(self):
        runs = [{"id": 5, "head_sha": HEAD}, {"id": 9, "head_sha": HEAD}]
        found, api = self.pipeline_of(review(), runs)
        self.assertEqual(found["id"], 9)
        self.assertEqual(
            api.paths,
            [
                f"/repos/{REPO}/actions/workflows/pipeline.yml/runs"
                f"?head_sha={HEAD}&event=pull_request&status=success"
            ],
        )

    def test_a_pipeline_of_another_head_does_not_count(self):
        self.held(review(), [{"id": 9, "head_sha": "b" * 40}], "has not succeeded")

    def test_no_successful_pipeline_holds_the_merge(self):
        self.held(review(), [], "Pipeline has not succeeded on this head")

    def test_a_review_that_failed_or_ran_elsewhere_is_refused(self):
        for change in (
            {"conclusion": "failure"},
            {"status": "in_progress"},
            {"event": "pull_request_target"},
            {"path": ".github/workflows/other.yml"},
        ):
            self.held(review(**change), [], "did not complete successfully")
        fork = review(head_repository={"full_name": "someone/Cortex"})
        self.held(fork, [], "head repository differs")

    def after(self, merged, pushed, woken_by_review, started_again=False):
        """What resolve() has tested, with its reads of GitHub replaced."""
        pr = {"number": 7, "merged": merged, "merge_commit_sha": "c" * 40}
        reads = mock.patch.multiple(
            ci_resolver,
            _source_run=lambda *_: {"head_sha": HEAD, "all_systems": True, "woken_by_review": woken_by_review},
            _pull_request=lambda *_: (7, pr),
            _merge_open_pr=lambda *_: "c" * 40,
            _confirm_pr_merge=lambda *_: None,
            _has_push_pipeline=lambda *_: pushed,
        )
        with reads:
            return ci_resolver.resolve({}, REPO, None, started_again)

    def test_a_pr_merged_before_the_review_ended_is_not_tested_twice(self):
        # The Pipeline's completion merged it and tests the merge commit.
        self.assertEqual(self.after(True, False, True)["run_tests"], "false")
        self.assertEqual(self.after(True, True, False)["run_tests"], "false")
        # Merged by a person without a run of main, or merged by this very run: it is tested here.
        for merged, woken_by_review in ((True, False), (False, True), (False, False)):
            with self.subTest(merged=merged, woken_by_review=woken_by_review):
                self.assertEqual(self.after(merged, False, woken_by_review)["run_tests"], "true")

    def test_a_run_that_is_started_again_tests_what_it_may_have_merged(self):
        self.assertEqual(self.after(True, False, True, started_again=True)["run_tests"], "true")
        # A run of main says how this commit is, whatever started this one.
        self.assertEqual(self.after(True, True, True, started_again=True)["run_tests"], "false")

    def test_both_workflows_wake_the_resolver(self):
        caller = (WORKFLOWS / "pipeline-after-merge.yml").read_text()
        self.assertIn("workflows: [Pipeline, PR Review]", caller)
        review_name = (WORKFLOWS / "claude-review.yml").read_text().splitlines()[0]
        self.assertEqual(review_name, "name: PR Review")


if __name__ == "__main__":
    unittest.main()
