"""No Blocker of any review of a pull request goes away before a review that was given it answers for it (ADR-0065).

A run can be started again at any time, whole, or one session of it, or its last job alone, and then answers for the
input it had: no order of time says which review knew of which. Here reviews are played in every order, with the code
that reads what they left (ci_review_later.py) and the code that writes it (publish.py), and what the next review is
given is held to a second account, which knows the whole history and reads no result.
"""

from pathlib import Path
import copy
import json
import random
import shutil
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import review_input_fixture as fixture  # noqa: E402
import ci_review_publish as publisher  # noqa: E402
import test_ci_review_budget as github  # noqa: E402

HEAD = "a" * 40
# What becomes of a review: what its session answers, whether its comment is posted, whether its result is kept.
FINDS, SETTLES, SILENT = "finds one more", "settles what it was given", "finds nothing and settles nothing"
REFUSED, UNPOSTED, GONE = "its answer is refused", "GitHub refuses its comment", "its result is not kept"
FATES = (FINDS, SETTLES, SILENT, REFUSED, UNPOSTED, GONE)
# What makes one: a new run, all the jobs of a run again, or one session again. The last job alone makes none, nor does
# an input that is refused, for the control bytes a pull request may get at any time in its description.
NEW, ALL, SESSION, PUBLISHER, BARRED = "new run", "all again", "session again", "publisher again", "its input is refused"
# Nor does a session that fails, for want of a machine or of the model: it hands nothing over, and the last job runs.
FAILED = "its session fails"


class History:
    """What was done to one pull request. `results` is what GitHub keeps; the rest is the second account."""

    def __init__(self):
        self.results, self.attempts, self.inputs = {}, {}, {}
        self.made = {}  # each review: what it found or left open, what it was given, what became of it

    def readable(self):
        return {review for review, one in self.made.items() if one["readable"]}

    def answered_for(self):
        """The reviews whose result another one was given, of those whose own result can be read."""
        return set().union(*(self.made[review]["given"] for review in self.readable()))

    def left(self):
        return self.readable() - self.answered_for()

    def open(self):
        return set().union(*(self.made[review]["holds"] for review in self.left()))

    def lost(self, late):
        """The reviews without a result of which no comment says so. One that was posted `late`, after another review was
        given its result, may not be read again: the loss is then said once more."""
        told = [one for one in self.made.values() if one["readable"] and one["posted"] and (late or not one["late"])]
        return set(self.made) - self.readable() - set().union(*(one["missing"] for one in told))

    def whole(self):
        """Whether the last answer to each input that is left was one that can be started from."""
        last = {self.made[review]["input"]: self.made[review]["whole"] for review in sorted(self.left())}
        return bool(last) and all(last.values())

    def never_settled(self):
        """The Blockers found by a result that can be read, which no review that was given them settled."""
        known = [self.made[review] for review in self.readable()]
        found, settled = (set().union(*(one[name] for one in known)) for name in ("found", "settled"))
        return found - settled


