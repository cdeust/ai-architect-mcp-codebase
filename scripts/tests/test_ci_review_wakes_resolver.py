"""The review's completion wakes the resolver too, so the merge does not depend on
which of the review and the Pipeline finishes first (ADR-1127)."""

import contextlib
import io
import itertools
from pathlib import Path
import re
import sys
import unittest
from unittest import mock
from urllib.parse import parse_qs, urlsplit

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(ROOT / "scripts/tests")]
import ci_earlier_attempts  # noqa: E402
import ci_pipeline_run  # noqa: E402
import ci_resolver  # noqa: E402
from ci_github import PostMergeError, Refused, Unanswered, is_silent  # noqa: E402
from ci_steps import Held  # noqa: E402
from proved_commits import StillMain  # noqa: E402

WORKFLOWS = ROOT / ".github/workflows"
REPO = "cdeust/ai-architect-mcp-codebase"
HERE, FORK = {"full_name": REPO}, {"full_name": "someone/fork"}
BRANCH, HEAD, NOW, MERGED = "feat/x", "a" * 40, "9" * 40, "c" * 40
NOBODY = "merge held: no pull request of this repository into main has this head now"
NO_PIPELINE = "merge held: no Pipeline of this pull request ran on this head"
STILL_RUNS = "merge held: the last Pipeline of this pull request has not ended on this head"
LAST_FAILED = "merge held: the last Pipeline of this pull request did not succeed on this head"
SAYS_NONE = "merge held: GitHub does not say which pull request the Pipeline of this head tested"
MAY_BE_ITS = "merge held: a Pipeline of this head goes on, and GitHub does not say for which pull request it is"

# What a run of the Pipeline is while it goes on, and once it has ended.
GOES_ON = ({"status": "queued", "conclusion": None}, {"status": "in_progress", "conclusion": None})
ENDED = tuple({"conclusion": end} for end in ("success", "failure", "cancelled", "startup_failure"))


def review(branch=BRANCH, head=HEAD, **changes):
    """A run of the review as GitHub gives it: the default branch's, with its title as its name (ADR-0065)."""
    title = f"PR Review {branch} {head}"
    run = {
        "id": 600,
        "name": title,
        "display_title": title,
        "path": ".github/workflows/claude-review.yml",
        "event": "workflow_run",
        "status": "completed",
        "conclusion": "success",
        "run_attempt": 1,
        "head_branch": "main",
        "head_sha": "f" * 40,
        "head_repository": HERE,
    }
    return {**run, **changes}


def called(number=7, commit="8" * 40):
    """What GitHub keeps of the proof that a Pipeline calls with `./`, at the commit of the run."""
    path = f"{REPO}/.github/workflows/rattle-proof.yml@{commit}"
    return [{"path": path, "sha": commit, "ref": f"refs/pull/{number}/merge"}]


def pipeline(run_id=9, number=7, **changes):
    run = {
        "id": run_id, "name": "Pipeline", "path": ".github/workflows/pipeline.yml", "event": "pull_request",
        "status": "completed", "conclusion": "success", "run_attempt": 1, "head_branch": BRANCH, "head_sha": HEAD,
        "head_repository": HERE, "referenced_workflows": called(number),
    }  # fmt: skip
    return {**run, **changes}


def head_of(branch=BRANCH, sha=HEAD, repo=HERE):
    return {"ref": branch, "sha": sha, "repo": repo}


def attempt(number=1):
    return ci_resolver.Attempt("77", number)


def pull(number=7, base="main", **changes):
    row = {
        "number": number, "state": "open", "merged": False, "merged_at": None, "merge_commit_sha": None,
        "head": head_of(), "base": {"ref": base, "repo": HERE}, "draft": False, "title": "feat: x", "labels": [],
    }  # fmt: skip
    return {**row, **changes}


def merged(**changes):
    done = {"state": "closed", "merged": True, "merged_at": "2026-12-24T10:00:05Z", "merge_commit_sha": MERGED,
            "merged_by": {"login": "github-actions[bot]"}}  # fmt: skip
    return pull(**{**done, **changes})


def push(**changes):
    """The run of main that the push of the merge started."""
    return pipeline(20, **{"event": "push", "head_branch": "main", "head_sha": MERGED, **changes})


def pipeline_jobs(run):
    names = ["contract", "unit", "regression", "proof / proof", "e2e", "merge"]
    systems = "ubuntu", "macos", "windows"
    names += [f"{kind} ({system}-latest)" for kind in ("environment", "install") for system in systems]
    of = {"run_id": run["id"], "run_attempt": 1, "head_sha": run["head_sha"]}
    of |= {"status": "completed", "conclusion": "success"}
    return [{"id": rank, "name": name, **of} for rank, name in enumerate(names, 1)]


# What an attempt writes of a pull request whose merge it is to ask for, of one that it merged, that GitHub refused, and
# that may be merged; and what GitHub gives of such a line to the next one.
ASKED = "::notice title=Merge asked for::#{}\n"
MADE = "::notice title=Merged::#{}\n"
REFUSED = "::notice title=Merge refused::#{}\n"
NAMED = "::notice title=Merge without an answer::#{}\n"
MADE_7 = ("Merged", "#7")
NAMES_7 = ("Merge without an answer", "#7")
# The machine of a job that none took, as GitHub gives it.
WAITED = 0
# How the step that merges can end, beside what GitHub writes of one that did: its machine was lost while it ran, or the
# job did not come to it.
LOST, NEVER = None, "never"


def steps_of(start, end, came_to):
    """The steps of a job that merges, as GitHub gives them."""
    ran = {"status": "completed", "conclusion": came_to, "started_at": start, "completed_at": end}
    lost = {"status": "in_progress", "conclusion": None, "started_at": start, "completed_at": None}
    to_come = {"status": "pending", "conclusion": None, "started_at": None, "completed_at": None}
    merging = {LOST: lost, NEVER: to_come}.get(came_to, ran)
    checkout = lost if came_to == NEVER else {**ran, "conclusion": "success"}
    after = to_come if came_to in (LOST, NEVER) else {**ran, "conclusion": "success"}
    names = "Checkout the resolver from the default branch", "Resolve protected merge", "Complete job"
    return [{"name": name, **how} for name, how in zip(names, (checkout, merging, after))]


