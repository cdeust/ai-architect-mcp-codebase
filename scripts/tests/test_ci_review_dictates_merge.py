"""The Claude review verdict of the exact head decides the merge (ADR-1121)."""

from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import ci_resolver  # noqa: E402
HEAD = "a" * 40
OLD_HEAD = "b" * 40
REPO = "cdeust/ai-architect-mcp-codebase"


def resolver():
    return vars(ci_resolver)


class FakeApi:
    """runs: workflow runs of the head; ran: run ids whose review step succeeded; events: what happened to the pull
    request."""

    def __init__(self, runs, comments, ran=(), events=()):
        self.runs, self.comments, self.ran, self.events = runs, comments, set(ran), events

    def records(self, path, key=None):
        if "claude-review.yml/runs" in path:
            return self.runs
        if path.endswith("/jobs"):
            run_id = int(path.split("/runs/")[1].split("/")[0])
            outcome = "success" if run_id in self.ran else "skipped"
            steps = [
                {"name": "Checkout repository", "conclusion": "success"},
                {"name": "PR Review", "conclusion": outcome},
            ]
            return [{"name": "Claude review", "steps": steps}]
        return self.events if path == f"/repos/{REPO}/issues/7/events" else self.comments


def run(run_id=100, conclusion="success", sha=HEAD, created="2026-11-04T10:00:00Z"):
    return {"id": run_id, "head_sha": sha, "conclusion": conclusion, "created_at": created}


def comment(
    body, run_id=100, updated="2026-11-04T10:05:00Z", login="claude[bot]", kind="Bot"
):
    link = f"\n[View job run](https://github.com/{REPO}/actions/runs/{run_id})"
    return {
        "user": {"login": login, "type": kind},
        "body": body + link,
        "updated_at": updated,
    }


class ReviewDictatesMergeTests(unittest.TestCase):
    def check(self, runs, comments, ran=(100,), events=()):
        ns = resolver()
        ns["_review_approves"](7, HEAD, REPO, FakeApi(runs, comments, ran, events))

    def held(self, runs, comments, fragment, ran=(100,), events=()):
        ns = resolver()
        with self.assertRaises(ns["PostMergeError"]) as caught:
            ns["_review_approves"](7, HEAD, REPO, FakeApi(runs, comments, ran, events))
        self.assertIn(fragment, str(caught.exception))

    def test_a_review_of_the_change_to_another_base_approves_nothing(self):
        # The review read what the head changes in that branch. What the branch itself brings was shown to nobody.
        def event(name, at):
            return {"event": name, "created_at": f"2026-11-04T{at}Z"}

        approve = [comment("Verdict: approve")]
        for name in ("base_ref_changed", "automatic_base_change_succeeded", "base_ref_force_pushed"):
            for at in ("10:00:00", "10:00:01", "23:59:59"):
                with self.subTest(name=name, at=at):
                    events = [event(name, "09:00:00"), event(name, at), event("labeled", "09:30:00")]
                    self.held([run()], approve, "no Claude review ran", events=events)
            self.check([run()], approve, events=[event(name, "09:59:59"), event("labeled", "10:30:00")])
        # One that ran since then read the change to this base, and its verdict is the one that counts.
        later = run(101, created="2026-11-04T11:00:00Z")
        events = [event("base_ref_changed", "10:30:00")]
        self.held([run(), later], approve, "has not posted a verdict", ran=(100, 101), events=events)
        self.check([run(), later], [*approve, comment("Verdict: approve", 101)], ran=(100, 101), events=events)

    def test_approve_on_this_head_allows_the_merge(self):
        self.check([run()], [comment("Blockers: none.\n\nVerdict: approve")])

    def test_block_holds_the_merge(self):
        self.held([run()], [comment("Verdict: block")], "verdict is block")

    def test_no_review_run_holds_the_merge(self):
        self.held([], [comment("Verdict: approve")], "no Claude review ran")
        self.held([run(conclusion="failure")], [], "no Claude review ran")
        self.held([run(sha=OLD_HEAD)], [], "no Claude review ran")

    def test_a_run_that_skipped_the_review_cannot_approve(self):
        # Past the cap the review job is skipped but the run still succeeds.
        self.held(
            [run()], [comment("Verdict: approve")], "no Claude review ran", ran=()
        )

    def test_a_late_approve_of_an_older_head_cannot_merge_a_newer_head(self):
        # Head C (run 100) blocked; the slower review of head B (run 90) approves later.
        block = comment("Verdict: block", run_id=100, updated="2026-11-04T10:05:00Z")
        late = comment("Verdict: approve", run_id=90, updated="2026-11-04T10:09:00Z")
        self.held([run()], [block, late], "verdict is block")

    def test_a_late_approve_of_an_older_head_is_no_verdict_at_all(self):
        late = comment("Verdict: approve", run_id=90)
        self.held([run()], [late], "has not posted a verdict")

    def test_a_run_id_is_matched_whole_not_as_a_prefix(self):
        self.held(
            [run(12)],
            [comment("Verdict: approve", run_id=123)],
            "has not posted",
            ran=(12,),
        )

    def test_only_claude_bot_can_approve(self):
        for login, kind in (("someone", "User"), ("claude[bot]", "User"), ("github-actions[bot]", "Bot")):
            with self.subTest(login=login, kind=kind):
                forged = comment("Verdict: approve", login=login, kind=kind)
                self.held([run()], [forged], "has not posted a verdict")

    def test_the_latest_verdict_of_the_head_wins(self):
        approve = comment("Verdict: approve", updated="2026-11-04T10:05:00Z")
        block = comment("Verdict: block", updated="2026-11-04T10:09:00Z")
        self.held([run()], [approve, block], "verdict is block")
        later = comment("Verdict: approve", updated="2026-11-04T10:12:00Z")
        self.check([run()], [block, later])

    def test_a_verdict_inside_a_sentence_is_not_a_verdict(self):
        self.held(
            [run()], [comment("write Verdict: approve at the end")], "has not posted"
        )

    def test_merge_calls_the_review_gate_before_the_put(self):
        text = (ROOT / "scripts/ci_resolver.py").read_text()
        body = text.split("def _merge_open_pr", 1)[1].split("def _confirm_pr_merge", 1)[
            0
        ]
        self.assertLess(body.index("_review_approves("), body.index('"PUT"'))


if __name__ == "__main__":
    unittest.main()
