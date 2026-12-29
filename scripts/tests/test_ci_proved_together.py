"""A merge gives main nothing that was judged only in parts (ADR-0062).

GitHub pins the head of a merge and not its base. Two pull requests that each change what decides can so each be judged
alone, and both reach main. The tests run the resolver from the event to the PUT, on commits of git.
"""

import contextlib
import io
import itertools
import json
from pathlib import Path
import socket
import sys
import tempfile
import unittest
from unittest import mock

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
from proved_commits import (  # noqa: E402
    BESIDE,
    CODE,
    FILES,
    LISTED,
    OTHER_RULE,
    PAGE,
    PINS,
    READER,
    REVIEW_WORKFLOW,
    RULE,
    SERVER_TABLE,
    TABLE,
    Commits,
    called,
    changed,
    git,
    told,
)
from proved_commits import REPOSITORY as REPO  # noqa: E402
from test_ci_held_merge_is_not_a_failure import run_main  # noqa: E402
import ci_resolver  # noqa: E402
from ci_git import Git, GitFailed, GitUnanswered  # noqa: E402
from ci_github import PostMergeError, Unanswered  # noqa: E402
from ci_merge_result import MergeResult  # noqa: E402
from ci_steps import Held  # noqa: E402
from proof_inputs import LIST, WORKFLOW  # noqa: E402

# What decides, and of it what judges pull requests: a pull request that brings one of these is the owner's to merge
# (test_ci_judges.py).
JUDGES = (TABLE, PINS, READER, WORKFLOW)
OTHERS = (RULE, OTHER_RULE, SERVER_TABLE)
DECIDES = (*OTHERS, *JUDGES)
STALE = "neither those of main nor those that its run judged"
CONFLICT = "this pull request and main as it is now conflict"
ELSEWHERE = "a commit that main was never at"
MERGED = "c" * 40
BRANCH = "of-the-pull-request"
PIPELINE, REVIEW = 5, 6
FIRST = ci_resolver.Attempt("77", 1)
JOBS = ["contract", "unit", "regression", "proof / proof", "e2e", "merge"] + [
    f"{kind} ({system})"
    for kind in ("environment", "install")
    for system in ("ubuntu-latest", "macos-latest", "windows-latest")
]


def brought(*paths):
    return changed(*paths, by="the pull request")


def pipeline(commits):
    return {
        "id": PIPELINE, "run_attempt": 1, "name": "Pipeline", "path": ".github/workflows/pipeline.yml",
        "event": "pull_request", "status": "completed", "conclusion": "success", "head_sha": commits.head,
        "head_branch": BRANCH, "head_repository": {"full_name": REPO}, "pull_requests": [{"number": 7}],
        "referenced_workflows": commits.kept,
    }  # fmt: skip


def review(commits):
    """The run of claude-review.yml that read this head."""
    title = f"PR Review {BRANCH} {commits.head}"
    return {
        "id": REVIEW, "run_attempt": 1, "name": title, "display_title": title, "event": "workflow_run",
        "path": ".github/workflows/claude-review.yml", "status": "completed", "conclusion": "success",
        "head_branch": "main", "head_sha": "f" * 40, "run_started_at": "2026-12-23T00:00:00Z",
    }  # fmt: skip


