"""The review's completion wakes the resolver too, so the merge does not depend on
which of the review and the Pipeline finishes first (ADR-1127)."""

from pathlib import Path
import textwrap
import unittest

import yaml

ROOT = Path(__file__).resolve().parents[2]
WORKFLOWS = ROOT / ".github/workflows"
REPO = "cdeust/ai-architect-mcp-codebase"
HEAD = "a" * 40


def resolver():
    text = (WORKFLOWS / "pipeline-post-merge.yml").read_text()
    source = text.split("          python3 -I - <<'PY'\n", 1)[1].split("\n          PY", 1)[0]
    namespace = {"__name__": "resolver_test"}
    exec(compile(textwrap.dedent(source), "trusted_resolver", "exec"), namespace)
    return namespace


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
    names = ["contract", "unit", "regression", "e2e", "merge"]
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
        return resolver()["_pipeline_of_review"](source, REPO, api), api

    def held(self, source, pipelines, message):
        ns = resolver()
        with self.assertRaises(ns["PostMergeError"]) as caught:
            ns["_pipeline_of_review"](source, REPO, FakeApi(pipelines))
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
        run = resolver()["_source_run"](event, REPO, FakeApi([pipeline()]))
        self.assertEqual((run["id"], run["head_sha"], run["woken_by_review"]), (9, HEAD, True))

    def test_a_review_of_an_older_head_wakes_the_merge_of_the_present_one(self):
        def pull(head, branch="feat/x", base="main", repo=REPO):
            return {"head": {"ref": branch, "sha": head, "repo": repo and {"full_name": repo}}, "base": {"ref": base}}

        now, others = "b" * 40, [pull("c" * 40, branch="feat/y"), pull("d" * 40, base="next"), pull("e" * 40, repo=None)]
        for pulls, head in (([pull(now)], now), ([*others, pull(now)], now), (others, HEAD), ([], HEAD)):
            with self.subTest(pulls=len(pulls)):
                api = FakeApi([pipeline(5, HEAD), pipeline(9, now)], pulls)
                event = {"repository": {"full_name": REPO}, "workflow_run": review(display_title=f"PR Review feat/x {HEAD}")}
                self.assertEqual(resolver()["_source_run"](event, REPO, api)["head_sha"], head)
                asked = "state=open&base=main&head=cdeust:feat%2Fx"
                self.assertEqual(api.paths[0], f"/repos/{REPO}/pulls?{asked}")

    def test_the_event_of_a_pipeline_is_its_own_source(self):
        event = {"repository": {"full_name": REPO}, "workflow_run": pipeline()}
        run = resolver()["_source_run"](event, REPO, FakeApi([pipeline()]))
        self.assertEqual((run["id"], run["woken_by_review"]), (9, False))

    def test_a_pr_merged_before_the_review_ended_is_not_tested_twice(self):
        text = (WORKFLOWS / "pipeline-post-merge.yml").read_text()
        body = text.split("def resolve(event", 1)[1].split("def main", 1)[0]
        held = body.split('run.get("woken_by_review")', 1)[1].split("return {", 2)[1]
        self.assertIn('"run_tests": "false"', held)
        self.assertLess(body.index('run.get("woken_by_review")'), body.index('"run_tests": "true"'))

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
