"""The review's completion wakes the resolver too, so the merge does not depend on
which of the review and the Pipeline finishes first (ADR-1127)."""

from pathlib import Path
import sys
import unittest
from unittest import mock

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import ci_resolver  # noqa: E402
from ci_github import PostMergeError  # noqa: E402

WORKFLOWS = ROOT / ".github/workflows"
REPO = "cdeust/ai-architect-mcp-codebase"
HEAD = "a" * 40


def review(**changes):
    """A run of the review as GitHub gives it: the default branch's, with its title as its name (ADR-0065)."""
    run = {
        "name": f"PR Review feat/x {HEAD}",
        "display_title": f"PR Review feat/x {HEAD}",
        "path": ".github/workflows/claude-review.yml",
        "event": "workflow_run",
        "status": "completed",
        "conclusion": "success",
        "head_branch": "main",
        "head_sha": "f" * 40,
        "head_repository": {"full_name": REPO},
    }
    return {**run, **changes}


def pipeline(run_id=9, head=HEAD):
    return {
        "id": run_id, "name": "Pipeline", "path": ".github/workflows/pipeline.yml", "event": "pull_request",
        "status": "completed", "conclusion": "success", "run_attempt": 1, "head_branch": "feat/x", "head_sha": head,
        "head_repository": {"full_name": REPO},
    }


def pipeline_jobs():
    names = ["contract", "unit", "regression", "proof / proof", "e2e", "merge"]
    names += [f"{kind} ({system}-latest)" for kind in ("environment", "install") for system in ("ubuntu", "macos", "windows")]
    return [
        {"id": rank, "run_id": 9, "run_attempt": 1, "head_sha": HEAD, "name": name, "status": "completed", "conclusion": "success"}
        for rank, name in enumerate(names, 1)
    ]


class FakeApi:
    def __init__(self, pipelines, pulls=()):
        self.pipelines, self.pulls, self.paths = pipelines, pulls, []

    def records(self, path, key=None):
        self.paths.append(path)
        if "/pulls?" in path:
            return self.pulls
        if "/jobs" not in path:
            return self.pipelines
        heads = {str(run["id"]): run["head_sha"] for run in self.pipelines}
        number = path.split("/runs/")[1].split("/")[0]
        return [{**job, "run_id": int(number), "head_sha": heads[number]} for job in pipeline_jobs()]

    def request(self, method, path, body=None):
        self.paths.append(path)
        return next(dict(run) for run in self.pipelines if path.endswith(f"/actions/runs/{run['id']}"))


class ReviewWakesResolverTests(unittest.TestCase):
    def pipeline_of(self, source, pipelines):
        api = FakeApi(pipelines)
        return ci_resolver._pipeline_of_review(source, REPO, api), api

    def held(self, source, pipelines, message):
        with self.assertRaises(PostMergeError) as caught:
            ci_resolver._pipeline_of_review(source, REPO, FakeApi(pipelines))
        self.assertIn(message, str(caught.exception))

    def test_the_newest_successful_pipeline_of_the_reviewed_head_is_the_source(self):
        found, api = self.pipeline_of(review(), [pipeline(5), pipeline(9)])
        self.assertEqual(found["id"], 9)
        path = f"/repos/{REPO}/actions/workflows/pipeline.yml/runs"
        self.assertEqual(api.paths[1:], [f"{path}?head_sha={HEAD}&event=pull_request&status=success"])

    def test_a_pipeline_of_another_head_does_not_count(self):
        self.held(review(), [pipeline(head="b" * 40)], "has not succeeded")

    def test_no_successful_pipeline_holds_the_merge(self):
        self.held(review(), [], "merge held: Pipeline has not succeeded on this head")

    def test_a_review_that_failed_or_ran_elsewhere_is_refused(self):
        for change in (
            {"conclusion": "failure"},
            {"status": "in_progress"},
            {"event": "pull_request_target"},
            {"head_branch": "feat/x"},
            {"path": ".github/workflows/other.yml"},
            {"display_title": "PR Review"},
        ):
            with self.subTest(change=change):
                self.held(review(**change), [pipeline()], "did not complete successfully")

    def test_the_event_of_a_review_leads_to_the_pipeline_run_of_its_head(self):
        event = {"repository": {"full_name": REPO}, "workflow_run": review()}
        run = ci_resolver._source_run(event, REPO, FakeApi([pipeline()]))
        self.assertEqual((run["id"], run["head_sha"], run["woken_by_review"]), (9, HEAD, True))

    def test_a_review_of_an_older_head_wakes_the_merge_of_the_present_one(self):
        def pull(head, branch="feat/x", base="main", repo=REPO):
            return {"head": {"ref": branch, "sha": head, "repo": repo and {"full_name": repo}}, "base": {"ref": base}}

        now, others = "b" * 40, [pull("c" * 40, branch="feat/y"), pull("d" * 40, base="next"), pull("e" * 40, repo=None)]
        for pulls, head in (([pull(now)], now), ([*others, pull(now)], now), (others, HEAD), ([], HEAD)):
            with self.subTest(pulls=len(pulls)):
                api = FakeApi([pipeline(5, HEAD), pipeline(9, now)], pulls)
                event = {"repository": {"full_name": REPO}, "workflow_run": review(display_title=f"PR Review feat/x {HEAD}")}
                self.assertEqual(ci_resolver._source_run(event, REPO, api)["head_sha"], head)
                asked = "state=open&base=main&head=cdeust:feat%2Fx"
                self.assertEqual(api.paths[0], f"/repos/{REPO}/pulls?{asked}")

    def test_the_event_of_a_pipeline_is_its_own_source(self):
        event = {"repository": {"full_name": REPO}, "workflow_run": pipeline()}
        run = ci_resolver._source_run(event, REPO, FakeApi([pipeline()]))
        self.assertEqual((run["id"], run["woken_by_review"]), (9, False))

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
        caller = yaml.safe_load((WORKFLOWS / "pipeline-after-merge.yml").read_text())
        # The filter compares the name of the workflow, not the title of its run. No branch is left out: the runs of
        # the review are the default branch's.
        self.assertEqual(caller[True], {"workflow_run": {"workflows": ["Pipeline", "PR Review"], "types": ["completed"]}})
        self.assertEqual(yaml.safe_load((WORKFLOWS / "claude-review.yml").read_text())["name"], "PR Review")

    def test_the_two_conditions_let_the_same_events_in(self):
        engine = yaml.safe_load((WORKFLOWS / "pipeline-post-merge.yml").read_text())["jobs"]["resolve"]["if"]
        caller = yaml.safe_load((WORKFLOWS / "pipeline-after-merge.yml").read_text())["jobs"]["pipeline"]["if"]
        admitted = (
            """contains(fromJSON('["pull_request", "workflow_run"]'), github.event.workflow_run.event)"""
            " && github.event.workflow_run.conclusion == 'success'"
        )
        self.assertEqual(caller, admitted)
        self.assertEqual(engine, "github.event_name == 'workflow_run' && " + admitted)


if __name__ == "__main__":
    unittest.main()
