"""The Claude review verdict of the exact head decides the merge (ADR-1121), read from the runs of the default
branch's file and from no comment (ADR-0064)."""

from itertools import product
from pathlib import Path
from urllib.parse import parse_qs, urlsplit
import importlib.util
import textwrap
import unittest

ROOT = Path(__file__).resolve().parents[2]
HEAD = "a" * 40
OLD_HEAD = "b" * 40
BRANCH = "feat/x"
REPO = "cdeust/ai-architect-mcp-codebase"
CREATED = "2026-12-01T00:00:00Z"
PR = {"number": 7, "created_at": CREATED, "head": {"ref": BRANCH, "sha": HEAD}}


def resolver():
    text = (ROOT / ".github/workflows/pipeline-post-merge.yml").read_text()
    source = text.split("          python3 -I - <<'PY'\n", 1)[1].split("\n          PY", 1)[0]
    namespace = {"__name__": "resolver_test"}
    exec(compile(textwrap.dedent(source), "trusted_resolver", "exec"), namespace)
    return namespace


def run(run_id=100, head=HEAD, branch=BRANCH, **changes):
    row = {
        "id": run_id, "event": "workflow_run", "status": "completed", "conclusion": "success", "head_branch": "main",
        "head_sha": "f" * 40, "path": ".github/workflows/claude-review.yml", "name": f"PR Review {branch} {head}",
        "display_title": f"PR Review {branch} {head}", "created_at": "2026-12-02T00:00:00Z",
    }
    return {**row, **changes}


def verdict_job(*said, attempt=1, name="Claude review verdict"):
    """The job `publish` of a review whose steps ended in success for the verdicts said, and were skipped for others."""
    steps = [{"name": "Publish the review", "conclusion": "success"}]
    steps += [
        {"name": f"Verdict {word}", "conclusion": "success" if word in said else "skipped"} for word in ("approve", "block")
    ]
    return {"name": name, "run_attempt": attempt, "steps": steps}


class FakeApi:
    """The runs of the review and their jobs; any other endpoint fails the test, a list of comments first of all."""

    def __init__(self, runs, jobs):
        self.runs, self.jobs, self.searches = runs, jobs, []

    def records(self, path, key=None):
        url = urlsplit(path)
        asked = {name: values[0] for name, values in parse_qs(url.query).items()}
        if url.path.endswith("/actions/workflows/claude-review.yml/runs"):
            self.searches.append(asked["created"])
            assert (asked["event"], asked["branch"]) == ("workflow_run", "main")
            until = asked["created"].split("..")[1]
            rows = [row for row in self.runs if until == "*" or row["created_at"] <= until]
            return iter(sorted(rows, key=lambda row: row["created_at"], reverse=True)[:1000])
        assert url.path.endswith("/jobs") and asked["filter"] == "all", path
        return iter(self.jobs.get(int(url.path.split("/")[-2]), []))


