"""GitHub binds a merge to its head alone. The rest is read a second time before the merge, by requests of its own: what
the reviews of the head say, its Pipeline and the threads that are open. Then the last Pipeline is read once more, and
last of all the threads and the pull request itself (ADR-0065, point 18).

The tests run the resolver from the event to the PUT, on commits of git, with a GitHub whose answers change while it is
read."""

import contextlib
import io
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
from proved_commits import CODE, Commits, FILES, PAGE, READER, RULE, called, changed, git
from test_ci_held_merge_is_not_a_failure import run_main
from test_ci_proved_together import BRANCH, FIRST, MERGED, PIPELINE, REPO, REVIEW, FakeGitHub, brought, pipeline, review
from test_ci_review_threads import thread
import ci_resolver
from ci_github import SILENCE, PostMergeError, Unanswered
from ci_steps import Held

ACTIONS, PULL = f"/repos/{REPO}/actions", f"/repos/{REPO}/pulls/7"
ANOTHER = "9" * 40


def verdict(word, start, attempt=1):
    """The job of a review that judged the diff from there."""
    said = [{"name": f"Verdict {word}", "conclusion": "success"}]
    ended = {"run_attempt": attempt, "status": "completed", "conclusion": "success", "steps": said}
    return {"name": f"Claude review verdict of the diff from {start}", **ended}


def woken_by(commits):
    """The end of the Pipeline of this head."""
    return {"repository": {"full_name": REPO}, "workflow_run": pipeline(commits)}


class ItsReviews(FakeGitHub):
    """GitHub, which knows the requests for a review of the head, the runs of the review, their jobs, and the artifacts
    that each run left. `then` changes them once: when the threads are looked at first, which is after the reviews."""

    def __init__(self, commits, then):
        super().__init__(commits)
        self.then, self.start = [then], git(commits.bare, "merge-base", "main", commits.head)
        self.requests, self.reviews, self.jobs_of, self.left = [], {}, {}, {}
        self.asked, self.threads = [], []
        self.reviewed_by(REVIEW, "approve")

    def reviewed_by(self, number, *words, head=None, left=("claude-review-of-7",), **changed):
        """One more run of the review, with an attempt for each verdict."""
        title = f"PR Review {BRANCH} {head or self.commits.head}"
        day = f"2026-12-23T00:{number:02d}:00Z"
        self.reviews[number] = {**review(self.commits), "id": number, "run_started_at": day, **changed}
        self.reviews[number] |= {"name": title, "display_title": title}
        self.jobs_of[number] = [verdict(word, self.start, attempt) for attempt, word in enumerate(words, 1)]
        self.left[number] = left

    def asks_for_one(self, number):
        """One more run of claude-review-request.yml, which GitHub files under the head."""
        by = {"head_branch": BRANCH, "head_repository": {"full_name": REPO}, "run_attempt": 1}
        self.requests.append({"id": number, "run_started_at": f"2026-12-23T01:{number:02d}:00Z", **by})

    def records(self, path, key=None):
        self.asked.append(path)
        name = path.removeprefix(f"{ACTIONS}/artifacts?name=")
        if name != path:
            assert key == "artifacts", key
            return [{"workflow_run": {"id": number}} for number, left in self.left.items() if name in left]
        asked = f"{ACTIONS}/workflows/claude-review-request.yml/runs?event=pull_request&head_sha={self.commits.head}"
        if path == asked:
            assert key == "workflow_runs", key
            return self.requests
        for number, jobs in self.jobs_of.items():
            if path == f"{ACTIONS}/runs/{number}/jobs?filter=all":
                assert key == "jobs", key
                return jobs
        return super().records(path, key)

    def request(self, method, path, body=None):
        self.asked.append(path)
        if path == "/graphql":
            given = {"pageInfo": {"hasNextPage": False, "endCursor": None}, "nodes": list(self.threads)}
            while self.then:
                self.then.pop()(self)
            return {"data": {"repository": {"pullRequest": {"reviewThreads": given}}}}
        for number, run in [(run["id"], run) for run in self.runs] + [*self.reviews.items()]:
            if (method, path) == ("GET", f"{ACTIONS}/runs/{number}"):
                return run
            if (method, path) == ("GET", f"{ACTIONS}/runs/{number}/attempts/1"):
                return {**run, "run_attempt": 1, "run_started_at": "2026-12-22T00:00:00Z"}
        return super().request(method, path, body)