class FakeGitHub:
    """One repository whose pull request 7 passed its Pipeline and has the verdict of its review, or no review. Main
    moves once GitHub is asked for the reviews, and the pull request then is what `meanwhile` says. `tags` are the
    answers about the tags of the actions, by the path that asks for each."""

    token = "the token of the resolver"
    meanwhile, tags, author = {}, {}, {"login": "someone", "type": "User"}

    def __init__(self, commits, reviewed=True):
        self.commits, self.reviewed, self.puts = commits, reviewed, []
        self.runs, self.others = [pipeline(commits)], []
        side = {"repo": {"full_name": REPO}}
        self.pull = {
            "number": 7, "state": "open", "draft": False, "title": "feat: x", "labels": [], "merged": False,
            "user": self.author, "merged_at": None, "merged_by": None,
            "head": {**side, "sha": commits.head, "ref": BRANCH},
            "base": {**side, "ref": "main", "sha": commits.left},
        }  # fmt: skip

    def records(self, path, key=None):
        kept = {"artifacts": "artifacts", "runs": "workflow_runs", "jobs": "jobs"}
        assert key == kept.get(path.partition("?")[0].rpartition("/")[2]), (path, key)
        if path.endswith("/actions/artifacts?name=claude-review-of-7"):
            self.commits.move()
            self.pull = self.pull | self.meanwhile
            return [{"workflow_run": {"id": REVIEW}}] if self.reviewed else []
        if "/workflows/claude-review-request.yml/runs" in path:
            return []
        if path.endswith(f"/pulls?state=open&base=main&head={REPO.split('/')[0]}:{BRANCH}"):
            return [] if self.pull["merged"] else [self.pull]
        if path.endswith(f"/commits/{self.commits.head}/pulls"):
            return [self.pull, *self.others]
        if path.endswith(f"/workflows/pipeline.yml/runs?head_sha={self.commits.head}&event=pull_request"):
            return self.runs
        if "/workflows/pipeline.yml/runs?event=push" in path:
            return []
        if path.endswith("/pulls/7/commits"):
            # Two, so it is no update that Dependabot made alone.
            return [{"sha": BRANCH}, {"sha": self.commits.head}]
        if f"/actions/runs/{REVIEW}/jobs" in path:
            left = git(self.commits.bare, "merge-base", "main", self.commits.head)
            approves = [{"name": "Verdict approve", "conclusion": "success"}]
            ended = {"run_attempt": 1, "status": "completed", "conclusion": "success", "steps": approves}
            return [{"name": f"Claude review verdict of the diff from {left}", **ended}]
        assert path.endswith(f"/actions/runs/{PIPELINE}/jobs?filter=all"), path
        ended = {"status": "completed", "conclusion": "success"}
        of = {"run_id": PIPELINE, "run_attempt": 1, "head_sha": self.commits.head}
        return [{"id": number, "name": name, **of, **ended} for number, name in enumerate(JOBS, start=1)]

    def request(self, method, path, body=None):
        if method == "PUT":
            return self.merge(path, body)
        if path.endswith(f"/actions/runs/{PIPELINE}"):
            return pipeline(self.commits)
        if path.endswith(f"/actions/runs/{REVIEW}"):
            return review(self.commits)
        if path.endswith("/pulls/7"):
            return self.pull
        if path == "/graphql":
            threads = {"pageInfo": {"hasNextPage": False, "endCursor": None}, "nodes": []}
            return {"data": {"repository": {"pullRequest": {"reviewThreads": threads}}}}
        if path in self.tags:
            return self.tags[path]
        raise PostMergeError(f"GitHub {method} {path}: HTTP 404")

    def merge(self, path, body):
        self.puts.append((path, body))
        done = {"state": "closed", "merged": True, "merged_at": "2026-12-24T09:00:00Z",
                "merged_by": {"login": "github-actions[bot]"}}  # fmt: skip
        self.pull |= {**done, "merge_commit_sha": MERGED}
        return {"merged": True, "sha": MERGED}


class Resolved(unittest.TestCase):
    """What the resolver did with these commits."""

    def resolve(self, commits, reviewed=True):
        api = FakeGitHub(commits, reviewed)
        event = {"repository": {"full_name": REPO}, "workflow_run": pipeline(commits)}
        with commits.served():
            return api, ci_resolver.resolve(event, REPO, api, FIRST)

    def merges(self, **history):
        commits = Commits(**history)
        api, result = self.resolve(commits)
        self.assertEqual((result["tested_sha"], [body["sha"] for _, body in api.puts]), (MERGED, [commits.head]))

    def held(self, reason, commits=None, reviewed=True, **history):
        """Nothing is merged, the run is green, and its notice says why."""
        commits = commits or Commits(**history)
        with mock.patch.object(FakeGitHub, "merge", side_effect=AssertionError("it was merged")):
            with self.assertRaises(Held) as caught:
                self.resolve(commits, reviewed)
        said = str(caught.exception)
        self.assertIn(reason, said)
        code, out, _, outputs = run_main(caught.exception)
        self.assertEqual((code, outputs), (0, ""))
        self.assertIn(f"::notice title=Merge not made::{said}", out)
        return said

    def waits(self, reason, commits=None, reviewed=True, **history):
        """It is held, and the notice says what starts the merge again."""
        said = self.held(reason, commits, reviewed, **history)
        self.assertIn("run of its new head", said)
        return said


