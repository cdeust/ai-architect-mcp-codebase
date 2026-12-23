"""The Claude review verdict of the exact head decides the merge (ADR-1121), read from the runs of the default
branch's file and from no comment (ADR-0065)."""

from itertools import product
from pathlib import Path
from types import SimpleNamespace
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
BASE = "c" * 40  # where the head leaves main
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
        "display_title": f"PR Review {branch} {head}", "created_at": "2026-12-02T00:00:00Z", "run_attempt": 1,
        "run_started_at": f"2026-12-02T00:00:00.{run_id:06d}Z",
    }
    return {**row, **changes}


def job(name, conclusion="success", attempt=1):
    return {"name": name, "conclusion": conclusion, "run_attempt": attempt, "steps": []}


def passed_over(attempt=1):
    """The jobs of a run whose budget admits no review: past the cap, or a head that has its review."""
    names = ("Claude review input", "Claude review (${{ matrix.part }} of ${{ strategy.job-total }})", RAW)
    return [job("Claude review budget", attempt=attempt), *(job(name, "skipped", attempt) for name in names)]


# GitHub leaves the name of a job it skips as it is written.
RAW = "Claude review verdict of the diff from ${{ needs.input.outputs.base }}"
NO_VERDICT = "the last Claude review of this head gave no verdict, run it again"
OTHER_BASE = "the last Claude review of this head read it from another base, run it again"


def verdict_job(*said, attempt=1, name=None, base=BASE):
    """The job `publish` of a review whose steps ended in success for the verdicts said, and were skipped for others."""
    name = name or f"Claude review verdict of the diff from {base}"
    steps = [{"name": "Publish the review", "conclusion": "success"}]
    steps += [
        {"name": f"Verdict {word}", "conclusion": "success" if word in said else "skipped"} for word in ("approve", "block")
    ]
    return {"name": name, "conclusion": "success", "run_attempt": attempt, "steps": steps}


class FakeApi:
    """The runs of the review and their jobs; any other endpoint fails the test, a list of comments first of all."""

    def __init__(self, runs, jobs):
        self.runs, self.jobs, self.searches, self.read = runs, jobs, [], []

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
        self.read.append(int(url.path.split("/")[-2]))
        return iter(self.jobs.get(self.read[-1], []))


