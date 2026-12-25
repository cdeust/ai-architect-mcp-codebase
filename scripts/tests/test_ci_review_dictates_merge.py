"""The Claude review verdict of the exact head decides the merge (ADR-1121), read from the runs of the default
branch's file and from no comment (ADR-0065)."""

from itertools import product
from pathlib import Path
from types import SimpleNamespace
from urllib.parse import parse_qs, urlsplit
import sys
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from ci_decisions import section_of  # noqa: E402
from ci_github import PostMergeError  # noqa: E402
from ci_steps import WORDS, Held, step  # noqa: E402
import ci_review_gate as gate  # noqa: E402

HEAD = "a" * 40
OLD_HEAD = "b" * 40
BRANCH = "feat/x"
REPO = "cdeust/ai-architect-mcp-codebase"
BASE = "c" * 40  # where the head leaves main
PR = {"number": 7, "head": {"ref": BRANCH, "sha": HEAD}, "base": {"repo": {"full_name": REPO}}}


def run(run_id=100, head=HEAD, branch=BRANCH, **changes):
    row = {
        "id": run_id, "event": "workflow_run", "status": "completed", "conclusion": "success", "head_branch": "main",
        "head_sha": "f" * 40, "path": ".github/workflows/claude-review.yml", "name": f"PR Review {branch} {head}",
        "display_title": f"PR Review {branch} {head}", "run_attempt": 1,
        "run_started_at": f"2026-12-02T00:{run_id // 60 % 60:02d}:{run_id % 60:02d}Z",
    }
    return {**row, **changes}


