"""GitHub binds a merge to its head alone. The rest is read a second time right before the merge, by requests of its
own: what the reviews of the head say, its Pipeline and the threads that are open (ADR-0065, point 18).

The tests run the resolver from the event to the PUT, on commits of git, with a GitHub whose answers change between the
two readings."""

from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from proved_commits import CODE, Commits, FILES, PAGE, called, git
from test_ci_proved_together import BRANCH, FIRST, MERGED, PIPELINE, REPO, REVIEW, FakeGitHub, brought, pipeline, review
from test_ci_review_threads import thread
import ci_resolver
from ci_steps import Held

ACTIONS = f"/repos/{REPO}/actions"
ANOTHER = "9" * 40


def verdict(word, start, attempt=1):
    """The job of a review that judged the diff from there."""
    said = [{"name": f"Verdict {word}", "conclusion": "success"}]
    ended = {"run_attempt": attempt, "status": "completed", "conclusion": "success", "steps": said}
    return {"name": f"Claude review verdict of the diff from {start}", **ended}


class ItsReviews(FakeGitHub):
    """GitHub, which knows the requests for a review of the head, the runs of the review, their jobs, and the artifact
    that each run left. `then` changes them once: when the threads are looked at first, which is after the reviews."""

    def __init__(self, commits, then):
        super().__init__(commits)
        self.then, self.start = [then], git(commits.bare, "merge-base", "main", commits.head)
        self.requests, self.reviews, self.jobs_of, self.left = [], {}, {}, {}
        self.asked, self.threads = [], []
        self.reviewed_by(REVIEW, "approve")

    def reviewed_by(self, number, *words, head=None, left="claude-review-of-7", **changed):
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
            return [{"workflow_run": {"id": number}} for number, left in self.left.items() if left == name]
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
            api.reviewed_by(REVIEW + number, "approve", left=f"claude-review-asked-by-{number}-1")
        event = {"repository": {"full_name": REPO}, "workflow_run": pipeline(commits)}
        with commits.served():
            try:
                self.assertEqual(ci_resolver.resolve(event, REPO, api, FIRST)["tested_sha"], MERGED)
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
        pull = f"/repos/{REPO}/pulls/7"
        first, again = [place for place, path in enumerate(api.asked) if path == pull][:2]
        whole = api.asked[again : api.asked.index(f"{pull}/merge")]
        self.assertEqual(api.asked[first:again], whole)
        for asked in ("/runs/5/jobs", "/runs/56/jobs", "claude-review-of-7", "claude-review-request.yml", "/graphql"):
            self.assertEqual(len([path for path in whole if asked in path]), 1, asked)


if __name__ == "__main__":
    unittest.main()