class JudgedTogetherTests(Resolved):
    def test_two_changes_that_nobody_judged_together_wait_in_either_order(self):
        # Each was judged with the other as it was.
        for one, other in itertools.product(OTHERS, DECIDES):
            with self.subTest(brought=one, moved=other):
                if one != other:
                    said = self.waits(STALE, brings=brought(one), since=[changed(other)])
                    listed = next(it for it in LISTED if other == it or other.startswith(f"{it}/"))
                    self.assertIn(f'("{listed}")', said)

    def test_a_policy_that_main_changed_waits_and_a_document_does_not(self):
        # ci.json and the workflow of the review are inputs of the decision that merges. The rest of ci.json is what the
        # tests run, and a pull request may change it.
        self.waits(STALE, brings=told(unit="cargo test --all"), since=[changed(RULE)])
        for policy in (told(low_risk_files=["Cargo.lock"]), changed(REVIEW_WORKFLOW)):
            with self.subTest(sorted(policy)):
                self.waits(STALE, brings=brought(RULE), since=[policy])
                self.merges(brings=brought(PAGE), since=[policy])
        self.merges(brings=brought(RULE), since=[changed(PAGE)])

    def test_a_change_of_one_side_alone_merges(self):
        for path in DECIDES:
            with self.subTest(path):
                self.merges(brings=brought(CODE), since=[changed(path)])
                if path in OTHERS:
                    self.merges(brings=brought(path))
                    self.merges(brings=brought(path), since=[changed(CODE, PAGE)])

    def test_what_decides_nothing_holds_nothing(self):
        self.merges(brings=brought(PAGE), since=[changed(CODE)])
        self.merges(brings=brought(PAGE), before=[changed(RULE)], since=[changed(TABLE)])

    def test_the_same_change_in_both_merges(self):
        self.merges(brings=brought(RULE), since=[brought(RULE)])
        self.merges(brings=brought(RULE), since=[brought(RULE) | changed(TABLE)])

    def test_a_change_that_main_took_and_took_back_is_judged_with_what_main_has_since(self):
        # The run judged a merge that changed nothing of main, which had the same change. Main has it no more, and the
        # merge gives it back.
        back = {RULE: FILES[RULE]}
        self.waits(STALE, brings=brought(RULE), before=[brought(RULE)], since=[back | changed(TABLE)])
        self.merges(brings=brought(RULE), before=[brought(RULE)], since=[back])

    def test_a_file_that_main_moved_to_where_it_decides_takes_the_change_with_it(self):
        # Neither the pull request nor the merge that was judged has a change of what decides.
        moved = {CODE: None, "rattle/first/src/lib.rt": FILES[CODE]}
        self.waits(STALE, brings=brought(CODE), since=[moved])
        self.merges(brings=brought(PAGE), since=[moved])

    def test_a_list_that_main_made_longer_says_what_decides(self):
        longer = {LIST: json.dumps(sorted([*LISTED, CODE]))}
        self.waits(STALE, brings=brought(CODE), since=[longer])
        self.merges(brings=brought(PAGE), since=[longer])

    def test_a_merge_that_conflicts_waits(self):
        for path in (RULE, CODE):
            with self.subTest(path):
                self.waits(CONFLICT, brings=brought(path), since=[changed(path)])
        self.waits(CONFLICT, brings=brought(CODE), since=[{CODE: None}])
        # The attributes of a branch say how git merges. With this one, two changes of one line would be no conflict.
        self.waits(CONFLICT, brings=brought(CODE) | {".gitattributes": "* merge=union\n"}, since=[changed(CODE)])

    def test_main_that_moves_while_github_answers_the_rest_holds_the_merge(self):
        self.waits(STALE, brings=brought(RULE), since=[{}, changed(OTHER_RULE)])
        self.waits(CONFLICT, brings=brought(RULE), since=[{}, changed(RULE)])
        self.merges(brings=brought(RULE), since=[{}, changed(CODE)])

    def test_a_merge_that_is_made_says_what_was_judged_and_by_which_judges(self):
        commits = Commits(brings=brought(RULE), before=[changed(READER)], since=[changed(CODE)])
        base = git(commits.bare, "rev-parse", f"{commits.judged}^1")
        with contextlib.redirect_stdout(io.StringIO()) as out:
            self.resolve(commits)
        tree = git(commits.bare, "merge-tree", "--write-tree", "main", commits.head)
        said = f"post-merge: the merge is the tree {tree}; {commits.judged} was judged, by the judges of main's {base}"
        self.assertIn(said, out.getvalue().splitlines())

    def test_a_merge_that_waits_asks_for_no_review(self):
        # The reason is what the merge gives main, and not the review that this head lacks as well.
        self.waits(STALE, brings=brought(RULE), since=[changed(TABLE)], reviewed=False)

    def test_the_same_event_is_answered_by_main_as_it_is_then(self):
        # A run of the resolver that is started again, as after GitHub cancelled it in the queue of the merges, has the
        # event of the first one. It reads the pull request, the reviews and main anew.
        commits = Commits(brings=brought(RULE), since=[changed(TABLE)])
        self.waits(STALE, commits)
        commits.commit("main", {TABLE: FILES[TABLE]})
        self.assertEqual(self.resolve(commits)[1]["tested_sha"], MERGED)


