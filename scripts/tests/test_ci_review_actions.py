"""#635: a skipped Dependabot job must neither spend a round nor grant approval."""

from copy import deepcopy
from unittest import TestCase

from scripts import ci_review_actions as actions
from scripts import ci_review_budget as budget
from scripts.tests.test_ci_review_required import completed_jobs, resolver

REPO = "cdeust/ai-architect-mcp-codebase"
# Source: PR #629. The open state, main SHA and all review outcomes are synthetic.
HEAD = "e6c43a643fc4d0feecd46d669016f09382f8bafa"
MAIN = "a" * 40
BRANCH = "dependabot/github_actions/github-actions-e3d31c4c4c"
BOT = {"login": "dependabot[bot]", "type": "Bot"}
ORIGIN = {"full_name": REPO}
PREFIX = f"/repos/{REPO}"
SOURCE = {
    "name": "Pipeline", "path": ".github/workflows/pipeline.yml", "event": "pull_request",
    "id": 50289600481, "run_attempt": 1, "status": "completed", "conclusion": "success",
    "head_repository": ORIGIN, "repository": ORIGIN, "head_sha": HEAD, "head_branch": BRANCH,
    "pull_requests": [{"number": 629, "head": {"sha": HEAD}}],
}
PR = {
    "number": 629, "state": "open", "draft": False, "commits": 1, "changed_files": 2,
    "user": BOT, "head": {"sha": HEAD, "ref": BRANCH, "repo": ORIGIN},
    "base": {"ref": "main", "repo": ORIGIN}, "labels": [], "title": "Bump actions",
}
COMMIT = {
    "sha": HEAD, "author": BOT, "committer": {"login": "web-flow"}, "parents": [{}],
    "commit": {"verification": {"verified": True}},
    "files": [{"filename": f".github/workflows/{name}.yml", "status": "modified"}
              for name in ("claude-review", "release")],
}
SUCCESS = {"status": "completed", "conclusion": "success"}


def review(run_id):
    return {
        **SUCCESS, "path": ".github/workflows/claude-actions-review.yml", "event": "workflow_run",
        "repository": ORIGIN, "head_repository": ORIGIN, "head_sha": MAIN, "head_branch": "main",
        "id": run_id, "run_attempt": 1, "created_at": "2026-12-18T12:00:00Z",
        "display_title": f"Actions review #629 {HEAD} 50289600481.1",
    }


def jobs(run_id):
    def job(name, *steps):
        return {**SUCCESS, "run_id": run_id, "run_attempt": 1, "name": name, "head_sha": MAIN,
                "steps": [{**SUCCESS, "name": step} for step in steps]}

    return [job("Claude review budget"), job("Claude review", "PR Review"),
            job("Claude review verdict", "Verdict block")]


class API:
    def __init__(self):
        self.commit = deepcopy(COMMIT)
        self.pr = deepcopy(PR)
        self.run = review(7)
        self.jobs = jobs(7)

    def request(self, method, path):
        if method != "GET":
            raise AssertionError(method)
        return {
            f"{PREFIX}/actions/runs/50289600481": SOURCE,
            f"{PREFIX}/commits/{HEAD}": self.commit,
            f"{PREFIX}/pulls/629": self.pr,
            f"{PREFIX}/actions/runs/7": self.run,
        }[path]

    def records(self, path, key):
        if path == f"{PREFIX}/actions/runs/50289600481/jobs?filter=all" and key == "jobs":
            return [{**job, "id": i, "head_sha": HEAD, "run_id": SOURCE["id"], "run_attempt": 1}
                    for i, job in enumerate(completed_jobs(), 1)]
        if path == f"{PREFIX}/actions/runs/7/attempts/1/jobs" and key == "jobs":
            return self.jobs
        raise AssertionError((path, key))