class HistoryCase(unittest.TestCase):
    def setUp(self):
        self.later = fixture.load("ci_review_later")
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.result = Path(scratch.name) / "result.json"

    def given(self, history):
        """What the next review is given of this history."""
        kept = {}
        for run, attempt in history.results:
            kept.setdefault(run, {})[attempt] = run, attempt
        reviews = json.dumps([{"head": HEAD, "run": run, "attempt": attempt} for run, attempt in history.made])
        with mock.patch.multiple(
            self.later.earlier_module,
            kept=lambda gh, repo, run: kept.get(run, {}),
            read=lambda gh, repo, artifact, head: history.results[artifact],
        ):
            return self.later.gathered(None, "o/r", self.later.reviews_of({"REVIEWS": reviews}))

    def publish(self, history, run, posted):
        """The last job of the newest attempt of a run: what it keeps of the answer the run has to its input."""
        before, answer = history.inputs[run]["before"], history.inputs[run]["answer"]
        handed = {"earlier": [{**one, "part": 1} for one in before.blockers], "reviews": before.named(), "files": []}
        env = {
            "PARTS": "[]" if answer == BARRED else "[1]", "HEAD_SHA": HEAD, "INPUT_COMPLETE": "true",
            "INPUT_CUT": "", "INPUT_REFUSED": json.dumps(answer == BARRED), "RESULT": str(self.result),
            "RUN_URL": "https://github.com/o/r/actions/runs/7", "SESSIONS": history.inputs[run]["ended"],
            "ATTEMPT": str(history.attempts[run]), "ANSWERS": str(self.answers(history, run)),
        }
        for name, value in handed.items():
            (Path(env["ANSWERS"]) / f"{name}.json").write_text(json.dumps(value))
        try:
            review = publisher.review_of(env)
        except publisher.Refused:
            review = None
        kept = publisher.keep(review, env, posted=posted)
        history.verdict = publisher.verdict_of(review, env)
        history.comment = review and publisher.render(review, env)[0]
        if kept:
            result = json.loads(self.result.read_text())
            self.assertTrue(self.later.earlier_module.valid(result, HEAD))
            history.results[run, history.attempts[run]] = result

    def answers(self, history, run):
        """The answers a run has to its input, each in a file named by its part and its attempt."""
        folder = Path(tempfile.mkdtemp(dir=self.result.parent))
        its = history.inputs[run]
        for attempt, answer in zip(its["by"], its["answers"], strict=True):
            (folder / f"1-{attempt}.json").write_text(json.dumps(answer))
        return folder

    def play(self, history, run, how, fate):
        """The history after one more attempt of a run."""
        history = copy.deepcopy(history)
        attempt = history.attempts[run] = history.attempts.get(run, 0) + 1
        if how == PUBLISHER:  # of the answers the run has: it makes no review, and may give the result one lost
            self.publish(history, run, posted=True)
            answer = history.inputs[run]["answer"]
            if answer != BARRED and history.inputs[run]["ended"] == "success":
                review = max(one for one in history.made if one[0] == run)
                history.made[review]["readable"] = True
                history.made[review]["posted"] |= answer != {}
                history.made[review]["late"] |= review in history.answered_for()
            return history
        if how != SESSION:
            seen = {"given": history.readable(), "missing": set(history.made) - history.readable()}
            history.inputs[run] = {"before": self.given(history), "number": len(history.made), "answers": [], "by": [], **seen}
        its = history.inputs[run]
        its["ended"] = "failure" if fate == FAILED else "success"
        if fate in (BARRED, FAILED):
            its["answer"] = BARRED if fate == BARRED else {}
            self.publish(history, run, posted=True)
            if fate == FAILED:
                self.assertEqual(history.verdict, "block" if its["before"].lost else "none")
            return history
        given = {one["title"] for one in its["before"].blockers}
        title = f"found by run {run}, attempt {attempt}"
        found = {title} if fate == FINDS else set()
        settled = given if fate == SETTLES else set()
        its["answer"] = {} if fate == REFUSED else {
            "verdict": "block" if found or given - settled else "approve", "summary": "s", "notes": [],
            "settled": [{"id": one["id"], "why": "w"} for one in its["before"].blockers if one["title"] in settled],
            "blockers": [{"file": "f", "line": 1, "title": one, "description": "d"} for one in found],
        }
        its["answers"].append(its["answer"])
        its["by"].append(attempt)
        # What the attempts before found of the same input: the session of this one was not told of it.
        since = {one["title"] for answer in its["answers"] for one in answer.get("blockers", [])}
        posted = fate not in (REFUSED, UNPOSTED)
        if fate != GONE:
            self.publish(history, run, posted)
            holds = since | (given - settled)
            blocks = its["before"].lost or (holds and fate != REFUSED)
            self.assertEqual(history.verdict, "block" if blocks else "none" if fate == REFUSED else "approve")
            self.assertTrue(fate == REFUSED or all(title in history.comment for title in holds))
        history.made[run, attempt] = {
            "found": found, "settled": settled, "holds": since | (given - settled), "given": its["given"],
            "missing": its["missing"], "input": (run, its["number"]), "whole": fate != REFUSED, "readable": fate != GONE,
            "posted": posted, "late": False,
        }
        return history

    def moves(self, history):
        """All that can be done next."""
        runs = sorted(history.attempts)
        whole = [(len(runs) + 1, NEW), *((run, ALL) for run in runs)]
        sessions = [(run, SESSION) for run in runs if history.inputs[run]["answer"] != BARRED]
        moves = [(*one, fate) for one in whole + sessions for fate in (*FATES, FAILED)]
        return [*moves, *((*one, BARRED) for one in whole), *((run, PUBLISHER, "") for run in runs)]

    def check(self, history, said):
        before = self.given(history)
        titles = {one["title"] for one in before.blockers}
        account = (history.open(), history.whole(), history.readable() | history.answered_for())
        told = (titles, before.whole, set(before.taken))
        losses = history.lost(late=True) <= set(before.lost) <= history.lost(late=False)
        start = not before.whole or before.last["complete"]
        if told != account or not losses or not start or not history.never_settled() <= titles:
            self.fail(f"{said}\ngiven    {told} {before.lost}\nexpected {account} {history.lost(late=True)}")