class TestedWithMainTests(Resolved):
    """A pull request that is given another base starts no run: the green one that it has is of the base before."""

    def test_a_run_with_main_as_it_was_merges(self):
        self.merges(brings=brought(CODE), before=[changed(PAGE)], since=[changed(OTHER_RULE), changed(READER)])

    def test_a_run_with_another_branch_waits(self):
        # The new file gives main no decision that is new there: point 16 alone would let it go.
        for beside in ({CODE: None}, changed(PAGE), {}):
            for path in ("src/new.rs", RULE):
                with self.subTest(beside=beside, brings=path):
                    commits = Commits(brings=brought(path), beside=beside)
                    said = self.waits(ELSEWHERE, commits)
                    self.assertIn(git(commits.bare, "rev-parse", BESIDE), said)

    def test_a_run_with_another_branch_that_main_has_taken_since(self):
        commits = Commits(brings=brought(PAGE), beside=changed(CODE))
        self.waits(ELSEWHERE, commits)
        # A squash gives main the same files and a commit of its own.
        commits.commit("main", changed(CODE))
        self.waits(ELSEWHERE, commits)
        # A merge puts the commit itself in the history of main, which was never at it.
        commits.take(BESIDE)
        self.assertIn(git(commits.bare, "rev-parse", BESIDE), self.waits(ELSEWHERE, commits))

    def test_a_run_judged_by_a_branch_that_weakened_the_judges_and_took_that_back(self):
        """Each commit of the branch comes to main with its merge. The pull request was judged on the weak one."""
        commits = Commits(brings=brought(PAGE), beside={READER: "accepts all\n"})
        weak = git(commits.bare, "rev-parse", BESIDE)
        commits.commit(BESIDE, {READER: FILES[READER]})
        commits.take(BESIDE)
        commits.commit("main", changed(CODE))
        self.assertIn(weak, self.waits(ELSEWHERE, commits))

    def test_a_run_with_the_main_that_a_merge_made(self):
        commits = Commits(brings=brought(PAGE))
        commits.commit(BESIDE, changed(CODE))
        commits.take(BESIDE)
        commits.kept = called(commits.merge("main", commits.head))
        commits.commit("main", changed(OTHER_RULE))
        self.assertEqual(self.resolve(commits)[1]["tested_sha"], MERGED)

    def test_a_merge_that_needs_no_review_waits_as_well(self):
        with mock.patch.object(ci_resolver, "_is_low_risk", return_value=True):
            commits = Commits(brings=brought(CODE))
            self.assertEqual(self.resolve(commits, reviewed=False)[1]["tested_sha"], MERGED)
            self.waits(ELSEWHERE, brings=brought(CODE), beside=changed(PAGE), reviewed=False)

    def test_a_new_head_is_tested_with_main(self):
        # What the notice asks for: main merged into the branch, whose run is then of main.
        commits = Commits(brings=brought(PAGE), beside=changed(CODE), since=[changed(READER)])
        self.waits(ELSEWHERE, commits)
        commits.head = commits.merge(commits.head, "main")
        commits.judged = commits.merge("main", commits.head)
        commits.kept = called(commits.judged)
        self.assertEqual(self.resolve(commits)[1]["tested_sha"], MERGED)

    def test_the_change_that_a_review_reads_starts_where_the_head_left_main(self):
        commits = Commits(brings=brought(CODE))
        first, left = commits.head, git(commits.bare, "rev-parse", "main")
        head = commits.commit(BRANCH, {CODE: FILES[CODE]} | brought(PAGE))
        with commits.served(), tempfile.TemporaryDirectory() as folder:
            asked = Git(folder, REPO, "the token of the resolver")
            self.assertEqual(asked.start(head), left)
            commits.commit("main", changed(READER))
            self.assertEqual(asked.start(head), left)
            # A review read a change that takes nothing back. From here on the head takes the first commit back.
            commits.take(first)
            self.assertEqual(asked.start(head), first)