class ActionsReviewTests(TestCase):
    def setUp(self):
        self.api = API()
        event = {"repository": ORIGIN, "workflow_run": SOURCE}
        self.source = resolver()["_source_run"](event, REPO, self.api)
        self.request = actions.admit(REPO, self.source, self.api)

    def test_exact_head_and_attempt_bind_even_a_review_of_the_review_workflow(self):
        self.assertEqual(self.request.title, self.api.run["display_title"])
        row = actions.receipt(self.request, 7, self.api)
        self.assertEqual(row["verdict"], "block")
        self.assertEqual(row["head_sha"], HEAD)
        self.assertNotEqual(row["head_sha"], MAIN)
        self.api.jobs[2]["steps"][0]["name"] = "Verdict approve"
        self.assertEqual(actions.receipt(self.request, 7, self.api)["verdict"], "approve")

    def test_wrong_pipeline_and_ambiguous_association_are_held(self):
        for delta in ({"head_repository": {"full_name": "fork/repo"}}, {"event": "push"},
                      {"path": "other"}, {"run_attempt": True}, {"head_branch": "main"},
                      {"reduced_matrix": True}, {"conclusion": "failure"}, {"pull_requests": []},
                      {"pull_requests": SOURCE["pull_requests"] * 2}, {"head_sha": MAIN}):
            with self.subTest(delta=delta), self.assertRaises(actions.Refused):
                actions.admit(REPO, {**self.source, **delta}, self.api)

    def test_missing_trust_or_partial_files_cannot_admit_a_review(self):
        for delta in ({"draft": True}, {"state": "closed"}, {"commits": 2}, {"changed_files": 3},
                      {"labels": [{"name": "hold"}]}, {"title": "Do Not Merge"},
                      {"head": {**PR["head"], "sha": MAIN}}, {"user": {**BOT, "type": "User"}},
                      {"base": {**PR["base"], "ref": "release"}}):
            self.api.pr = {**PR, **delta}
            with self.subTest(delta=delta), self.assertRaises(actions.Refused):
                actions.admit(REPO, self.source, self.api)

    def test_commit_and_all_paths_are_verified_on_the_immutable_head(self):
        row = COMMIT["files"][0]
        for delta in ({"sha": MAIN}, {"committer": {"login": "writer"}},
                      {"author": {**BOT, "login": "other[bot]"}},
                      {"commit": {"verification": {"verified": False}}},
                      {"files": [row, row]}, {"files": [row, {**row, "filename": "Cargo.lock"}]},
                      {"files": [row, {**COMMIT["files"][1], "previous_filename": "other"}]}):
            self.api.commit = {**COMMIT, **delta}
            with self.subTest(delta=delta), self.assertRaises(actions.Refused):
                actions.admit(REPO, self.source, self.api)

    def test_unrelated_or_replayed_review_is_held(self):
        for delta in ({"head_branch": BRANCH}, {"event": "pull_request"}, {"path": "other"},
                      {"conclusion": "failure"}, {"id": 8}, {"run_attempt": 2}):
            self.api.run = {**review(7), **delta}
            with self.subTest(delta=delta), self.assertRaises(actions.Refused):
                actions.receipt(self.request, 7, self.api)
        self.api.run = review(7)
        for delta in ({"pipeline": 8}, {"attempt": 2}, {"head": MAIN}, {"number": 7}):
            with self.subTest(delta=delta), self.assertRaises(actions.Refused):
                actions.receipt(self.request._replace(**delta), 7, self.api)

    def test_skipped_model_or_mixed_jobs_never_produce_a_receipt(self):
        for delta in ({"run_id": 8}, {"head_sha": HEAD}, {"run_attempt": 2},
                      {"conclusion": "skipped", "steps": []},
                      {"steps": [{**SUCCESS, "name": "PR Review", "conclusion": "skipped"}]}):
            self.api.jobs = jobs(7)
            self.api.jobs[1].update(delta)
            with self.subTest(delta=delta), self.assertRaises(actions.Refused):
                actions.receipt(self.request, 7, self.api)
        self.api.jobs = jobs(7)
        self.api.jobs[2]["steps"].append({**SUCCESS, "name": "Verdict approve"})
        with self.assertRaises(actions.Refused):
            actions.receipt(self.request, 7, self.api)

    def test_new_and_existing_receipts_share_the_original_budget(self):
        earlier = [{"id": i, "head_sha": MAIN, "created_at": "2026-12-17T12:00:00Z"}
                   for i in (4, 5)]
        history = [*earlier, actions.receipt(self.request, 7, self.api)]
        result = budget.decide(history, [])
        self.assertEqual(result["reviewed_sha"], HEAD)
        self.assertEqual(result["skip"], "true")
        self.assertEqual(budget.decide(history, ["claude-rereview"])["skip"], "false")