def asking(run_id, **changes):
    """A run of claude-review-request.yml: GitHub files it under the pull request."""
    row = {
        "id": run_id, "event": "pull_request", "status": "completed", "head_sha": HEAD, "head_branch": BRANCH, "run_attempt": 1,
        "head_repository": {"full_name": REPO}, "run_started_at": f"2026-12-02T01:{run_id // 60 % 60:02d}:{run_id % 60:02d}Z",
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
    """The runs of the review, their jobs and when their attempts started; any other endpoint fails the test, a list of
    comments first of all. Each run left an artifact named after pull request 7, but those of `left`, which says what
    the others left. `requests` are the runs that asked for a review of the head."""

    def __init__(self, runs, jobs, started=None, left=None, requests=()):
        self.runs, self.jobs, self.asked, self.read = {row["id"]: row for row in runs}, jobs, [], []
        self.requests = requests
        self.started, self.left = started or {}, {**dict.fromkeys(self.runs, "claude-review-of-7"), **(left or {})}

    def request(self, method, path):
        run_id, _, attempt = path.partition("/actions/runs/")[2].partition("/attempts/")
        assert method == "GET" and run_id, path
        if not attempt:
            self.asked.append(int(run_id))
            return self.runs[int(run_id)]
        return {"run_started_at": self.started[int(run_id), int(attempt)]}

    def records(self, path, key=None):
        url = urlsplit(path)
        asked = {name: values[0] for name, values in parse_qs(url.query).items()}
        if url.path.endswith("/actions/workflows/claude-review-request.yml/runs"):
            self.asked.append("requests")
            assert (asked["event"], asked["head_sha"]) == ("pull_request", HEAD)
            return iter(self.requests)
        if url.path.endswith("/actions/artifacts"):
            self.asked.append(asked["name"])
            return iter([{"workflow_run": {"id": run_id}} for run_id, name in self.left.items() if name == asked["name"]])
        assert url.path.endswith("/jobs") and asked["filter"] == "all", path
        self.read.append(int(url.path.split("/")[-2]))
        return iter(self.jobs.get(self.read[-1], []))


class ReviewDictatesMergeTests(unittest.TestCase):
    def check(self, runs, jobs, started=None):
        api = FakeApi(runs, jobs, started)
        gate.review_approves(PR, HEAD, api, SimpleNamespace(start={HEAD: BASE}.get))
        return api

    def held(self, runs, jobs, fragment, start=BASE, started=None):
        git = SimpleNamespace(start={HEAD: start}.get)
        with self.assertRaises(Held) as caught:
            gate.review_approves(PR, HEAD, FakeApi(runs, jobs, started), git)
        self.assertIn(fragment, str(caught.exception))

    def hold_of(self, api):
        """Why the review holds the merge, empty when it does not."""
        try:
            gate.review_approves(PR, HEAD, api, SimpleNamespace(start={HEAD: BASE}.get))
        except Held as hold:
            return str(hold)
        return ""

    def test_approve_on_this_head_allows_the_merge(self):
        self.check([run()], {100: [verdict_job("approve")]})

    def test_block_holds_the_merge(self):
        self.held([run()], {100: [verdict_job("block")]}, "verdict is block")

    def test_no_review_of_this_head_holds_the_merge(self):
        approve = {100: [verdict_job("approve")]}
        self.held([], {}, "no Claude review ran")
        self.held([run(head=OLD_HEAD)], approve, "no Claude review ran")
        self.held([run(branch="another")], approve, "no Claude review ran")

    def test_who_needs_a_new_head_is_told_what_to_do_once_the_reviews_are_spent(self):
        """An approval is of one head, and a pull request has three reviews."""
        spent = (
            ". When the three reviews of this pull request are spent, its commits go to a new branch and a new pull "
            "request, or the label claude-rereview asks for one more review"
        )
        unmade = (
            "merge held: no Claude review ran on this head. The run of its request (claude-review-request.yml) says why. "
            "A pull request that was turned to main after it was opened has none: merge main into the branch, or push to it"
        )
        says_none = (
            "merge held: GitHub does not say which pull request the Pipeline of this head tested, since that Pipeline "
            "called a workflow that is not of its own commit, or none. Push to the branch: the run of its new head and "
            "its review start the merge again"
        )
        with self.assertRaises(Held) as caught:
            gate.review_approves(PR, HEAD, FakeApi([], {}), SimpleNamespace(start={HEAD: BASE}.get))
        self.assertEqual(str(caught.exception), unmade + spent)
        facts = {"is_there": False, "completed": True, "succeeded": True, "one_is_unnamed": True, "unnamed_goes_on": False}
        with self.assertRaises(Held) as caught:
            step("tested_run", "pipeline", **facts)
        self.assertEqual(str(caught.exception), says_none + spent)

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
        started = {(100, 1): "2026-12-02T00:00:00Z"}
        api = self.check([again, run(101)], {100: [*first, *passed_over(attempt=2)], 101: first}, started)
        self.assertEqual(sorted(api.read), [100, 101], "the jobs of a run are asked for once")

    def test_the_last_attempt_of_a_run_decides(self):
        first, second = verdict_job("approve"), verdict_job("block", attempt=2)
        again = run(run_attempt=2)
        self.held([again], {100: [first, second]}, "verdict is block")
        self.held([again], {100: [second, first]}, "verdict is block")
        # The second attempt gave none: GitHub skipped the job, or cancelled the run before it was there.
        self.held([again], {100: [first, job("Claude review budget"), job(RAW, "skipped", 2)]}, NO_VERDICT)
        self.held([again], {100: [first, job("Claude review budget", "cancelled", 2)]}, NO_VERDICT)

    def test_an_attempt_passed_over_leaves_what_the_run_said_before(self):
        # Run 100 approves and run 101, asked with the label, blocks. The label is taken off and 101 is started again:
        # its budget finds a head already reviewed.
        again = run(101, run_attempt=2, run_started_at="2026-12-03T00:00:00Z")
        started = {(101, 1): "2026-12-02T01:00:00Z", (101, 2): "2026-12-02T02:00:00Z"}
        approve, block, over = [verdict_job("approve")], [verdict_job("block")], passed_over(attempt=2)
        fork = [job("Claude review budget", "skipped", 2)]
        for name, last in {"by its budget": over, "asked by a fork": fork}.items():
            with self.subTest(name):
                self.held([run(100), again], {100: approve, 101: [*block, *last]}, "verdict is block", started=started)
                self.held([run(100), again], {100: approve, 101: [*last, *block]}, "verdict is block", started=started)
                self.check([run(100), again], {100: block, 101: [*approve, *last]}, started)
        # What stands is the attempt before: its verdict, the diff it read, and that it gave none.
        other = [verdict_job("approve", base="d" * 40)]
        self.held([run(100), again], {100: approve, 101: [*other, *over]}, OTHER_BASE, started=started)
        failed = [job("Claude review budget"), job("Claude review input", "failure")]
        self.held([run(100), again], {100: approve, 101: [*failed, *over]}, NO_VERDICT, started=started)
        # Started again and reviewed again, it says the last thing; and none made is none.
        self.check([run(100), again], {100: approve, 101: [*block, verdict_job("approve", attempt=2)]})
        self.check([run(100), again], {100: approve, 101: [*passed_over(), *over]})
        self.held([again], {101: [*passed_over(), *over]}, "no Claude review ran")

    def test_any_number_of_attempts_passed_over_leaves_the_last_review(self):
        for count in (1, 40):
            again = run(101, run_attempt=count + 1, run_started_at="2026-12-03T00:00:00Z")
            started = {(101, 1): "2026-12-02T01:00:00Z"}
            over = [one for n in range(count) for one in passed_over(attempt=n + 2)]
            with self.subTest(count=count):
                jobs = {100: [verdict_job("approve")], 101: [verdict_job("block"), *over]}
                self.held([run(100), again], jobs, "verdict is block", started=started)

    def test_the_review_started_last_is_not_the_run_started_last(self):
        # Run 101 approves; run 100 is started again and blocks; then 101 is started again and passed over.
        older = run(100, run_attempt=2, run_started_at="2026-12-03T00:00:00Z")
        newer = run(101, run_attempt=2, run_started_at="2026-12-04T00:00:00Z")
        started = {(101, 1): "2026-12-02T01:00:00Z"}
        approve, over = [verdict_job("approve")], passed_over(attempt=2)
        jobs = {100: [*approve, verdict_job("block", attempt=2)], 101: [*approve, *over]}
        self.held([older, newer], jobs, "verdict is block", started=started)
        # Run 100 blocked before run 101 approved: starting it again only to be passed over does not make it the last.
        self.check([older, run(101)], {100: [verdict_job("block"), *over], 101: approve}, {(100, 1): "2026-12-02T00:00:00Z"})

    def test_an_attempt_that_starts_while_the_runs_are_read_is_no_approval(self):
        # The run had ended when GitHub listed it, and was started again before its jobs were read.
        jobs = [verdict_job("approve"), job("Claude review budget", None, 2)]
        self.held([run()], {100: jobs}, NO_VERDICT, started={(100, 2): "2026-12-03T00:00:00Z"})

    def test_the_runs_older_than_the_last_review_are_not_read(self):
        runs = [run(200 + n) for n in range(40)]
        self.assertEqual(self.check(runs, {239: [verdict_job("approve")]}).read, [239])
        # Nor those older than the last review of another head, whose budget listed them too.
        minutes = {200 + n: f"2026-12-02T01:{n:02d}:00Z" for n in range(40)}
        runs = [run(one, head=HEAD if one == 200 else OLD_HEAD, run_started_at=at) for one, at in minutes.items()]
        budget = {**job("Claude review budget"), "started_at": minutes[239]}
        jobs = {200: [verdict_job("approve")], 239: [budget, verdict_job("approve")]}
        self.assertEqual(self.check(runs, jobs).read, [200, 239])

    def merges(self, history, heads=None):
        """Whether the resolver merges after these attempts, one a minute: each a run, whether all its jobs ran or one
        session again, and what it said. `heads` names the runs that reviewed another head."""
        jobs, started, listed = {}, {}, {}
        for minute, (run_id, again, did) in enumerate(history):
            attempt = sum(1 for known, _ in started if known == run_id) + 1
            started[run_id, attempt] = f"2026-12-02T00:{minute:02d}:00Z"
            if not again:
                listed[run_id] = f"2026-12-02T00:{minute:02d}:09Z"
            made = [{**job("Claude review budget", attempt=attempt), "started_at": listed[run_id]}]
            made += {"over": passed_over(attempt)[1:], "none": []}.get(did, [verdict_job(did, attempt=attempt)])
            jobs.setdefault(run_id, []).extend(made)
        newest = dict(sorted(started))  # the number of the last attempt of each run
        rows = [
            run(one, head=(heads or {}).get(one, HEAD), run_attempt=n, run_started_at=started[one, n]) for one, n in newest.items()
        ]
        try:
            gate.review_approves(PR, HEAD, FakeApi(rows, jobs, started), SimpleNamespace(start={HEAD: BASE}.get))
        except Held:
            return False
        return True

    @staticmethod
    def expected(history, heads=None):
        """The merge, from the whole history: the last review of each run, but those a later budget had listed."""
        last, budget = {}, {}
        for moment, (run_id, again, did) in enumerate(history):
            budget[run_id] = budget[run_id] if again else moment
            if did != "over":
                last[run_id] = moment, budget[run_id], did
        own = [run_id for run_id in last if (heads or {}).get(run_id, HEAD) == HEAD]
        left = [
            did for run_id, (moment, _, did) in last.items()
            if not any(other != run_id and at > moment for other, (_, at, _) in last.items())
        ]
        return bool(own) and last[max(own)][2] == "approve" and set(left) == {"approve"}

    def histories(self, length, words):
        """Every history of so many attempts. One session of a run is started again only where the run had one."""
        known = [[]]
        for _ in range(length):
            longer = []
            for history in known:
                runs = sorted({run_id for run_id, _, _ in history})
                last = {run_id: did for run_id, _, did in history}
                for run_id, again in product([*runs, 100 + len(runs)], (False, True)):
                    if not again or last.get(run_id, "over") != "over":
                        longer += [[*history, (run_id, again, did)] for did in words if not again or did != "over"]
            known = longer
        return known

    def test_every_history_of_four_attempts(self):
        """The head merges when the last review of its last run approves, and so does every review no other was given."""
        for history in self.histories(4, ("approve", "block", "over")) + self.histories(3, ("approve", "block", "none", "over")):
            expected = self.expected(history)
            if self.merges(history) != expected:
                self.fail(f"{history}: merged is not {expected}")

    def test_every_history_of_two_heads(self):
        for history in self.histories(3, ("approve", "block", "none", "over")):
            for heads in ({100: OLD_HEAD}, {101: OLD_HEAD}, {100: OLD_HEAD, 101: OLD_HEAD}):
                expected = self.expected(history, heads)
                if self.merges(history, heads) != expected:
                    self.fail(f"{history} {heads}: merged is not {expected}")

    def test_a_blocker_found_by_the_run_of_an_older_head_after_the_last_review_holds_the_merge(self):
        older, budget = {100: OLD_HEAD}, "of another head of this pull request was made since"
        told = [(100, False, "approve"), (101, False, "approve"), (100, True, "block")]
        self.assertFalse(self.merges(told, older))
        # One more review of this head is given what was found, and decides.
        self.assertTrue(self.merges([*told, (102, False, "approve")], older))
        # Found before the last review, it was given to it.
        self.assertTrue(self.merges([told[0], told[2], told[1]], older))
        again = run(100, head=OLD_HEAD, run_attempt=2, run_started_at="2026-12-03T00:00:00Z")
        kept = {**job("Claude review budget", attempt=2), "started_at": "2026-12-02T00:00:00Z"}
        jobs = {100: [kept, verdict_job("block", attempt=2)], 101: [verdict_job("approve")]}
        self.held([again, run(101)], jobs, budget)
        self.held([{**again, "status": "in_progress", "conclusion": None}, run(101)], {**jobs, 100: [kept]}, budget)

    def test_of_the_same_head_two_runs_started_again_must_both_approve(self):
        # Neither was given what the other found: the one that answers last does not speak for the one before it.
        told = [(100, False, "approve"), (101, False, "approve"), (102, False, "approve"), (100, True, "block")]
        self.assertFalse(self.merges([*told, (101, True, "approve")]))
        self.assertTrue(self.merges([*told[:3], (100, True, "approve"), (101, True, "approve")]))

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
        # The queue of the branch lets one review of a pull request run at a time: another one starts after this one.
        self.held([run(100), run(101, head=OLD_HEAD, status="queued", conclusion=None)], jobs, "of another head")
        self.check([run(101), run(100, head=OLD_HEAD, status="queued", conclusion=None)], {101: jobs[100]})

    def test_what_is_read_does_not_grow_with_the_reviews_of_others(self):
        ended, read = {100: [verdict_job("approve")]}, []
        for count in (0, 2500):
            others = [run(1000 + number, branch="other") for number in range(count)]
            left = {row["id"]: "claude-review-of-70" for row in others}
            api = FakeApi([run(), *others], ended, left=left)
            found, waits = gate._reviews_of(PR, HEAD, REPO, api)
            self.assertEqual(([one["id"] for one in found], waits), ([100], False))
            read.append(api.asked)
        self.assertEqual(read[0], read[1])
        self.assertEqual(read[0], ["requests", "claude-review-of-7", 100])

    def test_the_last_request_of_the_head_is_waited_for_until_a_run_answers_it(self):
        approved = {100: [verdict_job("approve")]}
        one, two = "claude-review-asked-by-900-1", "claude-review-asked-by-901-1"
        for name, requests, left, waits in (
            ("it runs", [asking(900, status="in_progress")], {}, True),
            ("its review has no machine yet, or got none", [asking(900)], {}, True),
            ("a run answers it, and reviews nothing", [asking(900)], {101: one}, False),
            ("it was started again", [asking(900, run_attempt=2)], {101: one}, True),
            ("another one came after", [asking(900), asking(901)], {101: one}, True),
            ("in the other order", [asking(901), asking(900)], {101: one}, True),
            ("the last has its answer", [asking(900), asking(901)], {101: two}, False),
            ("it is of another branch", [asking(900, head_branch="other")], {}, False),
            ("it is a stranger's", [asking(900, head_repository={"full_name": "someone/x"})], {}, False),
            ("the stranger's repository is gone", [asking(900, head_repository=None)], {}, False),
        ):
            with self.subTest(name):
                api = FakeApi([run(100), run(101)], {**approved, 101: passed_over()}, left={101: None, **left}, requests=requests)
                self.assertEqual("has no review yet" in self.hold_of(api), waits)
                self.assertEqual(self.hold_of(api) == "", not waits)

    def test_a_review_that_failed_before_it_filed_itself_does_not_leave_the_one_before_it_to_decide(self):
        # The label asks for one more review; its run answers the request, then its budget cannot be read.
        failed = [job("Claude review budget", "failure"), *passed_over()[1:]]
        left = {101: "claude-review-asked-by-900-1"}
        api = FakeApi([run(100), run(101)], {100: [verdict_job("approve")], 101: failed}, left=left, requests=[asking(900)])
        self.assertIn(NO_VERDICT, self.hold_of(api))

    def test_a_run_that_answers_and_files_itself_is_read_once_and_waited_for(self):
        api = FakeApi([run(100, status="in_progress")], {}, requests=[asking(900)])
        api.left = {100: "claude-review-asked-by-900-1", 101: "claude-review-of-7"}
        api.runs[101] = run(101)
        self.assertIn("has not ended", self.hold_of(api))

    def test_a_run_of_another_kind_that_leaves_the_name_of_a_review_says_nothing(self):
        forged = run(101, event="pull_request", head_branch=BRANCH)
        self.held([forged], {101: [verdict_job("approve")]}, "no Claude review ran")
        self.check([run(), forged], {100: [verdict_job("approve")], 101: [verdict_job("block")]})
        # Nor does it answer the last request, whose review has no machine yet.
        left = {101: "claude-review-asked-by-900-1"}
        api = FakeApi([run(), forged], {100: [verdict_job("approve")]}, left=left, requests=[asking(900)])
        self.assertIn("has no review yet", self.hold_of(api))

    def test_an_artifact_that_names_no_run_is_refused(self):
        for given in (None, {}, {"id": None}):
            api = FakeApi([], {})
            api.records = lambda path, key=None, given=given: iter([{"workflow_run": given}] if key == "artifacts" else [])
            with self.subTest(given=given), self.assertRaisesRegex(PostMergeError, "names no run"):
                gate._reviews_of(PR, HEAD, REPO, api)

    def test_the_merge_has_one_row_of_the_proved_table(self):
        facts, lines = section_of("review_hold", "review_hold")
        self.assertEqual(facts, ("awaited", "running", "made", "answered", "same_base", "approves", "others_approve"))
        self.assertEqual([cells for cells, said in lines if said == "pass"], [(False, False, True, True, True, True, True)])
        # The first fact that does not hold says why the merge waits.
        words = WORDS["review_hold", "review_hold"]
        for cells, said in lines:
            awaited, running, *good = cells
            told = [
                (awaited, "has no review yet"), (running, "has not ended"),
                *zip([not fact for fact in good], ("no Claude review ran", NO_VERDICT, OTHER_BASE, "verdict is block", "of another head")),
            ]
            expected = next((why for holds, why in told if holds), None)
            with self.subTest(cells=cells):
                self.assertIn(expected or "", words.get(said, ""))
                self.assertEqual(expected is None, said == "pass")
        over = [cells for cells, said in section_of("review_hold", "passed_over").lines if said == "yes"]
        self.assertEqual(over, [(False, True, True), (True, False, False), (True, False, True), (True, True, False), (True,) * 3])

    def test_the_jobs_read_are_those_of_the_review(self):
        flow = (ROOT / ".github/workflows/claude-review.yml").read_text()
        for name in (gate.BUDGET_JOB, gate.INPUT_JOB, RAW):
            self.assertIn(f"    name: {name}\n", flow)
        filled = RAW.replace("${{ needs.input.outputs.base }}", BASE)
        self.assertEqual(gate.VERDICT_BASE.fullmatch(filled)[1], BASE)
        self.assertIn("      base: ${{ steps.diff.outputs.base }}\n", flow)

    def test_no_comment_is_read(self):
        for path in (*(ROOT / "scripts").glob("ci_re[sv]*.py"), ROOT / "scripts/ci_merge_policy.py"):
            # The first two give a session its input, and the last asks which comments it posted already, to post none twice.
            if path.name not in ("ci_review_input.py", "ci_review_later.py", "ci_review_security.py"):
                with self.subTest(path.name):
                    self.assertNotIn("/comments", path.read_text())
                    # The one file that names the app asks who opened the pull request.
                    self.assertEqual("claude[bot]" in path.read_text(), path.name == "ci_review_runs.py")


if __name__ == "__main__":
    unittest.main()