class ReadAgainTests(Resolved):
    def test_the_pull_request_is_read_again_once_its_review_is(self):
        # GitHub pins the head of a merge, and nothing else of the pull request.
        # Where the merge only waits, the run is green: main is as it was, and a red run there says otherwise.
        side = {"repo": {"full_name": REPO}}
        for now, exit_code, why in (
            ({"base": {**side, "ref": "other"}}, 1, "PR base is not this main"),
            # Merged there: that commit is none of main.
            ({"base": {**side, "ref": "other"}, "state": "closed", "merged": True, "merge_commit_sha": "e" * 40}, 1,
             "PR base is not this main"),
            ({"head": {**side, "sha": "e" * 40}}, 0, "PR head advanced after testing"),
            ({"labels": [{"name": "hold"}]}, 0, "a label of this pull request says so"),
            ({"labels": [{"name": "Do-Not-Merge"}]}, 0, "a label of this pull request says so"),
            ({"title": "Do not merge: x"}, 0, "the title of this pull request says so"),
            ({"draft": True}, 0, "this pull request is closed, or a draft"),
            ({"state": "closed"}, 0, "this pull request is closed, or a draft"),
        ):
            merged = mock.patch.object(FakeGitHub, "merge", side_effect=AssertionError("it was merged"))
            with self.subTest(why), mock.patch.object(FakeGitHub, "meanwhile", now), merged:
                with self.assertRaisesRegex(PostMergeError, why) as caught:
                    self.resolve(Commits(brings=brought(CODE)))
                self.assertEqual(run_main(caught.exception)[0], exit_code)

    def test_one_that_someone_merged_while_its_review_was_read_is_tested(self):
        # A label or a title holds a merge that is to come, and says nothing of one that was made.
        now = {"state": "closed", "merged": True, "merge_commit_sha": "e" * 40, "title": "Do not merge: x"}
        with mock.patch.object(FakeGitHub, "meanwhile", now):
            api, result = self.resolve(Commits(brings=brought(CODE)))
        self.assertEqual((result["tested_sha"], result["run_tests"], api.puts), ("e" * 40, "true", []))