class ReviewDictatesMergeTests(unittest.TestCase):
    def check(self, runs, jobs):
        api = FakeApi(runs, jobs)
        resolver()["_review_approves"](PR, HEAD, REPO, api, SimpleNamespace(start={HEAD: BASE}.get))
        return api

    def held(self, runs, jobs, fragment, start=BASE):
        ns, git = resolver(), SimpleNamespace(start={HEAD: start}.get)
        with self.assertRaises(ns["PostMergeError"]) as caught:
            ns["_review_approves"](PR, HEAD, REPO, FakeApi(runs, jobs), git)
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
        asleep = {**job("Claude review verdict"), "steps": None}
        budget, writer = job("Claude review budget"), job("Claude review input")
        for name, jobs in {
            "nothing ran": [],
            "the budget failed": [job("Claude review budget", "failure"), *passed_over()[1:]],
            "the writer of the input failed": [budget, job("Claude review input", "failure"), job(RAW, "skipped")],
            "a session failed": [budget, writer, job("Claude review (1 of 1)", "failure"), job(RAW, "skipped")],
            "it published nothing": [budget, writer, verdict_job()],
            "its steps are unknown": [budget, writer, asleep],
            "a session names itself": [budget, writer, verdict_job("approve", name="Claude review (1 of 1)")],
        }.items():
            with self.subTest(name):
                self.held([run()], {100: jobs}, NO_VERDICT)

    def test_a_run_passed_over_on_purpose_says_nothing(self):
        fork = [job("Claude review budget", "skipped"), *passed_over()[1:]]
        for name, jobs in {"by its budget": passed_over(), "asked by a fork": fork}.items():
            with self.subTest(name):
                self.held([run()], {100: jobs}, "no Claude review ran")
                self.check([run(100), run(101)], {100: [verdict_job("approve")], 101: jobs})
                self.held([run(100), run(101)], {100: [verdict_job("block")], 101: jobs}, "verdict is block")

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

    def test_the_last_review_decides_and_no_older_one_stands_in_for_it(self):
        jobs = {100: [verdict_job("approve")], 101: [verdict_job("block")], 102: passed_over()}
        self.held([run(100), run(101), run(102)], jobs, "verdict is block")
        jobs[103] = [verdict_job("approve")]
        self.check([run(103), run(100), run(101), run(102)], jobs)
        jobs[104] = [job("Claude review budget"), job("Claude review input", "failure")]
        self.held([run(103), run(100), run(104), run(101), run(102)], jobs, NO_VERDICT)

    def test_any_number_of_runs_after_an_approval_leaves_it_or_takes_its_place(self):
        for count in (1, 40):
            later = [run(200 + n) for n in range(count)]
            over = {row["id"]: passed_over() for row in later}
            jobs = {100: [verdict_job("approve")], **over}
            with self.subTest(count=count):
                self.check([run(100), *later], jobs)
                for place in (0, count - 1):
                    self.held([run(100), *later], {**jobs, 200 + place: []}, NO_VERDICT)

    def test_an_older_run_that_was_started_again_counts_beside_the_last_one(self):
        again = run(100, run_attempt=2, run_started_at="2026-12-03T00:00:00Z")
        first, second = [verdict_job("approve")], [verdict_job("block")]
        self.held([again, run(101)], {100: [*second, verdict_job("approve", attempt=2)], 101: second}, "verdict is block")
        self.held([again, run(101)], {100: [*first, verdict_job("block", attempt=2)], 101: first}, "verdict is block")
        self.check([again, run(101)], {100: [*second, verdict_job("approve", attempt=2)], 101: first})
        # Both must give a verdict, and on the diff the merge has.
        for jobs, why in (([], NO_VERDICT), ([verdict_job("approve", attempt=2, base="d" * 40)], OTHER_BASE)):
            self.held([again, run(101)], {100: [*first, *jobs], 101: first}, why)
        self.held([again, run(101)], {100: [verdict_job("approve", attempt=2)], 101: []}, NO_VERDICT)
        api = self.check([again, run(101)], {100: [*first, *passed_over(attempt=2)], 101: first})
        self.assertEqual(sorted(api.read), [100, 101], "the jobs of a run are asked for once")

    def test_the_last_attempt_of_a_run_decides(self):
        first, second = verdict_job("approve"), verdict_job("block", attempt=2)
        again = run(run_attempt=2)
        self.held([again], {100: [first, second]}, "verdict is block")
        self.held([again], {100: [second, first]}, "verdict is block")
        # The second attempt gave none: GitHub skipped the job, or cancelled the run before it was there.
        self.held([again], {100: [first, job("Claude review budget"), job(RAW, "skipped", 2)]}, NO_VERDICT)
        self.held([again], {100: [first, job("Claude review budget", "cancelled", 2)]}, NO_VERDICT)

    def test_two_verdicts_at_once_are_none(self):
        self.held([run()], {100: [verdict_job("approve", "block")]}, NO_VERDICT)

    def test_a_verdict_on_another_diff_of_this_head_does_not_count(self):
        # The pull request went to a branch that holds most of it while its review was made, then back to main.
        other = "d" * 40
        self.held([run()], {100: [verdict_job("approve", base=other)]}, OTHER_BASE)
        self.held([run()], {100: [verdict_job("approve")]}, OTHER_BASE, start=other)
        for name in ("Claude review verdict", RAW, f"Claude review verdict of the diff from {BASE} {BASE}"):
            with self.subTest(name=name):
                self.held([run()], {100: [verdict_job("approve", name=name)]}, OTHER_BASE)
        self.held([run(100), run(101)], {100: [verdict_job("approve")], 101: [verdict_job("approve", base=other)]}, OTHER_BASE)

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

    def test_the_decisions_are_tables_and_the_merge_has_one_row(self):
        ns = resolver()
        rows = {facts: ns["_review_hold"](*facts) for facts in product((False, True), repeat=5)}
        self.assertEqual([facts for facts, why in rows.items() if not why], [(False, True, True, True, True)])
        for facts, why in rows.items():
            running, made, answered, same_base, approves = facts
            said = [
                (running, "has not ended"), (not made, "no Claude review ran"), (not answered, NO_VERDICT),
                (not same_base, OTHER_BASE), (not approves, "verdict is block"),
            ]
            expected = next((words for told, words in said if told), "")
            with self.subTest(facts=facts):
                self.assertIn(expected, why)
                self.assertTrue(not why or why.startswith("merge held: "))
        over = [facts for facts in product((False, True), repeat=3) if ns["_passed_over"](*facts)]
        self.assertEqual(over, [(False, True, True), (True, False, False), (True, False, True), (True, True, False), (True,) * 3])

    def test_the_jobs_read_are_those_of_the_review(self):
        ns, flow = resolver(), (ROOT / ".github/workflows/claude-review.yml").read_text()
        for name in (ns["BUDGET_JOB"], ns["INPUT_JOB"], RAW):
            self.assertIn(f"    name: {name}\n", flow)
        filled = RAW.replace("${{ needs.input.outputs.base }}", BASE)
        self.assertEqual(ns["VERDICT_BASE"].fullmatch(filled)[1], BASE)
        self.assertIn("      base: ${{ steps.diff.outputs.base }}\n", flow)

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