class HistoryTests(HistoryCase):
    def test_every_history_of_three_attempts(self):
        known = [((), History())]
        for _ in range(3):
            known = [((*said, move), self.play(history, *move)) for said, history in known for move in self.moves(history)]
            for said, history in known:
                self.check(history, said)
        self.assertGreater(len(known), 5000)

    def test_long_histories(self):
        for seed in range(60):
            chance, history, said = random.Random(seed), History(), []
            for _ in range(15):
                said.append(chance.choice(self.moves(history)))
                history = self.play(history, *said[-1])
                self.check(history, (seed, said))


@unittest.skipUnless(shutil.which("jq"), "jq is not installed")
class StartedAgainTests(fixture.InputCase):
    """The same through GitHub and git: the budget finds the attempts, and the input is written from what they kept."""

    def earlier(self, jobs, kept, head):
        """The titles of the Blockers given to a review of `head`, after runs that did these jobs and kept these."""
        runs = [github.run(number, self.reviewed, run_attempt=len(did)) for number, did in jobs.items()]
        pull = github.pull(head={"sha": head, "ref": github.BRANCH, "repo": {"full_name": "o/r"}})
        ns = fixture.load("ci_review_budget")
        out = ns.budget(github.FakeGitHub([pull], runs, jobs), ns.Asked("o/r", github.FILE, head, 99, 1))
        gh = fixture.FakeGh(self.origin, self.start, head)
        gh.kept = kept
        self.write(gh, head, REVIEWS=out["reviews"])
        return [one["title"] for one in json.loads(self.text("parts/1.json"))]

    def test_a_blocker_stays_open_whatever_run_answers_last(self):
        self.start = self.origin.commit({"a.rs": "one\n"})
        self.reviewed = self.origin.commit({"a.rs": "two\n"})
        head = self.origin.commit({"a.rs": "three\n"})
        blocker = {"file": "a.rs", "line": 1, "title": "of run 2", "description": "d"}
        again = {**blocker, "title": "of run 1, its session run again"}

        def result(*blockers, **more):
            return fixture.kept(self.ns, self.origin, self.start, self.reviewed, *blockers, **more)

        # Run 1 approves; run 2, of the same head, asked with the label, blocks; one session of run 1 is run again.
        jobs = {
            1: [github.session(at="2026-12-02T01:00:00Z"), github.session(attempt=2, at="2026-12-02T03:00:00Z")],
            2: [github.session(at="2026-12-02T02:00:00Z")],
        }
        second = result(blocker, taken=[1])
        self.assertEqual(self.earlier(jobs, {1: result(), (1, 2): result(), 2: second}, head), ["of run 2"])
        found = self.earlier(jobs, {1: result(), (1, 2): result(again), 2: second}, head)
        self.assertEqual(sorted(found), [again["title"], "of run 2"])
        # The first attempt found one, and the second does not see it: nobody that was given it has settled it.
        first = {1: result(again), (1, 2): result()}
        self.assertEqual(self.earlier({1: jobs[1]}, first, head), [again["title"]])


if __name__ == "__main__":
    unittest.main()
