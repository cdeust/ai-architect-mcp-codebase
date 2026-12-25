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
# Of the two parts, the first is given the earlier Blockers, and its session is the one that finds any. What becomes of an
# attempt: what that session answers, whether its comment is posted, whether its result is kept.
FINDS, SETTLES, SILENT = "finds one more", "settles what it was given", "finds nothing and settles nothing"
REFUSED, UNPOSTED, GONE = "its answer is refused", "GitHub refuses its comment", "its result is not kept"
FATES = (FINDS, SETTLES, SILENT, REFUSED, UNPOSTED, GONE)
# A session can fail too, for want of a machine or of the model, and then hands nothing over: each that was started, or
# that of the second part alone. The last job runs all the same, or is lost with it.
FAILED = "what is started fails"
HALF, HALF_GONE = "finds one more, the other part fails", "finds one more, the other part and the last job fail"
# What makes one: a new run, all the jobs of a run again, or one session again, of the first part or of the other. The
# last job alone makes none, nor does an input that is refused, for the control bytes a pull request may get at any time
# in its description, nor an attempt in which no session answers.
NEW, ALL, SESSION, OTHER = "new run", "all again", "session again", "session of the other part again"
PUBLISHER, BARRED = "last job again", "its input is refused"
APPROVES = {"verdict": "approve", "summary": "s", "notes": [], "settled": [], "blockers": []}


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
        told = [one for one in self.made.values() if one["readable"] and (one["posted"] or (late and one["late"]))]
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
        """The last job of the newest attempt of a run: the verdict and the comment it gives, and the result it keeps."""
        its, folder = history.inputs[run], Path(tempfile.mkdtemp(dir=self.result.parent))
        for part, answers in its["answers"].items():
            for attempt, answer in answers.items():
                (folder / f"{part}-{attempt}.json").write_text(json.dumps(answer))
        before = its["before"]
        handed = {"earlier": [{**one, "part": 1} for one in before.blockers], "reviews": before.named(), "files": []}
        for name, value in handed.items():
            (folder / f"{name}.json").write_text(json.dumps(value))
        env = {
            "ANSWERS": str(folder), "PARTS": "[]" if its["barred"] else "[1, 2]", "HEAD_SHA": HEAD, "INPUT": "success",
            "INPUT_COMPLETE": "true", "INPUT_CUT": "", "INPUT_REFUSED": json.dumps(its["barred"]),
            "SESSIONS": "failure" if its["failed"] else "success", "ATTEMPT": str(history.attempts[run]),
            "RESULT": str(self.result), "RUN_URL": f"https://github.com/o/r/actions/runs/{run}",
        }
        review, text, _ = publisher.answered(env)
        self.assertTrue(publisher.keep(review, env, posted=posted))
        result = json.loads(self.result.read_text())
        self.assertTrue(self.later.earlier_module.valid(result, HEAD))
        history.results[run, history.attempts[run]] = result
        return publisher.verdict_of(review, env), text

    def answer(self, its, fate, title):
        """What the session of the first part answers."""
        if fate == REFUSED:
            return {}
        given = its["before"].blockers
        settled = [{"id": one["id"], "why": "w"} for one in given] if fate == SETTLES else []
        found = [{"file": "f", "line": 1, "title": title, "description": "d"}] if fate in (FINDS, HALF, HALF_GONE) else []
        blocks = found or len(settled) < len(given)
        return {**APPROVES, "verdict": "block" if blocks else "approve", "settled": settled, "blockers": found}

    def says(self, its):
        """What the answers to an input amount to, those of every attempt: the last one about each part counts, and what
        one before found stays, which nobody told the session after it."""
        last = {part: answers[max(answers)] if answers else {} for part, answers in its["answers"].items()}
        whole = all(last.values())
        found = {one["title"] for answer in its["answers"][1].values() for one in answer.get("blockers", [])}
        given = {one["id"]: one["title"] for one in its["before"].blockers}
        settled = {given[one["id"]] for one in last[1]["settled"]} if whole else set()
        return {"found": found, "settled": settled, "holds": found | (set(given.values()) - settled), "whole": whole}

    def play(self, history, run, how, fate):
        """The history after one more attempt of a run."""
        history = copy.deepcopy(history)
        attempt = history.attempts[run] = history.attempts.get(run, 0) + 1
        if how in (NEW, ALL):
            history.inputs[run] = {
                "before": self.given(history), "barred": fate == BARRED, "answers": {1: {}, 2: {}}, "failed": set(),
                "reviews": [], "given": history.readable(), "missing": set(history.made) - history.readable(),
                "number": len(history.made),
            }
        its = history.inputs[run]
        started = () if its["barred"] else {SESSION: (1,), OTHER: (2,), PUBLISHER: ()}.get(how, (1, 2))
        for part in started:
            its["failed"].discard(part)
            if fate == FAILED or (part == 2 and fate in (HALF, HALF_GONE)):
                its["failed"].add(part)
            else:
                title = f"found by run {run}, attempt {attempt}"
                its["answers"][part][attempt] = self.answer(its, fate, title) if part == 1 else APPROVES
        says, answered = self.says(its), any(attempt in answers for answers in its["answers"].values())
        if answered:
            its["reviews"].append((run, attempt))
            history.made[run, attempt] = {
                **says, "given": its["given"], "missing": its["missing"], "input": (run, its["number"]),
                "readable": False, "posted": False, "late": False,
            }
        if fate in (GONE, HALF_GONE):
            return history
        ends = says["whole"] and not its["failed"]
        posted = ends and not its["barred"] and fate != UNPOSTED
        verdict, text = self.publish(history, run, fate != UNPOSTED)
        if not its["barred"]:
            expected = "block" if its["before"].lost else "none" if not ends else "block" if says["holds"] else "approve"
            self.assertEqual(verdict, expected)
            self.assertTrue(all(title in text for title in (says["holds"] if ends else says["found"])))
        # The result is that of each review of this input. One that was taken up already may not be read again.
        for review in its["reviews"]:
            made, late = history.made[review], review in history.answered_for()
            made |= {"late": made["late"] or posted} if late else {**says, "posted": made["posted"] or posted}
            made["readable"] = True
        return history

    def moves(self, history):
        """All that can be done next."""
        runs = sorted(history.attempts)
        whole = [(len(runs) + 1, NEW), *((run, ALL) for run in runs)]
        read = [run for run in runs if not history.inputs[run]["barred"]]
        return [
            *((*one, fate) for one in whole for fate in (*FATES, FAILED, HALF, HALF_GONE, BARRED)),
            *((run, SESSION, fate) for run in read for fate in (*FATES, FAILED)),
            *((run, OTHER, fate) for run in read for fate in (SILENT, GONE, FAILED)),
            *((run, PUBLISHER, "") for run in runs),
        ]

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
        self.assertGreater(len(known), 11_000)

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
        out = ns.budget(github.FakeGitHub([pull], runs, jobs), ns.Asked("o/r", github.FILE, github.BRANCH, head, 99, 1))
        gh = fixture.FakeGh(self.origin, self.start, head)
        gh.kept = kept
        self.last = self.write(gh, head, REVIEWS=out["reviews"]).last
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
        both = {"attempts": [1, 2]}
        self.assertEqual(self.earlier(jobs, {1: result(), (1, 2): result(**both), 2: second}, head), ["of run 2"])
        found = self.earlier(jobs, {1: result(), (1, 2): result(again, **both), 2: second}, head)
        self.assertEqual(sorted(found), [again["title"], "of run 2"])
        # That session again, whose model answers and whose answer never leaves its machine, and no last job after it: it
        # told nobody anything, so nothing is lost, and the review starts from the first attempt.
        unheard = github.session(attempt=2, at="2026-12-02T03:00:00Z", outcome="failure")
        found = self.earlier({1: [jobs[1][0], unheard]}, {1: result()}, head)
        self.assertEqual((found, self.last.before.lost, self.last.why), ([], [], ""))
        # The first attempt found one. The second had another input, so its result does not speak for the first.
        first = {1: result(again), (1, 2): result()}
        self.assertEqual(self.earlier({1: jobs[1]}, first, head), [again["title"]])

    def test_what_a_part_found_is_known_when_the_last_job_was_lost_with_the_other_part(self):
        """Part 1 names a Blocker, the job of part 2 fails, and the last job gets no machine. What is started next is the
        last job alone, or with the session of part 2: the result it keeps is that of the first attempt too."""
        self.start = self.origin.commit({"a.rs": "one\n"})
        self.reviewed = self.origin.commit({"a.rs": "two\n"})
        head = self.origin.commit({"a.rs": "three\n"})
        blocker = {"file": "a.rs", "line": 1, "title": "of part 1", "description": "d"}
        first = [github.session(1, 2), github.session(2, 2, "failure")]
        again = [github.session(1, 2, attempt=2), github.session(2, 2, "failure", attempt=2)]
        ran = [github.session(1, 2, attempt=2), github.session(2, 2, attempt=2, at="2026-12-02T03:00:00Z")]
        for name, second, complete in (("the last job alone", again, False), ("part 2 too", ran, True)):
            with self.subTest(name):
                left = fixture.kept(
                    self.ns, self.origin, self.start, self.reviewed, blocker, complete=complete, attempts=[1, 2]
                )
                self.assertEqual(self.earlier({1: [*first, *second]}, {(1, 2): left}, head), ["of part 1"])
                self.assertEqual(self.last.before.lost, [])


if __name__ == "__main__":
    unittest.main()