class ReadAgainTests(unittest.TestCase):
    """The pull request is approved when it is read first. What GitHub says then is not what lets the merge in."""

    def resolved(self, then=lambda api: None, commits=None, **has):
        """What the resolver says of it, None when it merges, and GitHub with what it was asked."""
        commits = commits or Commits(brings=brought(CODE))
        api = ItsReviews(commits, then)
        for number in has.get("asked", ()):
            api.asks_for_one(number)
            api.reviewed_by(REVIEW + number, "approve", left=(f"claude-review-asked-by-{number}-1",))
        with commits.served():
            try:
                self.assertEqual(ci_resolver.resolve(woken_by(commits), REPO, api, FIRST)["tested_sha"], MERGED)
                said = None
            except Held as held:
                said = str(held)
        self.assertEqual((api.then, len(api.puts)), ([], 1 if said is None else 0))
        return said, api

    def held(self, then, said, **has):
        given, _ = self.resolved(then, **has)
        self.assertEqual((given or "")[: len(said) + len("merge held: ")], f"merge held: {said}")

    def test_one_that_was_asked_for_meanwhile_and_has_no_run_holds_the_merge(self):
        said = "the last request for a Claude review of this head has no review yet"
        self.held(lambda api: api.asks_for_one(51), said)
        # The answer to an earlier request is none to this one.
        self.held(lambda api: api.asks_for_one(51), said, asked=[50])

    def test_one_that_began_meanwhile_holds_the_merge(self):
        def begins(api):
            api.reviewed_by(REVIEW + 1, status="in_progress", conclusion=None)

        def is_started_again(api):
            api.reviews[REVIEW].update(status="queued", conclusion=None, run_attempt=2)

        for then in (begins, is_started_again):
            with self.subTest(then.__name__):
                self.held(then, "a Claude review of this head has not ended")

    def test_one_that_blocked_meanwhile_holds_the_merge(self):
        def blocks(api):
            api.reviewed_by(REVIEW + 1, "block")

        def blocks_once_started_again(api):
            api.reviewed_by(REVIEW, "approve", "block", run_attempt=2)

        for then in (blocks, blocks_once_started_again):
            with self.subTest(then.__name__):
                self.held(then, "Claude review verdict is block")

    def test_one_of_another_head_that_blocked_meanwhile_holds_the_merge(self):
        def blocks(api):
            api.reviewed_by(REVIEW + 1, "block", head=ANOTHER)

        self.held(blocks, "a Claude review of another head of this pull request was made since the last one")

    def test_a_verdict_on_what_is_no_longer_the_change_of_the_head_holds_the_merge(self):
        """Main takes a commit of the head meanwhile, so the change of the head starts there."""
        commits = Commits(brings=brought(CODE))
        first = commits.head
        commits.head = commits.commit("of-the-pull-request", {CODE: FILES[CODE]} | brought(PAGE))
        commits.judged = commits.merge("main", commits.head)
        commits.kept = called(commits.judged)
        said = "the last Claude review of this head read it from another base"
        self.held(lambda api: commits.take(first), said, commits=commits)

    def test_a_thread_that_a_person_left_meanwhile_holds_the_merge(self):
        self.held(lambda api: api.threads.append(thread()), "1 open review thread(s): scripts/a.py:12")

    def test_a_pipeline_that_began_meanwhile_holds_the_merge(self):
        def is_started_again(api):
            api.runs[0].update(status="in_progress", conclusion=None, run_attempt=2)

        def is_opened_again(api):
            api.runs.append({**api.runs[0], "id": PIPELINE + 90, "status": "queued", "conclusion": None})

        for then in (is_started_again, is_opened_again):
            with self.subTest(then.__name__):
                self.held(then, "the last Pipeline of this pull request has not ended on this head")

    def test_the_later_of_two_answers_about_one_run_counts(self):
        """The run that answered the last request is read for the request, and then for the pull request. It can be
        started again between the two, and GitHub does not list the jobs of its new attempt yet."""
        commits, read = Commits(brings=brought(CODE)), []
        api = ItsReviews(commits, lambda api: None)
        api.asks_for_one(50)
        api.reviewed_by(56, "approve", left=("claude-review-asked-by-50-1", "claude-review-of-7"))
        records = api.records

        def then(path, key=None):
            if path.endswith("/artifacts?name=claude-review-of-7"):
                read.append(path)
                if len(read) == 2:
                    api.reviews[56] = {**api.reviews[56], "status": "queued", "conclusion": None, "run_attempt": 2}
            return records(path, key)

        api.records = then
        with commits.served(), self.assertRaisesRegex(Held, "a Claude review of this head has not ended"):
            ci_resolver.resolve(woken_by(commits), REPO, api, FIRST)
        self.assertEqual((len(read), api.puts), (2, []))

    def test_what_did_not_change_is_merged_and_so_is_one_more_approval(self):
        """Nothing is asked of a model: one request writes, and it asks for the merge."""
        for then in (lambda api: None, lambda api: api.reviewed_by(REVIEW + 1, "approve")):
            said, api = self.resolved(then)
            self.assertIsNone(said)
            asked = {"sha": api.commits.head, "merge_method": "squash"}
            self.assertEqual(api.puts, [(f"/repos/{REPO}/pulls/7/merge", asked)])

    def test_each_question_is_asked_again_in_the_same_order(self):
        said, api = self.resolved(asked=[50])
        self.assertIsNone(said)
        first, again = places(api.asked, PULL)[:2]
        whole = api.asked[first:again]
        self.assertEqual(api.asked[again : again + len(whole)], whole)
        for asked in ("/runs/5/jobs", "/runs/56/jobs", "claude-review-of-7", "claude-review-request.yml", "/graphql"):
            self.assertEqual(len([path for path in whole if asked in path]), 1, asked)