class Github:
    """The pull requests and the runs of the Pipeline, filtered as GitHub filters them. `merges` are those merged, and
    `spans` when the job that merges ran in each earlier attempt of the resolver's run: None if the attempt had no such
    job, and WAITED after the two times if no machine took it. `notes` are the annotations of that job in each of them,
    as title and message, and `ends` how its step that merges ended: in failure if it wrote one, and with its machine
    lost if it did not, when nothing else is said. `fails` is what a request ends with. The commit of a merge is made a
    second before the pull request says that it was merged."""

    token = "the token of the resolver"

    def __init__(self, runs, pulls=None, filters=True):
        self.runs, self.pulls, self.filters = list(runs), [pull()] if pulls is None else list(pulls), filters
        self.asked, self.merges, self.spans, self.fails, self.pushes, self.notes = [], [], [], {}, [], {}
        self.ends = {}

    def records(self, path, key=None):
        self.asked.append(path)
        url = urlsplit(path.removeprefix(f"/repos/{REPO}/"))
        asked = {name: values[0] for name, values in parse_qs(url.query).items()}
        # The runs and the jobs come in an object, under this name. The other lists are the whole answer.
        assert key == {"runs": "workflow_runs", "jobs": "jobs"}.get(url.path.rpartition("/")[2]), (path, key)
        if url.path == "pulls":
            assert asked.keys() == {"state", "base", "head"} and asked["state"] == "open", asked
            wanted = asked["base"], asked["head"]
            return [
                row for row in self.pulls
                if row["state"] == "open" and wanted == (row["base"]["ref"], self.named(row["head"]))
            ]  # fmt: skip
        if url.path == "commits":
            assert asked.keys() == {"sha", "since"} and asked["sha"] == "main", asked
            of_main = [row for row in self.pulls if row["merged_at"] and row["base"]["ref"] == "main"]
            made = {row["merge_commit_sha"]: self.made(row) for row in of_main}
            return [
                {"sha": sha, "commit": {"committer": {"date": at}, "author": {"date": "2026-12-01T00:00:00Z"}}}
                for sha, at in sorted(made.items(), key=lambda one: one[1], reverse=True)
                if at >= asked["since"]
            ]
        if found := re.fullmatch(r"commits/([0-9a-f]{40})/pulls", url.path):
            # Those that have the commit, their head or under it, but none that was closed without a merge. A list does
            # not say who merged.
            having = [
                {name: value for name, value in row.items() if name not in ("merged", "merged_by")}
                for row in self.pulls
                if found[1] in (row["head"]["sha"], row["merge_commit_sha"], *row.get("under", ()))
            ]
            return [row for row in having if row["state"] == "open" or row["merged_at"]]
        if url.path == "actions/workflows/pipeline.yml/runs":
            assert asked.keys() == {"event", "head_sha"}, asked
            if asked["event"] == "push":
                return [run for run in self.pushes if run["head_sha"] == asked["head_sha"]]
            assert asked["event"] == "pull_request", asked
            wanted = {"head_sha": asked["head_sha"], "event": "pull_request"}
            return [run for run in self.runs if not self.filters or wanted.items() <= run.items()]
        if found := re.fullmatch(r"check-runs/([0-9]+)/annotations", url.path):
            rank = int(found[1]) - 700
            assert rank <= len(self.spans) and self.spans[rank - 1][2:] in ((), (7,)), "no job of an earlier attempt"
            # The machine sends the first ten notices of a step, and no later one.
            # Read once, as GitHub.records gives them.
            return iter([{"title": title, "message": message} for title, message in self.notes.get(rank, ())[:10]])
        found = re.fullmatch(r"actions/runs/([0-9]+)/jobs", url.path)
        assert found and asked == {"filter": "all"}, path
        if found[1] == "77":
            # Those that need the job that merges began since.
            late, now = "2026-12-25T00:00:00Z", len(self.spans) + 1
            lost = steps_of("2026-12-24T09:00:00Z", late, LOST)
            rows = [("pipeline / resolve", now, "2026-12-24T09:00:00Z", late, 7, 700 + now, lost)]
            for rank, span in enumerate(self.spans, 1):
                if span:
                    start, end, runner = (*span, 7)[:3]
                    ended = self.ends.get(rank, "failure" if rank in self.notes else LOST)
                    its = steps_of(start, end, ended) if runner else []
                    rows += [("pipeline / resolve", rank, start, end, runner, 700 + rank, its)]
                    rows += [("pipeline / unit", rank, end, late, 8, 1, steps_of(end, late, LOST))]
            names = "name", "run_attempt", "started_at", "completed_at", "runner_id", "id", "steps"
            return [dict(zip(names, row)) for row in rows]
        return pipeline_jobs(self.run(int(found[1])))

    @staticmethod
    def made(row):
        return f"{row['merged_at'][:-3]}{int(row['merged_at'][-3:-1]) - 1:02}Z"

    @staticmethod
    def named(head):
        return f"{(head['repo'] or {'full_name': '/'})['full_name'].split('/')[0]}:{head['ref']}"

    def run(self, number):
        return next(run for run in self.runs if run["id"] == number)

    def request(self, method, path, body=None):
        self.asked.append(path)
        if (method, path) in self.fails:
            raise self.fails[method, path]
        if (method, path) == ("POST", "/graphql"):
            owner, name = REPO.split("/")
            asked = {"owner": owner, "name": name, "after": None}
            assert body["variables"] in [{**asked, "number": row["number"]} for row in self.pulls], body
            threads = {"pageInfo": {"hasNextPage": False, "endCursor": None}, "nodes": []}
            return {"data": {"repository": {"pullRequest": {"reviewThreads": threads}}}}
        kind, number = re.fullmatch(rf"/repos/{REPO}/(pulls|actions/runs)/([0-9]+)", path).groups()
        assert method == "GET", method
        if kind == "pulls":
            return dict(next(row for row in self.pulls if row["number"] == int(number)))
        return dict(self.run(int(number)))