class AnotherPullRequestTests(Resolved):
    """The same branch has a second pull request, into another base that stands on an older main."""

    def of_the_second(self, commits):
        """Its run: it judged the merge of the same head into the main of before."""
        second = {**self.its.pull, "number": 8, "base": {**self.its.pull["base"], "ref": "next"}}
        self.its.others = [second]
        its_run = {**pipeline(commits), "id": PIPELINE + 90}
        return {**its_run, "referenced_workflows": called(commits.judged, ref="refs/pull/8/merge")}

    def woken(self, commits, own):
        self.its = FakeGitHub(commits)
        theirs = self.of_the_second(commits)
        request = self.its.request
        self.its.request = lambda method, path, body=None: (
            theirs if path.endswith(f"/actions/runs/{theirs['id']}") else request(method, path, body)
        )
        self.its.runs = [theirs, *([pipeline(commits)] if own else [])]
        with commits.served():
            event = {"repository": {"full_name": REPO}, "workflow_run": theirs}
            return ci_resolver.resolve(event, REPO, self.its, FIRST)

    def test_its_run_lets_the_first_one_in_only_on_a_run_of_its_own(self):
        commits = Commits(brings=brought(CODE))
        self.assertEqual(self.woken(commits, own=True)["tested_sha"], MERGED)
        self.assertEqual([path for path, _ in self.its.puts], [f"/repos/{REPO}/pulls/7/merge"])
        with self.assertRaisesRegex(Held, "^merge held: no Pipeline of this pull request ran on this head$"):
            self.woken(Commits(brings=brought(CODE)), own=False)
        self.assertEqual(self.its.puts, [])


class TheJobsOfTheRunThatWokeItTests(Resolved):
    """GitHub gives the run as it ended, and can still give its jobs as they were before that end."""

    GOES_ON = {"status": "in_progress", "conclusion": None, "steps": []}

    def woken(self, by, attempt, *jobs):
        """What the end of this attempt of that run comes to, when GitHub gives its jobs so: each is the one that ended
        well, with these changes."""
        commits = Commits(brings=brought(CODE))
        api, path = FakeGitHub(commits), f"/repos/{REPO}/actions/runs/{by(commits)['id']}"
        waker, request, records = {**by(commits), "run_attempt": attempt}, api.request, api.records
        api.request = lambda method, asked, body=None: waker if asked == path else request(method, asked, body)

        def listed(asked, key=None):
            rows = records(asked, key)
            if asked != f"{path}/jobs?filter=all":
                return rows
            return [
                {**row, **job, "id": 100 * rank + number}
                for rank, job in enumerate(jobs, 1)
                for number, row in enumerate(rows)
            ]

        api.records = listed
        event = {"repository": {"full_name": REPO}, "workflow_run": waker}
        with commits.served():
            try:
                return ci_resolver.resolve(event, REPO, api, FIRST)["tested_sha"], api.puts
            except PostMergeError as error:
                return error, api.puts

    def test_jobs_that_are_older_than_the_event_are_no_answer(self):
        failed = {"run_attempt": 1, "conclusion": "failure", "steps": []}
        for by in (review, pipeline):
            for name, attempt, jobs in (
                ("it goes on", 1, [self.GOES_ON]),
                ("none is there", 1, []),
                ("those of the attempt before", 2, [failed]),
                ("both, and the last goes on", 2, [failed, {**self.GOES_ON, "run_attempt": 2}]),
            ):
                with self.subTest(name, by=by.__name__):
                    error, puts = self.woken(by, attempt, *jobs)
                    self.assertEqual((type(error), puts), (Unanswered, []))
                    said = f"/actions/runs/{REVIEW if by is review else PIPELINE}/jobs?filter=all: as it was before the run ended"
                    self.assertIn(said, str(error))

    def test_the_jobs_as_they_ended_merge(self):
        cut = {"run_attempt": 1, **self.GOES_ON}
        for by in (review, pipeline):
            for attempt, jobs in ((1, [{}]), (2, [cut, {"run_attempt": 2}])):
                with self.subTest(by=by.__name__, attempt=attempt):
                    self.assertEqual(self.woken(by, attempt, *jobs)[0], MERGED)