def places(asked, path):
    return [place for place, one in enumerate(asked) if one == path]


class AtAMoment(unittest.TestCase):
    def setUp(self):
        self.commits = Commits(brings=brought(CODE))

    def resolved(self, change=None, after=None):
        """What the resolver says of a pull request that `change` changes right after this answer of GitHub, counted
        from 1; its result; and what it had asked before the merge."""
        api, given = ItsReviews(self.commits, lambda api: None), []

        def then(make):
            def answered(*asked):
                answer = make(*asked)
                given.append(asked)
                if len(given) == after:
                    change(api)
                return answer

            return answered

        api.request, api.records = then(api.request), then(api.records)
        said = found = None
        with self.commits.served():
            try:
                found = ci_resolver.resolve(woken_by(self.commits), REPO, api, FIRST)
            except PostMergeError as refused:
                said = str(refused)
        self.assertEqual(len(api.puts), 0 if said or change is is_merged else 1)
        merge = f"{PULL}/merge"
        return said, found, api.asked[: api.asked.index(merge)] if merge in api.asked else api.asked


class LastLookTests(AtAMoment):
    """The reviews are read by several requests, and what was read before them can change meanwhile. GitHub holds no
    merge to a title, a label, the base or a thread, nor to a Pipeline of which it has no job yet: they come last."""

    def test_the_last_pipeline_then_the_threads_then_the_pull_request_are_asked_last(self):
        said, _, asked = self.resolved()
        self.assertEqual((said, asked[-2:]), (None, ["/graphql", PULL]))
        runs = f"{ACTIONS}/workflows/pipeline.yml/runs?head_sha={self.commits.head}&event=pull_request"
        run = f"{ACTIONS}/runs/{PIPELINE}"
        self.assertEqual(asked[-6:-2], [runs, run, f"{run}/jobs?filter=all", run])
        # The reviews are read no third time.
        self.assertEqual(len(places(asked, f"{ACTIONS}/artifacts?name=claude-review-of-7")), 2)

    def test_what_changes_at_any_moment_before_its_last_reading_holds_the_merge(self):
        def titled(api):
            api.pull = {**api.pull, "title": "feat: x (do not merge)"}

        def labelled(api):
            api.pull = {**api.pull, "labels": [{"name": "hold"}]}

        def turned(api):
            api.pull = {**api.pull, "base": {**api.pull["base"], "ref": "next"}}

        def answered(api):
            api.threads = [thread()]

        def is_started_again(api):
            api.runs = [{**api.runs[0], "status": "in_progress", "conclusion": None, "run_attempt": 2}]

        def is_opened_again(api):
            api.runs = [*api.runs, {**api.runs[0], "id": PIPELINE + 90, "status": "queued", "conclusion": None}]

        _, _, asked = self.resolved()
        # How many of the last requests come after the one that shows it.
        for change, later, said in (
            (titled, 0, "merge held: the title of this pull request says so"),
            (labelled, 0, "merge held: a label of this pull request says so"),
            (turned, 0, "PR base is not this main"),
            (answered, 1, "merge held: 1 open review thread(s)"),
            (is_started_again, 2, "merge held: the last Pipeline of this pull request has not ended on this head"),
            (is_opened_again, 5, "merge held: the last Pipeline of this pull request has not ended on this head"),
        ):
            for after in range(places(asked, PULL)[1] + 1, len(asked) - later):
                with self.subTest(change.__name__, after=after):
                    self.assertEqual((self.resolved(change, after)[0] or "")[: len(said)], said)

    def test_another_pipeline_that_succeeded_meanwhile_has_everything_read_again_with_it(self):
        """It judged another merge, and its end can have woken the resolver before it was looked at."""

        def is_opened_again(api):
            jobs = FakeGitHub.records(api, f"{ACTIONS}/runs/{PIPELINE}/jobs?filter=all", "jobs")
            api.jobs_of[PIPELINE + 90] = [{**job, "run_id": PIPELINE + 90} for job in jobs]
            api.runs = [*api.runs, {**api.runs[0], "id": PIPELINE + 90}]

        _, _, asked = self.resolved()
        # Once the reviews were read a second time.
        said, found, now = self.resolved(is_opened_again, places(asked, "/graphql")[1] + 1)
        self.assertEqual((said, found["tested_sha"]), (None, MERGED))
        self.assertEqual(len(places(now, f"{ACTIONS}/artifacts?name=claude-review-of-7")), 4)
        self.assertEqual(now[-3:], [f"{ACTIONS}/runs/{PIPELINE + 90}", "/graphql", PULL])

    def test_a_pipeline_counts_when_it_is_that_of_both_judgements_and_is_still_the_last(self):
        """A person can delete the run that was the last one for a while."""
        one, other = (PIPELINE, 1), (PIPELINE + 90, 1)
        for judged, last in (((one, one), other), ((one, other), other), ((one, other), one), ((one,), one)):
            made = [ci_resolver.Judgement(its, MERGED, {}) for its in judged]
            now = {"id": last[0], "run_attempt": last[1]}, True
            with self.subTest(judged=judged, last=last), patch.object(ci_resolver, "pipeline_of", return_value=now):
                self.assertIsNone(ci_resolver._last_look(made, None, REPO, None))

    def test_one_that_a_person_merged_before_the_last_look_is_not_merged_again(self):
        """Nothing that it says holds it any more, and its commit is there to be tested."""
        _, _, asked = self.resolved()
        said, found, _ = self.resolved(is_merged, len(asked) - 1)
        self.assertEqual((said, found["tested_sha"], found["run_tests"]), (None, MERGED, "true"))