class ReviewWakesResolverTests(unittest.TestCase):
    def resolved(self, waker, api, number=1, merging=None):
        """What the resolver does when this run woke it: the pull request that it merged or found merged, or why none.
        `waits` is whether the run then ends green, and `merging` what asks for the merge, if not the stand-in."""
        if waker["event"] == "pull_request" and waker not in api.runs:
            api.runs.append(waker)

        runs = {}

        def let_in(pr, merge, *_):
            runs[pr["number"]] = merge.run["id"]
            StillMain.let_in(pr, merge)

        def merge(pr, *_):
            if ("PUT", pr["number"]) in api.fails:
                raise api.fails["PUT", pr["number"]]
            api.merges.append((pr["number"], runs[pr["number"]]))
            return False, MERGED

        reads = mock.patch.multiple(
            ci_resolver,
            Git=StillMain,
            _let_in=let_in,
            _merge=merging or merge,
            _confirm_pr_merge=lambda *_: None,
        )
        event = {"repository": HERE, "workflow_run": waker}
        try:
            with reads:
                self.given = ci_resolver.resolve(event, REPO, api, attempt(number))
            return self.given["pr_number"]
        except PostMergeError as refused:
            self.error, self.waits = refused, isinstance(refused, Held)
            return str(refused)

    def held(self, waker, api, message, waits=True):
        self.assertEqual(self.resolved(waker, api)[: len(message)], message)
        self.assertEqual((self.waits, api.merges), (waits, []))

    def test_the_newest_pipeline_of_the_pull_request_is_the_one(self):
        for waker in (review(), pipeline(5)):
            for runs in ([pipeline(5), pipeline(9)], [pipeline(9), pipeline(5)]):
                with self.subTest(waker=waker["name"], first=runs[0]["id"]):
                    api = Github(runs)
                    self.assertEqual(self.resolved(waker, api), "7")
                    self.assertEqual(api.merges, [(7, 9)])
                    self.assertEqual((self.given["tested_sha"], self.given["run_tests"]), (MERGED, "true"))
                    path = f"/repos/{REPO}/actions/workflows/pipeline.yml/runs"
                    self.assertIn(f"{path}?head_sha={HEAD}&event=pull_request", api.asked)

    def test_an_older_run_that_succeeded_stands_in_for_no_newer_one(self):
        """A pull request that is closed and opened again at the same head has a new run, on the main of then."""
        for change, said in (
            ({"conclusion": "failure"}, LAST_FAILED),
            ({"conclusion": "cancelled"}, LAST_FAILED),
            ({"status": "in_progress", "conclusion": None}, STILL_RUNS),
            ({"status": "queued", "conclusion": None}, STILL_RUNS),
        ):
            for runs in ([pipeline(5), pipeline(9, **change)], [pipeline(9, **change), pipeline(5)]):
                with self.subTest(change=change, first=runs[0]["id"]):
                    self.held(review(), Github(runs), said)
                    # And an older one of these takes nothing from one that succeeded since.
                    api = Github([{**run, "id": 14 - run["id"]} for run in runs])
                    self.assertEqual((self.resolved(review(), api), api.merges), ("7", [(7, 9)]))

    def test_a_run_that_names_no_pull_request_merges_none(self):
        """This branch goes into a release too, whose Pipeline calls no proof: GitHub names no pull request in a run of
        it, whatever became of it, and it can be newer than the one that tested this one."""
        pulls = [pull(), pull(8, "release")]
        for end, said in (*((end, MAY_BE_ITS) for end in GOES_ON), *((end, SAYS_NONE) for end in ENDED)):
            unnamed = pipeline(9, referenced_workflows=[], **end)
            with self.subTest(end):
                self.held(review(), Github([unnamed], pulls), said)
                self.held(review(), Github([pipeline(5, conclusion="failure"), unnamed], pulls), LAST_FAILED)
                self.held(review(), Github([pipeline(5, status="queued"), unnamed], pulls), STILL_RUNS)

    def test_a_newer_one_that_may_be_of_this_pull_request_is_waited_for(self):
        """The branch was opened again: its new Pipeline is on a later merge than the one that succeeded. One that ended
        is of a file that calls no proof, or did not start, and keeps nothing from the run that names this one."""
        its = pipeline(5)
        for end in GOES_ON:
            for others in ([], [pipeline(7, referenced_workflows=[], conclusion="failure")]):
                with self.subTest(end, others=len(others)):
                    newer = pipeline(9, referenced_workflows=[], **end)
                    self.held(review(), Github([its, *others, newer]), f"{MAY_BE_ITS} (run 9)")
                    two = [{**newer, "id": 8}, newer]
                    self.held(review(), Github([its, *others, *two]), f"{MAY_BE_ITS} (run 9, 8)")
                    # An older one is of an older merge, whatever becomes of it.
                    api = Github([{**newer, "id": 4}, its, *others])
                    self.assertEqual((self.resolved(review(), api), api.merges), ("7", [(7, 5)]))
        for end in ENDED:
            with self.subTest(end):
                api = Github([its, pipeline(9, referenced_workflows=[], **end)])
                self.assertEqual((self.resolved(review(), api), api.merges), ("7", [(7, 5)]))

    def test_its_end_wakes_the_merge_that_waited_for_it(self):
        """Whatever became of it: nothing else would look at that merge again."""
        for end in ENDED:
            newer = pipeline(9, referenced_workflows=[], **end)
            with self.subTest(end):
                api = Github([pipeline(5), newer])
                self.assertEqual((self.resolved(newer, api), api.merges), ("7", [(7, 5)]))
                self.held(newer, Github([newer]), SAYS_NONE)

    def test_a_red_check_that_it_leaves_holds_the_merge_until_a_push(self):
        """It had a job `merge`, from an older file, and GitHub keeps the check of that job with the commit. No run that
        ends later takes it away, so the run of the resolver is red, as for every merge that GitHub refuses."""
        says = 'Required status check "merge" is failing.'
        self.assertFalse(is_silent(405, says))
        newer = pipeline(9, referenced_workflows=[], conclusion="failure")
        api = Github([pipeline(5), newer], [pull(draft=False)])
        request = api.request

        def answers(method, path, body=None):
            if method == "PUT":
                raise Refused(f"GitHub PUT {path}: HTTP 405", 405)
            return request(method, path, body)

        api.request = answers
        with contextlib.redirect_stdout(io.StringIO()) as out:
            error = self.resolved(newer, api, merging=ci_resolver._merge)
        self.assertEqual((error, self.waits), (f"GitHub PUT /repos/{REPO}/pulls/7/merge: HTTP 405", False))
        self.assertEqual(out.getvalue(), ASKED.format(7) + REFUSED.format(7))

    def test_one_that_ended_meanwhile_is_waited_for_no_longer(self):
        """GitHub can list a run as it was before its end, also to the run that this end woke."""
        listed = pipeline(9, referenced_workflows=[], status="in_progress", conclusion=None)
        now, path = {"status": "completed", "conclusion": "failure"}, f"/repos/{REPO}/actions/runs/9"
        for name, change, said in (
            ("it failed", now, None),
            ("it is of another one", {**now, "referenced_workflows": called(8)}, None),
            ("it is of this one", {**now, "referenced_workflows": called()}, LAST_FAILED),
            ("it goes on", {}, MAY_BE_ITS),
            ("it goes on, of another one", {"referenced_workflows": called(8)}, None),
            ("it goes on, of this one", {"referenced_workflows": called()}, STILL_RUNS),
        ):
            # A named one that failed lets nothing in, so only the one that is still unnamed is judged for its end.
            for waker in (review(), *([{**listed, **now}] if change == now else [])):
                with self.subTest(name, waker=waker["name"]):
                    api = Github([pipeline(5), listed])
                    self.reads(api, path, [{**listed, **change}])
                    if said is None:
                        self.assertEqual((self.resolved(waker, api), api.merges), ("7", [(7, 5)]))
                    else:
                        self.held(waker, api, said)

    def test_the_run_that_decides_is_read_after_its_jobs(self):
        """GitHub lists a run, and gives its jobs, for a while as its last attempt left them."""
        listed = pipeline(5)
        for change, said in (
            ({"run_attempt": 2, "status": "queued", "conclusion": None}, STILL_RUNS),
            ({"run_attempt": 2, "conclusion": "failure"}, LAST_FAILED),
            ({"id": 6}, "source run identity changed"),
            ({"referenced_workflows": called(8)}, NO_PIPELINE),
            ({"referenced_workflows": []}, SAYS_NONE),
        ):
            with self.subTest(change):
                api, runs = Github([listed]), f"/repos/{REPO}/actions/runs/5"
                self.reads(api, runs, [listed, {**listed, **change}])
                self.held(review(), api, said, waits=change.get("id") is None)
                asked = [path for path in api.asked if path.startswith(runs)]
                # The jobs of an attempt that ended too are read again, with the run after them.
                again = [f"{runs}/jobs?filter=all", runs] if change.get("conclusion") else []
                self.assertEqual(asked, [runs, f"{runs}/jobs?filter=all", runs, *again])

    def test_a_run_that_was_started_again_and_ended_well_meanwhile_merges(self):
        """The jobs that count are those of its last attempt alone, which are read again."""
        listed, runs = pipeline(5), f"/repos/{REPO}/actions/runs/5"
        api = Github([listed])
        self.reads(api, runs, [listed, {**listed, "run_attempt": 2}])
        self.assertEqual((self.resolved(review(), api), api.merges), ("7", [(7, 5)]))
        # Those of each attempt, those of the last one again with everything, and once more before the merge.
        self.assertEqual(api.asked.count(f"{runs}/jobs?filter=all"), 4)

    def test_the_jobs_of_a_run_that_goes_on_are_not_read(self):
        """They are those of the moment: one that has not ended says nothing of a run that ends a second later."""
        listed, runs = pipeline(5), f"/repos/{REPO}/actions/runs/5"
        api = Github([listed])
        self.reads(api, runs, [{**listed, "status": "in_progress", "conclusion": None}, listed])
        self.held(review(), api, STILL_RUNS)
        self.assertEqual([path for path in api.asked if path.startswith(runs)], [runs])

    def reads(self, api, path, answers):
        """GitHub gives these answers in turn for that path, and the last one from then on."""
        request, left = api.request, list(answers)

        def now(method, asked, body=None):
            if asked != path:
                return request(method, asked, body)
            api.asked.append(asked)
            return left.pop(0) if len(left) > 1 else left[0]

        api.request = now

    def test_the_pipeline_of_another_pull_request_on_the_same_commit_is_not_the_one(self):
        """It can be the newest, and it tested another merge: that of a branch put on the commit, of a stranger, or of
        this very branch into another base, which can be an older main."""
        for name, other in {
            "of another branch": pipeline(9, 8, head_branch="decoy"),
            "of a stranger": pipeline(9, 8, head_repository=FORK),
            "of a fork that is gone": pipeline(9, 8, head_repository=None),
            "of this branch into another base": pipeline(9, 8),
        }.items():
            for waker in (review(), pipeline(5), other):
                with self.subTest(name, waker=waker["name"], id=waker["id"]):
                    api = Github([pipeline(5), other])
                    self.assertEqual((self.resolved(waker, api), api.merges), ("7", [(7, 5)]))
                    if waker["id"] != 5:
                        self.held(waker, Github([pipeline(5, conclusion="failure"), other]), LAST_FAILED)
                        self.held(waker, Github([other]), NO_PIPELINE)

    def test_a_check_that_ends_lets_in_whatever_pull_request_has_the_commit(self):
        """GitHub keeps a required check with the commit. While that of another pull request runs there, the merge of
        this one is refused, and nothing else would ask for it again."""
        for name, other, waker in (
            ("another branch, closed since", pull(8, state="closed", head=head_of("decoy")), {"head_branch": "decoy"}),
            ("a stranger's", pull(8, head=head_of("x", repo=FORK)), {"head_branch": "x", "head_repository": FORK}),
            ("this branch, into another base", pull(8, base="next"), {}),
        ):
            for pulls in ([pull(), other], [other, pull()]):
                with self.subTest(name, first=pulls[0]["number"]):
                    api = Github([pipeline(5)], pulls)
                    self.assertEqual(self.resolved(pipeline(9, 8, **waker), api), "7")
                    self.assertEqual(api.merges, [(7, 5)])

    def test_its_own_pull_request_comes_first_and_one_is_merged(self):
        theirs, decoy = pull(8, head=head_of("decoy")), pipeline(9, 8, head_branch="decoy")
        for waker, first in ((decoy, 8), (pipeline(5), 7), (review(), 7), (review("decoy"), 8)):
            for pulls in ([pull(), theirs], [theirs, pull()]):
                with self.subTest(first=first, listed=pulls[0]["number"]):
                    api = Github([pipeline(5), decoy], pulls)
                    self.assertEqual(self.resolved(waker, api), str(first))
                    self.assertEqual([number for number, _ in api.merges], [first])

    def test_what_holds_each_of_them_is_said(self):
        api = Github([], [pull(), pull(8, head=head_of("decoy"))])
        self.held(review(), api, f"#7: {NO_PIPELINE}; #8: {NO_PIPELINE}")

    def test_a_merge_that_was_made_is_tested_for_its_own_run_alone(self):
        """A second pull request of the branch, into another base, has the commit too: its Pipeline says nothing of the
        first one, which was merged, tested and has closed its issues."""
        both = [merged(), pull(8, base="release/1.0")]
        self.held(pipeline(9, 8), Github([pipeline(5)], both), NOBODY)
        whys = "Test the confirmed protected merge commit", "Another run merged it, and tests the merge commit"
        for waker, tested, why in ((pipeline(5), "true", whys[0]), (review(), "false", whys[1])):
            with self.subTest(waker["name"]):
                api = Github([pipeline(5), pipeline(9, 8)], both)
                self.assertEqual(self.resolved(waker, api), "7")
                whole = {"tested_sha": MERGED, "run_tests": tested, "pr_number": "7", "reason": why}
                self.assertEqual((self.given, api.merges), (whole, []))

    def test_a_merge_by_a_person_is_tested_unless_a_run_of_main_does(self):
        """Its push starts a run of main. A person or a newer push can cancel that run, and a message of the commit can
        say that nothing runs."""
        cancelled, to_come = push(conclusion="cancelled"), push(status="queued", conclusion=None)
        for by in ({"login": "cdeust"}, None):
            for waker in (review(), pipeline(5)):
                for pushes, tested in (([], "true"), ([cancelled], "true"), ([cancelled, to_come], "false")):
                    with self.subTest(by=by, waker=waker["name"], pushes=len(pushes)):
                        api = Github([pipeline(5)], [merged(merged_by=by)])
                        api.pushes = pushes
                        self.assertEqual((self.resolved(waker, api), api.merges), ("7", []))
                        self.assertEqual((self.given["tested_sha"], self.given["run_tests"]), (MERGED, tested))
                        covered = self.given["reason"] == "An exact-SHA main push Pipeline already exists"
                        self.assertEqual(covered, tested == "false")

    def test_a_run_of_main_that_has_not_ended_tests_it_whatever_it_waits_for(self):
        for status in ("queued", "in_progress", "waiting", "pending", "requested"):
            with self.subTest(status):
                api = Github([pipeline(5)], [merged(merged_by={"login": "cdeust"})])
                api.pushes = [push(status=status, conclusion=None)]
                self.assertEqual((self.resolved(review(), api), self.given["run_tests"]), ("7", "false"))

    def test_a_run_that_is_started_again_tests_what_it_merged_whoever_woke_it(self):
        """The run of pull request 8 merged 7, which waited for its check alone, and stopped before it said so."""
        end = {"head_branch": "decoy"}
        for name, other, waker in (
            ("this branch, into another base", pull(8, base="next"), {}),
            ("another branch, that is ready too", pull(8, head=head_of("decoy")), end),
            ("another branch, as a draft", pull(8, head=head_of("decoy"), draft=True), end),
        ):
            theirs = pipeline(9, 8, **waker)
            for pulls in ([merged(), other], [other, merged()]):
                with self.subTest(name, first=pulls[0]["number"]):
                    api = Github([pipeline(5), theirs], pulls)
                    api.spans = [("2026-12-24T10:00:00Z", "2026-12-24T10:00:05Z")]
                    self.assertEqual((self.resolved(theirs, api, number=2), api.merges), ("7", []))
                    self.assertEqual((self.given["tested_sha"], self.given["run_tests"]), (MERGED, "true"))
                    # Nor is another one asked about once this one has no answer.
                    api.fails = {("GET", f"/repos/{REPO}/pulls/7"): Unanswered("HTTP 502", 502)}
                    self.assertEqual((self.resolved(theirs, api, number=2), api.merges), ("HTTP 502", []))

    def test_a_merge_that_was_made_is_tested_whatever_its_pipeline_became(self):
        for runs in ([], [pipeline(5), pipeline(9, conclusion="failure")], [pipeline(5, status="in_progress")]):
            with self.subTest(runs=len(runs)):
                api = Github(runs, [merged()])
                self.assertEqual(self.resolved(pipeline(), api), "7")
                self.assertEqual((self.given["tested_sha"], self.given["run_tests"]), (MERGED, "true"))

    def test_whose_the_run_is_that_woke_it_is_asked_of_github(self):
        """Nothing says that an event has the workflows that its run called."""
        event = {name: value for name, value in pipeline(5).items() if name != "referenced_workflows"}
        woken = ci_resolver._woken_by({"repository": HERE, "workflow_run": event}, REPO, Github([pipeline(5)]))
        self.assertEqual([woken.is_own(pull(number)) for number in (7, 8)], [True, False])

    def test_a_run_that_is_started_again_leaves_what_another_one_merged(self):
        for name, span in {
            "before it": ("2026-12-24T10:00:06Z", "2026-12-24T10:00:09Z"),
            "between two attempts": ("2026-12-24T09:00:00Z", "2026-12-24T10:00:04Z"),
        }.items():
            with self.subTest(name):
                theirs = pipeline(9, 8, head_branch="decoy")
                api = Github([pipeline(5), theirs], [merged(), pull(8, head=head_of("decoy"))])
                api.spans = [span]
                self.assertEqual((self.resolved(theirs, api, number=2), api.merges), ("8", [(8, 9)]))

    def test_what_it_merged_is_found_whatever_became_of_the_branch(self):
        """The run that woke it names a branch and a head. Both have moved on since the merge, which nothing else tests:
        the merge of a job starts no run of main."""
        old, theirs = "1" * 40, head_of("decoy", sha=NOW)
        for name, pulls, waker in (
            ("a review of an older head", [merged()], review(head=old)),
            ("a new one of the branch", [merged(), pull(12, head=head_of(sha=NOW))], review()),
            ("a new one of it, at an older head", [merged(), pull(12, head=head_of(sha=NOW))], review(head=old)),
            ("another branch of the commit, which moved and is closed",
             [merged(), pull(8, head=theirs, state="closed")], review("decoy")),
            ("the same, by an older head", [merged(), pull(8, head=theirs, state="closed")], review("decoy", old)),
        ):  # fmt: skip
            for given in (pulls, pulls[::-1]):
                with self.subTest(name, first=given[0]["number"]):
                    others = pipeline(9, 12, head_sha=NOW), pipeline(10, 8, head_branch="decoy", head_sha=NOW)
                    api = Github([pipeline(5), *others], given)
                    api.spans = [("2026-12-24T10:00:00Z", "2026-12-24T10:00:05Z")]
                    self.assertEqual((self.resolved(waker, api, number=2), api.merges), ("7", []))
                    self.assertEqual((self.given["tested_sha"], self.given["run_tests"]), (MERGED, "true"))

    def test_what_github_merged_after_the_attempt_that_asked_for_it_is_found(self):
        """The request ended with a 502, and the merge came once the job had ended. Another pull request of the commit
        woke the run, or a review of an older head."""
        old, later = "1" * 40, "2026-12-24T10:09:00Z"
        for name, pulls, waker in (
            ("another one woke it", [merged(merged_at=later), pull(8, head=head_of("decoy"))],
             pipeline(9, 8, head_branch="decoy", conclusion="success")),
            ("an older head", [merged(merged_at=later)], review(head=old)),
            ("the branch moved on", [merged(merged_at=later), pull(12, head=head_of(sha=NOW))], review()),
            ("another branch, which moved on", [merged(merged_at=later), pull(8, head=head_of("decoy", NOW))],
             review("decoy")),
            ("a person merged it", [merged(merged_at=later, merged_by={"login": "cdeust"})], review(head=old)),
        ):  # fmt: skip
            for end in ("2026-12-24T10:00:09Z", "2026-12-24T10:20:00Z"):
                span = "2026-12-24T10:00:00Z", end
                with self.subTest(name, span=span):
                    api = Github([pipeline(5)], pulls)
                    api.spans, api.notes = [span], {1: [("Not merged", "#8"), NAMES_7]}
                    self.assertEqual((self.resolved(waker, api, number=2), api.merges), ("7", []))
                    self.assertEqual((self.given["tested_sha"], self.given["run_tests"]), (MERGED, "true"))

    def test_each_earlier_attempt_can_have_named_one(self):
        for rank in (1, 2):
            with self.subTest(rank):
                api = Github([pipeline(5)], [merged(merged_at="2026-12-24T11:00:00Z")])
                api.spans = [
                    ("2026-12-24T10:00:00Z", "2026-12-24T10:00:09Z"),
                    ("2026-12-24T10:10:00Z", "2026-12-24T10:10:09Z"),
                ]
                api.notes = {rank: [NAMES_7]}
                self.assertEqual((self.resolved(review("gone"), api, number=3), api.merges), ("7", []))

    def test_one_that_was_named_and_is_not_merged_into_main_is_judged_as_any_other(self):
        elsewhere = merged(number=3, base="release/1", merge_commit_sha="e" * 40)
        for name, pulls, note in (
            ("not merged", [pull()], NAMES_7),
            ("merged into a release", [pull(), elsewhere], (NAMES_7[0], "#3")),
            ("another title", [pull(), merged(number=3)], ("Not merged", "#3")),
            ("no number", [pull(), merged(number=3)], (NAMES_7[0], "3")),
            ("more than a number", [pull(), merged(number=3)], (NAMES_7[0], "#3: HTTP 502")),
            ("no text", [pull()], (NAMES_7[0], None)),
            ("no title", [pull(), merged(number=3)], (None, "#3")),
        ):
            with self.subTest(name):
                api = Github([pipeline(5)], pulls)
                api.spans, api.notes = [("2026-12-24T09:00:00Z", "2026-12-24T09:00:09Z")], {1: [note]}
                self.assertEqual((self.resolved(review(), api, number=2), api.merges), ("7", [(7, 5)]))

    def test_one_that_was_named_and_is_still_open_keeps_no_other_from_its_merge(self):
        """Something holds it by now. The one that is ready on the same commit has no other run to come."""
        for change, said in (({"conclusion": "failure"}, LAST_FAILED), ({"referenced_workflows": []}, SAYS_NONE)):
            with self.subTest(said):
                runs = [pipeline(5, **change), pipeline(9, 8, head_branch="decoy")]
                api = Github(runs, [pull(), pull(8, head=head_of("decoy"))])
                api.spans, api.notes = [("2026-12-24T10:00:00Z", "2026-12-24T10:00:09Z")], {1: [NAMES_7]}
                with contextlib.redirect_stdout(io.StringIO()) as out:
                    self.assertEqual((self.resolved(review(), api, number=2), api.merges), ("8", [(8, 9)]))
                self.assertIn(said, out.getvalue())

    def test_a_merge_that_github_still_works_on_ends_the_run_until_it_is_made(self):
        """Its answers: 502, then `Merge already in progress` while the pull request is open, then it is merged."""
        theirs = pipeline(9, 8, head_branch="decoy")
        api = Github([pipeline(5), theirs], [pull(), pull(8, head=head_of("decoy"))])
        request, says = api.request, [Unanswered("HTTP 502", 502), Unanswered("HTTP 405", None)]

        def answers(method, path, body=None):
            if method != "PUT":
                return request(method, path, body)
            raise says.pop(0)

        api.request = answers
        for number, said in ((1, "HTTP 502"), (2, "HTTP 405")):
            with contextlib.redirect_stdout(io.StringIO()) as out:
                self.assertEqual(self.resolved(pipeline(5), api, number=number, merging=ci_resolver._merge), said)
            self.assertIsInstance(self.error, Unanswered)
            self.assertEqual(out.getvalue(), ASKED.format(7) + NAMED.format(7))
            api.spans.append((f"2026-12-24T10:0{number}:00Z", f"2026-12-24T10:0{number}:09Z"))
            api.notes[number] = [NAMES_7]
        api.pulls[0] = merged(merged_at="2026-12-24T10:15:00Z")
        self.assertEqual(self.resolved(theirs, api, number=3, merging=ci_resolver._merge), "7")
        self.assertEqual((self.given["tested_sha"], self.given["run_tests"]), (MERGED, "true"))

    def test_what_a_person_merged_meanwhile_is_not_its_own(self):
        """It has a run of main, and it would hide the one that this run was started for."""
        by_hand = {"merged_by": {"login": "cdeust"}, "merge_commit_sha": "e" * 40, "head": head_of("feat/y", "1" * 40)}
        span = [("2026-12-24T10:00:00Z", "2026-12-24T10:00:09Z")]
        for gone in ({"login": "cdeust"}, None):
            with self.subTest(gone):
                api = Github([pipeline(5)], [merged(number=3, **{**by_hand, "merged_by": gone}), pull()])
                api.spans = span
                self.assertEqual((self.resolved(review(), api, number=2), api.merges), ("7", [(7, 5)]))
                # Beside one that it merged itself, whichever was the last.
                for at in ("2026-12-24T10:00:03Z", "2026-12-24T10:00:08Z"):
                    theirs = merged(number=3, merged_at=at, **{**by_hand, "merged_by": gone})
                    api = Github([pipeline(5)], [theirs, merged()])
                    api.spans = span
                    self.assertEqual((self.resolved(review(), api, number=2), api.merges), ("7", []))

    def test_what_has_the_commit_of_the_merge_without_being_it_is_left_out(self):
        """A pull request that was merged into a release, by another workflow, can hold that commit of main."""
        for at in ("2026-12-24T11:00:00Z", "2026-12-24T10:00:02Z"):
            with self.subTest(at):
                other = merged(number=3, base="release/1", merge_commit_sha="e" * 40, under=[MERGED], merged_at=at)
                api = Github([pipeline(5)], [other, merged()])
                api.spans = [("2026-12-24T10:00:00Z", "2026-12-24T10:00:05Z")]
                # A review of an older head, so that none of the two is the one that the run came for.
                self.assertEqual((self.resolved(review("gone", "2" * 40), api, number=2), api.merges), ("7", []))

    def test_it_looks_at_main_since_the_first_of_its_attempts(self):
        api = Github([pipeline(5)], [merged()])
        api.spans = [("2026-12-24T10:00:00Z", "2026-12-24T10:00:05Z"), ("2026-12-24T10:10:00Z", "2026-12-24T10:10:09Z")]
        self.assertEqual(self.resolved(review("gone"), api, number=3), "7")
        self.assertIn(f"/repos/{REPO}/commits?sha=main&since=2026-12-24T10:00:00Z", api.asked)

    def test_the_attempts_come_in_any_order(self):
        api = Github([pipeline(5)], [merged()])
        api.spans = [("2026-12-24T10:10:00Z", "2026-12-24T10:10:09Z"), ("2026-12-24T10:00:00Z", "2026-12-24T10:00:05Z")]
        self.assertEqual((self.resolved(review("gone"), api, number=3), api.merges), ("7", []))

    def test_what_a_later_attempt_merged_is_found_too(self):
        api = Github([pipeline(5)], [merged()])
        api.spans = [("2026-12-24T09:30:00Z", "2026-12-24T09:30:09Z"), ("2026-12-24T10:00:00Z", "2026-12-24T10:00:05Z")]
        self.assertEqual((self.resolved(review("gone"), api, number=3), api.merges), ("7", []))

    def test_what_another_run_merged_while_none_of_its_attempts_ran_is_not_its_own(self):
        """Taken for its own, it would be tested twice, and the pull request that this run came for would never
        merge."""
        theirs = merged(number=3, merge_commit_sha="e" * 40, head=head_of("feat/y", "1" * 40))
        for name, spans in {
            "between two attempts": [
                ("2026-12-24T09:50:00Z", "2026-12-24T09:50:09Z"), ("2026-12-24T10:10:00Z", "2026-12-24T10:10:09Z"),
            ],
            # Its job had no machine, or was cancelled in the queue of the merges.
            "while it waited": [("2026-12-24T10:00:00Z", "2026-12-24T10:16:02Z", WAITED)],
            "while it waited, without a machine named": [("2026-12-24T10:00:00Z", "2026-12-24T10:16:02Z", None)],
        }.items():
            with self.subTest(name):
                api = Github([pipeline(5)], [theirs, pull()])
                api.spans = spans
                self.assertEqual((self.resolved(review(), api, number=len(spans) + 1), api.merges), ("7", [(7, 5)]))
                # Main can have got many commits since: which pull request each had is asked of those of its spans
                # alone.
                self.assertFalse([path for path in api.asked if path.endswith(f"/commits/{'e' * 40}/pulls")])

    def test_an_attempt_whose_job_that_merges_never_began_merged_nothing(self):
        api = Github([pipeline(5)])
        api.spans = [None]
        self.assertEqual((self.resolved(review(), api, number=2), api.merges), ("7", [(7, 5)]))
        self.assertFalse([path for path in api.asked if "/commits?" in path])

    def test_a_first_attempt_asks_for_no_earlier_one(self):
        api = Github([pipeline(5)])
        self.resolved(review(), api)
        self.assertNotIn(f"/repos/{REPO}/actions/runs/77/jobs?filter=all", api.asked)

    def test_a_merge_after_no_refusal_says_none(self):
        with contextlib.redirect_stdout(io.StringIO()) as out:
            self.assertEqual(self.resolved(pipeline(1, 1), Github([], [pull(1)])), "1")
        self.assertEqual(out.getvalue(), "")

    def test_what_is_wrong_with_one_does_not_keep_the_others_from_their_merge(self):
        """The Pipeline of 8 ends last, and 7 waited for it alone: no other run would come for 7."""
        theirs = pipeline(9, 8, head_branch="decoy")
        read = ("GET", f"/repos/{REPO}/pulls/8")
        for name, fails in {
            "refused": {read: Refused("HTTP 403", 403)},
            "not answered": {read: Unanswered("HTTP 502", 502)},
            "without what it asks for": {read: KeyError("head")},
            "not mergeable": {("PUT", 8): Refused("HTTP 405", 405)},
            "not mergeable for now": {("PUT", 8): Unanswered("HTTP 405", 405)},
            # A 500 that refuses the request made no merge either, unlike each other one.
            "of a method that is not known": {("PUT", 8): Refused("HTTP 501", 501)},
            "of a version that is not known": {("PUT", 8): Refused("HTTP 505", 505)},
            "at another head since": {("PUT", 8): Held("PR head advanced after testing")},
        }.items():
            with self.subTest(name), contextlib.redirect_stdout(io.StringIO()) as out:
                api = Github([pipeline(5), theirs], [pull(8, head=head_of("decoy")), pull()])
                api.fails = fails
                self.assertEqual((self.resolved(theirs, api), api.merges), ("7", [(7, 5)]))
                [(asked, error)] = fails.items()
                taken_back = "" if asked == read else REFUSED.format(8)
                self.assertEqual(out.getvalue(), f"{taken_back}::notice title=Not merged::{error}\n")

    def test_one_that_was_refused_and_may_have_been_merged_by_another_is_the_last(self):
        """One that is of another branch by now was not merged into main, though it was merged there."""
        theirs, silence = pipeline(9, 8, head_branch="decoy"), Unanswered("HTTP 502", 502)
        unnamed = {"state": "closed", "merged": True, "merged_at": "2026-12-24T10:00:05Z"}
        elsewhere = {"ref": "release/1", "repo": HERE}
        for code in (405, 409):
            for change, error, ends, asks in (
                ({"base": elsewhere}, None, "7", [8, 7]),
                ({**unnamed, "base": elsewhere, "merge_commit_sha": "e" * 40}, None, "7", [8, 7]),
                (unnamed, None, "GitHub did not return a full commit SHA", [8]),
                ({}, silence, f"HTTP {code}, and then: HTTP 502", [8]),
                ({}, Refused("HTTP 403", 403), f"HTTP {code}, and then: HTTP 403", [8]),
            ):
                api = Github([pipeline(5), theirs], [pull(8, head=head_of("decoy")), pull()])
                request, asked = api.request, []

                def answers(method, path, body=None, api=api, code=code, change=change, error=error):
                    if method != "PUT":
                        return request(method, path, body)
                    asked.append(int(path.split("/")[-2]))
                    if asked[-1] == 7:
                        return {"merged": True, "sha": MERGED}
                    api.pulls[0].update(change)
                    if error:
                        api.fails["GET", f"/repos/{REPO}/pulls/8"] = error
                    raise Refused(f"HTTP {code}", code)

                api.request = answers
                with self.subTest(code, ends=ends), contextlib.redirect_stdout(io.StringIO()) as out:
                    self.assertEqual((self.resolved(theirs, api, merging=ci_resolver._merge), asked), (ends, asks))
                    self.assertTrue(ends != "7" or self.given["tested_sha"] == MERGED)
                    said = f"{REFUSED.format(8)}{ASKED.format(7)}{MADE.format(7)}"
                    said += f"::notice title=Not merged::HTTP {code}, and then: PR base is not this main\n"
                    self.assertEqual(out.getvalue(), ASKED.format(8) + (said if ends == "7" else NAMED.format(8)))
                    self.assertTrue(ends == "7" or self.waits is False)

    def test_what_a_stopped_run_left_at_the_head_that_the_review_read_is_judged_again(self):
        """The branch of 8 moved while a run was asked for its merge, and that run stopped. 7 has the head of before,
        and no other run would come for it."""
        api = Github([pipeline(5), pipeline(9, 8, head_branch="decoy")], [pull(8, head=head_of("decoy", NOW)), pull()])
        api.spans = [("2026-12-24T10:00:00Z", "2026-12-24T10:00:09Z")]
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual((self.resolved(review("decoy"), api, number=2), api.merges), ("7", [(7, 5)]))
        self.held(review("decoy"), Github([], [pull(8, head=head_of("decoy", NOW))]), NO_PIPELINE)

    def test_a_merge_that_may_have_been_made_is_the_last(self):
        for error in (Unanswered("HTTP 502", 502), Unanswered("unreadable response"), PostMergeError("not confirmed")):
            with self.subTest(error=error):
                theirs = pipeline(9, 8, head_branch="decoy")
                api = Github([pipeline(5), theirs], [pull(8, head=head_of("decoy")), pull()])
                api.fails = {("PUT", 8): error}
                with contextlib.redirect_stdout(io.StringIO()) as out:
                    self.assertEqual((self.resolved(theirs, api), api.merges), (str(error), []))
                self.assertIs(self.error, error)
                self.assertEqual(out.getvalue(), NAMED.format(8))

    def test_when_none_merges_the_run_ends_as_the_worst_of_them(self):
        read = ("GET", f"/repos/{REPO}/pulls/8")
        for error, kind in ((Refused("no", 403), PostMergeError), (Unanswered("silence", 502), Unanswered)):
            with self.subTest(kind.__name__):
                api = Github([], [pull(), pull(8, head=head_of("decoy"))])
                api.fails = {read: error}
                self.assertEqual(self.resolved(review(), api), f"#7: {NO_PIPELINE}; #8: {error}")
                self.assertIs(type(self.error), kind)

    def test_the_job_that_merges_has_the_name_that_github_gives_it(self):
        names = "pipeline-after-merge.yml", "pipeline-post-merge.yml"
        flows = [yaml.safe_load((WORKFLOWS / name).read_text())["jobs"] for name in names]
        [(caller, calling)] = flows[0].items()
        [merging] = [
            (name, job) for name, job in flows[1].items()
            if any("scripts/ci_resolver.py" in step.get("run", "") for step in job.get("steps", ()))
        ]  # fmt: skip
        self.assertEqual(calling["uses"], "./.github/workflows/pipeline-post-merge.yml")
        self.assertEqual([job.get("name") for job in (calling, merging[1])], [None, None])
        self.assertEqual(ci_earlier_attempts.JOB, f"{caller} / {merging[0]}")
        [runs] = [step["name"] for step in merging[1]["steps"] if "scripts/ci_resolver.py" in step.get("run", "")]
        self.assertEqual(ci_earlier_attempts.STEP, runs)
        # It reads what its earlier attempts wrote, and a workflow that is called has no right that its caller lacks.
        for job in (calling, merging[1]):
            self.assertEqual(job["permissions"]["checks"], "read")

    def test_the_open_one_of_a_branch_comes_before_the_one_that_was_merged(self):
        for pulls in ([merged(number=3), pull()], [pull(), merged(number=3)]):
            with self.subTest(first=pulls[0]["number"]):
                self.assertEqual(self.resolved(review(), Github([pipeline(), pipeline(4, 3)], pulls)), "7")
                # Nor does it stand in for one that waits.
                self.held(review(), Github([pipeline(4, 3)], pulls), NO_PIPELINE)

    def test_a_commit_that_is_the_head_of_none_merges_nothing(self):
        for row in (
            pull(head=head_of(sha="d" * 40), under=[HEAD]),
            pull(head=head_of(repo=FORK)),
            pull(head=head_of(repo=None)),
            pull(base="next"),
            pull(state="closed"),
        ):
            with self.subTest(row):
                self.held(pipeline(), Github([], [row]), NOBODY)
        self.held(pipeline(), Github([], []), NOBODY)

    def test_a_pull_request_without_its_number_is_refused(self):
        for number in (0, None, True, "7"):
            with self.subTest(number):
                self.held(review(), Github([pipeline()], [pull(number)]), "invalid PR number", waits=False)

    def test_any_two_runs_come_to_the_rule_written_a_second_way(self):
        """Each fact of a run is right or wrong, and GitHub names this pull request, another one, or none. The newest
        that names this one says it all, but for a newer one that names none and goes on. Without one, a run that names
        none is what the merge waits for."""
        ends = ({}, {"status": "queued"}, {"conclusion": "failure"})
        elsewhere = ({"event": "push"}, {"head_repository": FORK}, {"path": ".github/workflows/x.yml"},
                     {"head_branch": "other"}, {"head_branch": "main"}, {"head_sha": "d" * 40})  # fmt: skip
        wrong = (*ends, *elsewhere)
        no_ref = {key: value for key, value in called(7)[0].items() if key != "ref"}
        named = {"this": called(7), "another": called(8), "none": [no_ref]}
        for pair in itertools.product(itertools.product(range(len(wrong)), named), repeat=2):
            runs = [
                pipeline(number, referenced_workflows=named[name], **wrong[change])
                for number, (change, name) in enumerate(pair, 5)
            ]
            here = [one for one in reversed(pair) if one[0] < len(ends)]
            last = next((one for one in here if one[1] == "this"), None)
            newer = here[: here.index(last)] if last else here
            may_be_its = any(one == (1, "none") for one in newer)
            alone = MAY_BE_ITS if may_be_its else SAYS_NONE if any(name == "none" for _, name in here) else NO_PIPELINE
            with self.subTest(pair):
                # GitHub gives them all, whatever it is asked for.
                api = Github(runs, filters=False)
                if last == (0, "this") and not may_be_its:
                    self.assertEqual(self.resolved(review(), api), "7")
                    self.assertEqual(api.merges, [(7, 6 if last == pair[1] else 5)])
                else:
                    self.held(review(), api, [alone, STILL_RUNS, LAST_FAILED][last[0]] if last else alone)

    def test_the_pipeline_is_known_by_its_file_and_not_by_its_name(self):
        """A file with a `run-name` gives its title as the name of its runs, so a name says nothing of what ran."""
        titled = pipeline(9, conclusion="failure", name="Pipeline of #7")
        self.held(review(), Github([pipeline(5), titled]), LAST_FAILED)
        other = pipeline(9, conclusion="failure", path=".github/workflows/x.yml")
        self.assertEqual(self.resolved(review(), Github([pipeline(5), other])), "7")

    def test_a_run_of_main_is_of_no_pull_request(self):
        """Nor is one without a branch, whatever the branch of the pull request is called."""
        for branch in ("main", "", None):
            with self.subTest(branch):
                ran, its = pipeline(head_branch=branch), pull(head=head_of(branch))
                self.assertEqual(ci_pipeline_run._whose(ran, its, REPO), "another")
        self.assertEqual(ci_pipeline_run._whose(pipeline(), pull(), REPO), "this")

    def test_a_run_that_calls_a_workflow_of_another_commit_says_nothing(self):
        """The Pipeline of another branch can call the proof of a commit that it chooses."""
        [ours] = called()
        elsewhere = f"{REPO}/.github/workflows/rattle-proof.yml"
        ref = "refs/pull/8/merge"
        around = {"path": f"{REPO}/.github/workflows/around.yml@{ref}", "sha": "8" * 40, "ref": ref}
        for name, calls in {
            "none": [],
            "no list": None,
            "at a digest": [{"path": ours["path"], "sha": ours["sha"]}],
            "at a digest, beside its own": [{"path": ours["path"], "sha": ours["sha"]}, ours],
            "at a branch": [{**ours, "path": f"{elsewhere}@next", "ref": "refs/heads/next"}],
            "at the merge of another one": [around, *called(8)],
            "at two commits": [ours, *called(7, "d" * 40)],
            "of two pull requests": [ours, *called(8)],
            "of another repository": [{**ours, "path": ours["path"].replace(REPO, "someone/fork")}],
            "without a path": [{**ours, "path": None}],
            "with a part of a commit": [{**ours, "path": ours["path"][:-1], "sha": ours["sha"][:-1]}],
            "with another commit": [{**ours, "sha": "d" * 40}],
            "without a number": [{**ours, "ref": "refs/pull/x/merge"}],
        }.items():
            with self.subTest(name):
                self.held(review(), Github([pipeline(9, referenced_workflows=calls)]), SAYS_NONE)

    def test_no_successful_pipeline_holds_the_merge(self):
        self.held(review(), Github([]), NO_PIPELINE)
        self.held(review(), Github([pipeline(head_sha=NOW)]), NO_PIPELINE)
        self.held(review(), Github([pipeline(conclusion="failure")]), LAST_FAILED)

    def test_what_failed_lets_nothing_in(self):
        """Unless GitHub names no pull request in it: a merge can have waited for its end."""
        said = "merge held: what ended did not succeed, so it lets no pull request in that was not let in before"
        for change in ENDED[1:]:
            for waker in (review(**change), pipeline(**change)):
                with self.subTest(change=change, waker=waker["name"]):
                    self.held(waker, Github([pipeline(5)]), said)

    def test_a_run_that_is_no_source_is_refused(self):
        said = "source run is no Pipeline of a pull request, and no review of one, that has ended"
        for waker in (review(**GOES_ON[1]), pipeline(**GOES_ON[1]), pipeline(referenced_workflows=[], **GOES_ON[1])):
            with self.subTest(waker=waker["name"]):
                self.held(waker, Github([pipeline(5)]), said, waits=False)
        for waker in (
            review(event="pull_request_target"),
            review(event="pull_request"),
            review(head_branch=BRANCH),
            review(path=".github/workflows/other.yml"),
            review(display_title="PR Review"),
            pipeline(event="push"),
            pipeline(path=".github/workflows/other.yml"),
        ):
            with self.subTest(waker=waker):
                self.held(waker, Github([pipeline(5)]), said, waits=False)

    def test_an_event_without_its_run_or_its_repository_is_refused(self):
        here = {"repository": HERE, "workflow_run": pipeline()}
        for event, repository, said in (
            ({**here, "repository": FORK}, REPO, "event repository differs"),
            ({**here, "workflow_run": None}, REPO, "missing workflow_run"),
            (here, "a/b/c", "invalid repository"),
        ):
            with self.subTest(said), self.assertRaisesRegex(PostMergeError, f"^{said}$"):
                ci_resolver.resolve(event, repository, Github([]), attempt())
        for change, said in (
            *(({"id": number}, "invalid source run ID") for number in (0, -1, True, "9", None)),
            *(({"head_sha": sha}, "GitHub did not return a full commit SHA") for sha in (None, "main", "a" * 41)),
        ):
            with self.subTest(change):
                api = Github([pipeline()])
                # The event is of the moment when the run ended: GitHub is asked for the run by its number.
                api.request = lambda *_: pipeline()
                self.held(pipeline(**change), api, said, waits=False)

    def test_the_first_run_and_the_first_pull_request_of_a_repository_are_like_any_other(self):
        api = Github([pipeline(1, 1)], [pull(1)])
        self.assertEqual((self.resolved(pipeline(1, 1), api), api.merges), ("1", [(1, 1)]))

    def test_a_review_is_looked_for_in_no_list_of_the_pipeline(self):
        """GitHub gives a list as it was before the run that woke the resolver was in it, and only a Pipeline can be."""
        api = Github([pipeline(5)])
        self.assertEqual((self.resolved(review(head_sha=HEAD), api), api.merges), ("7", [(7, 5)]))

    def test_a_run_without_its_attempt_is_refused(self):
        for attempt in (0, None, True, "1"):
            with self.subTest(attempt):
                self.held(review(), Github([pipeline(run_attempt=attempt)]), "invalid source run attempt", waits=False)

    def test_a_review_of_an_older_head_wakes_the_merge_of_the_present_one(self):
        others = [
            pull(1, head=head_of("feat/y", "1" * 40)),
            pull(2, base="next", head=head_of(sha="2" * 40)),
            pull(3, head=head_of(sha="3" * 40, repo=FORK)),
        ]
        for more in ([], others):
            with self.subTest(pulls=len(more) + 1):
                api = Github([pipeline(5), pipeline(9, head_sha=NOW)], [*more, pull(head=head_of(sha=NOW))])
                self.assertEqual(self.resolved(review(), api), "7")
                self.assertEqual(api.merges, [(7, 9)])
                self.assertEqual(api.asked[0], f"/repos/{REPO}/pulls?state=open&base=main&head=cdeust:feat%2Fx")

    def test_what_it_became_since_it_was_listed_merges_nothing(self):
        for change, said, waits in (
            ({"head": head_of(repo=FORK)}, "PR head repository differs", False),
            ({"base": {"ref": "next", "repo": HERE}}, "PR base is not this main", False),
            ({"head": head_of(sha=NOW)}, "PR head advanced after testing", True),
        ):
            with self.subTest(change):
                api = Github([pipeline()])
                api.request = lambda method, path, body=None, change=change: {**pull(), **change}
                self.held(review(), api, said, waits)

    def after(self, merged, pushed, woken_by_review, number=1, by=ci_resolver.MERGER, listed=True):
        """What resolve() has tested, with its reads of GitHub replaced. `by` is who merged the pull request, and
        `listed` says whether it was before the run listed it."""
        merger = {"login": by} if merged else None
        pr = {**pull(), "merged": merged, "merge_commit_sha": "c" * 40, "merged_by": merger}
        row = {"number": 7, "merged_at": "2026-12-24T10:00:05Z" if merged and listed else None, "head": head_of()}
        reads = mock.patch.multiple(
            ci_resolver,
            _woken_by=lambda event, repository, api: ci_resolver.Woken((HEAD,), lambda _: True, woken_by_review, api),
            _pull_requests=lambda *_: [row],
            _pr_identity=lambda *_: None,
            pipeline_of=lambda *_: (pipeline(), True),
            Git=StillMain,
            _let_in=StillMain.let_in,
            _no_open_thread=lambda *_: None,
            _open_for_merge=lambda _: None,
            _merge=lambda *_: (False, "c" * 40),
            _confirm_pr_merge=lambda *_: None,
            _has_push_pipeline=lambda *_: pushed,
        )
        with reads:
            return ci_resolver.resolve({}, REPO, mock.Mock(request=lambda *_: pr), attempt(number))

    def test_a_pr_merged_before_the_review_ended_is_not_tested_twice(self):
        # The Pipeline's completion merged it and tests the merge commit.
        self.assertEqual(self.after(True, False, True)["run_tests"], "false")
        self.assertEqual(self.after(True, True, False)["run_tests"], "false")
        # Merged by a person without a run of main, or merged by this very run: it is tested here.
        for merged, woken_by_review in ((True, False), (False, True), (False, False)):
            with self.subTest(merged=merged, woken_by_review=woken_by_review):
                self.assertEqual(self.after(merged, False, woken_by_review)["run_tests"], "true")
        # Merged by a person, before this run listed it or since: no run of the resolver tests the commit but this one.
        self.assertEqual(self.after(True, False, True, by="cdeust")["run_tests"], "true")
        self.assertEqual(self.after(True, True, True, by="cdeust")["run_tests"], "false")
        # The run that merged one since is not known: it can be this one, whose request was answered by an error.
        self.assertEqual(self.after(True, False, True, listed=False)["run_tests"], "true")

    def test_a_run_that_is_started_again_tests_what_it_may_have_merged(self):
        self.assertEqual(self.after(True, False, True, number=2)["run_tests"], "true")
        # A run of main says how this commit is, whatever started this one.
        self.assertEqual(self.after(True, True, True, number=2)["run_tests"], "false")

    def test_both_workflows_wake_the_resolver(self):
        caller = yaml.safe_load((WORKFLOWS / "pipeline-after-merge.yml").read_text())
        # The filter compares the name of the workflow, not the title of its run. No branch is left out: the runs of
        # the review are the default branch's.
        wakes = {"workflows": ["Pipeline", "PR Review"], "types": ["completed"]}
        self.assertEqual(caller[True], {"workflow_run": wakes})
        self.assertEqual(yaml.safe_load((WORKFLOWS / "claude-review.yml").read_text())["name"], "PR Review")

    def test_the_two_conditions_let_the_same_events_in(self):
        """A review that failed says nothing. What a Pipeline says that did, the resolver asks GitHub."""
        engine = yaml.safe_load((WORKFLOWS / "pipeline-post-merge.yml").read_text())["jobs"]["resolve"]["if"]
        caller = yaml.safe_load((WORKFLOWS / "pipeline-after-merge.yml").read_text())["jobs"]["pipeline"]["if"]
        admitted = (
            "(github.event.workflow_run.event == 'pull_request'"
            " || github.event.workflow_run.event == 'workflow_run'"
            " && github.event.workflow_run.conclusion == 'success')"
        )
        self.assertEqual(caller, admitted)
        self.assertEqual(engine, "github.event_name == 'workflow_run' && " + admitted)


if __name__ == "__main__":
    unittest.main()