class UnreadableTests(Resolved):
    """What the pull request would give main is not known. The merge waits, and the notice names the cause."""

    def unread(self, reason, commits=None, **history):
        said = self.waits(reason, commits or Commits(**{"brings": brought(RULE), **history}))
        self.assertIn("what this pull request would give main could not be read", said)

    def fails(self, reason, commits, silent=False):
        """Nothing is merged and the run is red, as when the REST API does not answer: no push would change that. With
        `silent` it is started again."""
        with mock.patch.object(FakeGitHub, "merge", side_effect=AssertionError("it was merged")):
            with self.assertRaises((PostMergeError, OSError)) as caught:
                self.resolve(commits)
        self.assertNotIsInstance(caught.exception, Held)
        self.assertEqual(isinstance(caught.exception, Unanswered), silent)
        self.assertIn(reason, str(caught.exception))
        self.assertEqual(run_main(caught.exception)[0], 1)

    def test_a_run_without_the_record_of_one_proof(self):
        commits = Commits(brings=brought(RULE))
        row = commits.kept[0]
        others = {
            "no workflow was called": [],
            "the same file of another repository was": [{**row, "path": f"other/repository/{WORKFLOW}@main"}],
            "the proof was called at two commits": [row, *called(commits.head)],
            # The Pipeline of another branch names its jobs as it likes, and calls the proof of the commit that it likes.
            "the proof was called at a digest": [{"path": row["path"], "sha": row["sha"]}],
            "it was called at a digest too": [{"path": row["path"], "sha": row["sha"]}, row],
            "the proof was called at a branch": [
                {"path": f"{REPO}/{WORKFLOW}@next", "sha": commits.judged, "ref": "refs/heads/next"}
            ],
            # What it calls so calls the proof with `./`.
            "a workflow of another pull request called it": [
                {"path": f"{REPO}/.github/workflows/around.yml@refs/pull/8/merge", "sha": commits.judged, "ref": "refs/pull/8/merge"},
                *called(commits.judged, ref="refs/pull/8/merge"),
            ],
            "a workflow of a branch called it": called(commits.judged, ref="refs/heads/next"),
        }
        for name, commits.kept in others.items():
            with self.subTest(name):
                self.waits("GitHub does not say which pull request the Pipeline of this head tested", commits)
        for wrong in ({**row, "path": None}, {**row, "sha": "main"}, {**row, "sha": None}, {"path": row["path"]}):
            with self.subTest(wrong):
                commits.kept = [wrong]
                self.waits("GitHub does not say which pull request the Pipeline of this head tested", commits)

    def test_a_run_that_called_no_proof(self):
        commits = Commits(brings=brought(CODE))
        commits.kept = called(commits.judged, ".github/workflows/other.yml")
        self.unread("GitHub names no commit for the proof of this run", commits)

    def test_a_run_whose_calls_are_not_all_of_one_commit_has_none_that_it_judged(self):
        ours, other = "a" * 40, "b" * 40
        for calls in (called(ours) + called(other), called(ours) + called(ours, ref="refs/pull/8/merge")):
            merge = MergeResult({"head_sha": ours, "referenced_workflows": calls}, REPO, self.fail)
            with self.subTest(calls), self.assertRaisesRegex(PostMergeError, "^GitHub names no commit for the proof"):
                merge.judged()

    def test_a_judged_commit_that_is_not_the_merge_of_the_tested_head(self):
        commits = Commits(brings=brought(RULE))
        others = {
            "the head alone": commits.head,
            "a merge of another head": commits.merge("main", commits.commit("another", changed(PAGE))),
            "a merge of main into the head": commits.merge(commits.head, "main"),
        }
        for name, sha in others.items():
            with self.subTest(name):
                commits.kept = called(sha)
                self.unread(f"{sha}, which this run judged, is not the merge of its head", commits)
        commits.kept = called("d" * 40)
        self.fails("git fetch exited 128", commits)

    def test_a_pull_request_that_leaves_the_decisions_of_main_as_they_are_needs_the_record_too(self):
        # It says what the head was tested with.
        commits = Commits(brings=brought(CODE))
        commits.kept = []
        self.waits("GitHub does not say which pull request the Pipeline of this head tested", commits)

    def test_a_git_that_does_not_answer(self):
        commits = Commits(brings=brought(RULE))
        server = commits.server
        with tempfile.TemporaryDirectory() as empty:
            commits.server = f"file://{empty}"
            self.fails("git fetch exited 128", commits)
        # Nothing listens there.
        commits.server = "http://127.0.0.1:9"
        self.fails("git fetch exited 128", commits, silent=True)
        # The same run started again merges once git answers.
        commits.server = server
        self.assertEqual(self.resolve(commits)[1]["tested_sha"], MERGED)
        with mock.patch("ci_resolver.Git", side_effect=OSError("no git")):
            self.fails("no git", Commits(brings=brought(RULE)))

    def test_a_git_that_goes_silent_ends_the_command(self):
        with socket.create_server(("127.0.0.1", 0)) as silent, tempfile.TemporaryDirectory() as folder:
            server = {"GITHUB_SERVER_URL": f"http://127.0.0.1:{silent.getsockname()[1]}"}
            with mock.patch.dict("os.environ", server), mock.patch("ci_git.CALL_SECONDS", 1):
                asked = Git(folder, REPO, "the token of the resolver")
            # The run says so, and starts again.
            with self.assertRaisesRegex(GitUnanswered, "git fetch exited 128"):
                asked.fetch("d" * 40)

    def test_a_git_that_writes_a_byte_that_is_no_text_is_read_all_the_same(self):
        with tempfile.TemporaryDirectory() as folder:
            asked = Git(folder, REPO, "the token of the resolver")
            unanswered = b"\xff: Could not resolve host: github.com"
            for said, kind in ((unanswered, GitUnanswered), (b"\xff: not a tree", GitFailed)):
                done = mock.Mock(returncode=128, stderr=said)
                with self.subTest(said), mock.patch("ci_git.subprocess.run", return_value=done):
                    with self.assertRaises(PostMergeError) as caught:
                        asked.run("fetch")
                    self.assertIs(type(caught.exception), kind)

    def test_a_main_that_git_does_not_have_is_no_answer(self):
        commits = Commits(brings=brought(CODE))
        with commits.served(), tempfile.TemporaryDirectory() as folder:
            asked = Git(folder, REPO, "the token of the resolver")
            left = git(commits.bare, "rev-parse", "main")
            with self.assertRaisesRegex(PostMergeError, "git rev-list exited 128"):
                asked.was_at(left, commits.head)
            self.assertEqual(asked.fetch(commits.head), left)
            self.assertFalse(asked.was_at(left, commits.head))
            self.assertTrue(asked.was_at(left, left))
            # The main that was brought stays the one that is asked about, wherever main goes.
            later = commits.commit("main", changed(READER))
            self.assertEqual(asked.fetch(commits.head), later)
            self.assertEqual((asked.was_at(left, later), asked.was_at(later, left)), (False, True))

    def test_a_list_that_says_nothing(self):
        self.unread(f"the merge has no {LIST}", since=[{LIST: None}])
        twice, turned = '["rattle", "rattle"]', '["scripts/decisions", "rattle"]'
        for text in ("", "{}", "[]", "[1]", twice, turned, '[":(top)"]', '["rattle/"]'):
            with self.subTest(text):
                self.unread("", since=[{LIST: text}])


class RecordTests(unittest.TestCase):
    """What makes the commit that GitHub keeps with the run the one that was judged."""

    pipeline = yaml.safe_load((ROOT / ".github/workflows/pipeline.yml").read_text())["jobs"]

    def test_the_proof_is_called_from_the_commit_that_is_tested(self):
        self.assertEqual(self.pipeline["proof"]["uses"], f"./{WORKFLOW}")
        self.assertNotIn("with", self.pipeline["proof"])
        tested = next(step for step in self.pipeline["contract"]["steps"] if "EXPECTED_SHA" in step.get("env", {}))
        self.assertEqual(tested["env"]["EXPECTED_SHA"], "${{ github.sha }}")

    def test_the_resolver_has_the_files_that_name_what_is_covered(self):
        jobs = yaml.safe_load((ROOT / ".github/workflows/pipeline-post-merge.yml").read_text())["jobs"]
        checkout = jobs["resolve"]["steps"][0]["with"]
        self.assertEqual((checkout["ref"], checkout["sparse-checkout"]), ("refs/heads/main", "scripts"))


if __name__ == "__main__":
    unittest.main()