class MainMovesTests(AtAMoment):
    """GitHub holds a merge to the head alone, and the pull request that it gives does not say where main is. A person
    can merge another one while this one is judged."""

    REVIEWS = f"{ACTIONS}/artifacts?name=claude-review-of-7"

    def moments(self):
        """Each moment from the second reading of the pull request to its last one, by the answers given until then."""
        _, _, asked = self.resolved()
        return range(places(asked, PULL)[1] + 1, len(asked))

    def test_a_change_of_what_judges_that_main_takes_at_any_of_them_holds_the_merge(self):
        """Each of the two was judged with the other as it was: the head, its Pipeline and its reviews stay the same."""
        for after in self.moments():
            with self.subTest(after=after):
                self.commits = Commits(brings=brought(RULE))
                said, _, _ = self.resolved(lambda api: api.commits.commit("main", changed(READER)), after)
                self.assertIn("neither those of main nor those that its run judged", said or "it was merged")

    def test_any_other_change_has_everything_judged_again_with_the_main_of_then(self):
        after = self.moments()[-1]
        with contextlib.redirect_stdout(io.StringIO()) as out:
            said, found, asked = self.resolved(lambda api: api.commits.commit("main", changed(PAGE)), after)
        self.assertEqual((said, found["tested_sha"]), (None, MERGED))
        self.assertEqual(len(places(asked, self.REVIEWS)), 3)
        self.assertEqual(asked[-2:], ["/graphql", PULL])
        trees = [line for line in out.getvalue().splitlines() if line.startswith("post-merge: the merge is the tree ")]
        now = git(self.commits.bare, "merge-tree", "--write-tree", "main", self.commits.head)
        self.assertEqual((len(trees), trees[0] == trees[1], now in trees[1], now in trees[2]), (3, True, False, True))

    def test_the_commit_that_the_pull_request_gives_for_its_base_is_not_where_main_is(self):
        self.commits = Commits(brings=brought(CODE), before=[changed(PAGE)], since=[changed(READER)])
        self.assertNotEqual(self.commits.left, git(self.commits.bare, "rev-parse", "main"))
        said, _, asked = self.resolved()
        self.assertEqual((said, len(places(asked, self.REVIEWS))), (None, 2))

    def test_what_a_judgement_took_from_the_pull_request_is_that_of_its_last_answer(self):
        def is_turned_away_and_back(api):
            api.pull = {**api.pull, "base": {**api.pull["base"], "sha": ANOTHER}}

        def has_another_branch(api):
            api.pull = {**api.pull, "head": {**api.pull["head"], "ref": "another-name"}}

        after = self.moments()[-1]
        said, _, asked = self.resolved(is_turned_away_and_back, after)
        self.assertEqual((said, len(places(asked, self.REVIEWS))), (None, 3))
        # The runs that let it in are those of the branch that it had.
        said, _, _ = self.resolved(has_another_branch, after)
        self.assertEqual(said, "merge held: no Pipeline of this pull request ran on this head")

    def moving(self, times):
        """What the resolver comes to when main moves so many times, once each time that the threads are asked for."""
        self.commits, moved = Commits(brings=brought(CODE)), []
        api = ItsReviews(self.commits, lambda api: None)
        request = api.request

        def moves(method, path, body=None):
            if path == "/graphql" and len(moved) < times:
                moved.append(self.commits.commit("main", changed(PAGE, by=f"commit {len(moved)}")))
            return request(method, path, body)

        api.request = moves
        with self.commits.served():
            try:
                came = ci_resolver.resolve(woken_by(self.commits), REPO, api, FIRST)["tested_sha"]
            except PostMergeError as error:
                came = error
        self.assertEqual((len(moved), len(places(api.asked, self.REVIEWS))), (times, ci_resolver.JUDGEMENTS))
        return came, api.puts

    def test_a_run_ends_while_main_still_moves_and_is_started_again_later(self):
        """The threads are asked for once in each judgement, and once more after each but the first."""
        asked = 2 * ci_resolver.JUDGEMENTS - 1
        came, puts = self.moving(asked)
        self.assertEqual((type(came), puts), (Unanswered, []))
        self.assertIn("in none of 5 judgements", str(came))
        code, out, _, outputs = run_main(came)
        self.assertEqual((code, out.splitlines(), outputs), (1, [SILENCE], ""))
        # It moved a last time before the last judgement began.
        came, puts = self.moving(asked - 2)
        self.assertEqual((came, len(puts)), (MERGED, 1))


def is_merged(api):
    """By a person, who looked at no label."""
    by = {"merged_at": "2026-12-24T09:00:00Z", "merged_by": {"login": "cdeust"}, "labels": [{"name": "hold"}]}
    api.pull = {**api.pull, **by, "state": "closed", "merged": True, "merge_commit_sha": MERGED}


if __name__ == "__main__":
    unittest.main()