class ReviewDictatesMergeTests(unittest.TestCase):
    def check(self, runs, jobs):
        api = FakeApi(runs, jobs)
        resolver()["_review_approves"](PR, HEAD, REPO, api)
        return api

    def held(self, runs, jobs, fragment):
        ns = resolver()
        with self.assertRaises(ns["PostMergeError"]) as caught:
            ns["_review_approves"](PR, HEAD, REPO, FakeApi(runs, jobs))
        self.assertIn(fragment, str(caught.exception))

    def test_approve_on_this_head_allows_the_merge(self):
        self.check([run()], {100: [verdict_job("approve")]})

    def test_block_holds_the_merge(self):
        self.held([run()], {100: [verdict_job("block")]}, "verdict is block")

    def test_no_review_of_this_head_holds_the_merge(self):
        approve = {100: [verdict_job("approve")]}
        self.held([], {}, "no Claude review ran")
        self.held([run(head=OLD_HEAD)], approve, "no Claude review ran")
        self.held([run(branch="another")], approve, "no Claude review ran")

    def test_a_run_that_made_no_review_cannot_approve(self):
        # Past the cap the later jobs are skipped but the run still succeeds; a session failed; nothing was published.
        skipped = {"name": "Claude review verdict", "run_attempt": 1, "steps": []}
        for jobs in ([], [skipped], [verdict_job()], [{**skipped, "steps": None}], [verdict_job("approve", name="Claude review (1 of 1)")]):
            with self.subTest(jobs=jobs):
                self.held([run()], {100: jobs}, "no Claude review ran")

    def test_no_run_a_pull_request_can_make_approves(self):
        for change in (
            {"event": "pull_request"},
            {"head_branch": BRANCH},
            {"path": ".github/workflows/other.yml"},
            {"display_title": f"PR Review {BRANCH} {HEAD}\n"},
            {"display_title": f"PR Review of {BRANCH} {HEAD}"},
            {"display_title": None},
        ):
            with self.subTest(change=change):
                self.held([run(**change)], {100: [verdict_job("approve")]}, "no Claude review ran")

    def test_the_last_run_that_gave_a_verdict_decides(self):
        jobs = {100: [verdict_job("approve")], 101: [verdict_job("block")], 102: []}
        self.held([run(100), run(101), run(102)], jobs, "verdict is block")
        jobs[103] = [verdict_job("approve")]
        self.check([run(103), run(100), run(101), run(102)], jobs)

    def test_the_last_attempt_of_a_run_decides(self):
        first, second = verdict_job("approve"), verdict_job("block", attempt=2)
        self.held([run()], {100: [first, second]}, "verdict is block")
        self.held([run()], {100: [second, first]}, "verdict is block")

    def test_two_verdicts_at_once_are_none(self):
        self.held([run()], {100: [verdict_job("approve", "block")]}, "no Claude review ran")

    def test_a_review_of_this_head_that_has_not_ended_is_waited_for(self):
        jobs = {100: [verdict_job("approve")]}
        self.held([run(100), run(101, status="in_progress", conclusion=None)], jobs, "has not ended")
        self.check([run(100), run(101, head=OLD_HEAD, status="queued", conclusion=None)], jobs)

    def test_past_a_thousand_runs_the_search_goes_on(self):
        others = [
            run(1000 + n, branch="other", created_at=f"2026-12-03T00:{n % 3600 // 60:02d}:{n % 60:02d}Z") for n in range(2500)
        ]
        api = self.check([run(), *others], {100: [verdict_job("approve")]})
        self.assertEqual(api.searches[0], f"{CREATED}..*")
        self.assertGreater(len(api.searches), 2)

    def test_the_decision_is_a_table_of_three_facts_that_allows_one_row(self):
        hold = resolver()["_review_hold"]
        rows = {facts: hold(*facts) for facts in product((False, True), repeat=3)}
        self.assertEqual([facts for facts, why in rows.items() if not why], [(False, True, True)])
        for facts, why in rows.items():
            self.assertTrue(not why or why.startswith("merge held: "), facts)

    def test_merge_calls_the_review_gate_before_the_put(self):
        text = (ROOT / ".github/workflows/pipeline-post-merge.yml").read_text()
        body = text.split("def _merge_open_pr", 1)[1].split("def _confirm_pr_merge", 1)[0]
        self.assertLess(body.index("_review_approves("), body.index('"PUT"'))

    def test_no_comment_is_read(self):
        text = (ROOT / ".github/workflows/pipeline-post-merge.yml").read_text()
        source = text.split("          python3 -I - <<'PY'\n", 1)[1].split("\n          PY", 1)[0]
        self.assertNotIn("/comments", source)
        self.assertNotIn("claude[bot]", source)


class OneReadingTests(unittest.TestCase):
    """The resolver holds its own copy of what a review run is, since it runs without a checkout: the two agree."""

    def test_the_budget_and_the_resolver_know_the_same_runs(self):
        spec = importlib.util.spec_from_file_location("runs", ROOT / "scripts/ci_review_runs.py")
        runs = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(runs)
        reviewed = resolver()["_reviewed"]
        titles = (
            f"PR Review {BRANCH} {HEAD}", f"PR Review {BRANCH} {HEAD} ", f"PR Review {BRANCH}  {HEAD}", f"PR Review {HEAD}",
            f"PR Review {BRANCH} {HEAD}\n", f"PR review {BRANCH} {HEAD}", f"PR Review é/本 {HEAD}", "PR Review", "", None,
        )
        changes = [{}, {"event": "push"}, {"head_branch": "x"}, {"path": "x"}]
        for title, change in product(titles, changes):
            row = run(display_title=title, **change)
            with self.subTest(title=title, change=change):
                known = runs.bound_to("claude-review.yml", title) if runs.is_review("claude-review.yml", row) else None
                self.assertEqual(reviewed(row), known)


if __name__ == "__main__":
    unittest.main()
