"""The review's completion wakes the resolver too, so the merge does not depend on
which of the review and the Pipeline finishes first (ADR-1127)."""

import itertools
from pathlib import Path
import re
import sys
import unittest
from unittest import mock
from urllib.parse import parse_qs, urlsplit

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import ci_resolver  # noqa: E402
from ci_github import PostMergeError  # noqa: E402
from ci_steps import Held  # noqa: E402

WORKFLOWS = ROOT / ".github/workflows"
REPO = "cdeust/ai-architect-mcp-codebase"
HERE, FORK = {"full_name": REPO}, {"full_name": "someone/fork"}
BRANCH, HEAD, NOW, MERGED = "feat/x", "a" * 40, "9" * 40, "c" * 40
NOBODY = "merge held: no pull request of this repository into main has this head now"
NO_PIPELINE = "merge held: Pipeline has not succeeded on this head"
SAYS_NONE = "merge held: GitHub does not say which pull request the Pipeline of this head tested"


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


def pull(number=7, base="main", **changes):
    row = {
        "number": number, "state": "open", "merged": False, "merged_at": None, "merge_commit_sha": None,
        "head": head_of(), "base": {"ref": base, "repo": HERE},
    }  # fmt: skip
    return {**row, **changes}


def merged(**changes):
    done = {"state": "closed", "merged": True, "merged_at": "2026-12-24", "merge_commit_sha": MERGED}
    return pull(**{**done, **changes})


def pipeline_jobs(run):
    names = ["contract", "unit", "regression", "proof / proof", "e2e", "merge"]
    names += [f"{kind} ({system}-latest)" for kind in ("environment", "install") for system in ("ubuntu", "macos", "windows")]
    of = {"run_id": run["id"], "run_attempt": 1, "head_sha": run["head_sha"], "status": "completed", "conclusion": "success"}
    return [{"id": rank, "name": name, **of} for rank, name in enumerate(names, 1)]


class Github:
    """The pull requests and the runs of the Pipeline, filtered as GitHub filters them. `merges` are those merged."""

    def __init__(self, runs, pulls=None, filters=True):
        self.runs, self.pulls, self.filters = list(runs), [pull()] if pulls is None else list(pulls), filters
        self.asked, self.merges = [], []

    def records(self, path, key=None):
        self.asked.append(path)
        url = urlsplit(path.removeprefix(f"/repos/{REPO}/"))
        asked = {name: values[0] for name, values in parse_qs(url.query).items()}
        if url.path == "pulls":
            assert asked.keys() == {"state", "base", "head"} and asked["state"] == "open", asked
            wanted = asked["base"], asked["head"]
            return [
                row for row in self.pulls
                if row["state"] == "open" and wanted == (row["base"]["ref"], self.named(row["head"]))
            ]  # fmt: skip
        if found := re.fullmatch(r"commits/([0-9a-f]{40})/pulls", url.path):
            # Those that have the commit, their head or under it, but none that was closed without a merge.
            having = [row for row in self.pulls if found[1] in (row["head"]["sha"], *row.get("under", ()))]
            return [row for row in having if row["state"] == "open" or row["merged_at"]]
        if url.path == "actions/workflows/pipeline.yml/runs":
            assert asked == {**asked, "event": "pull_request", "status": "success"} and len(asked) == 3, asked
            wanted = {"head_sha": asked["head_sha"], "event": "pull_request", "conclusion": "success"}
            return [run for run in self.runs if not self.filters or wanted.items() <= run.items()]
        found = re.fullmatch(r"actions/runs/([0-9]+)/jobs", url.path)
        assert found and asked == {"filter": "all"}, path
        return pipeline_jobs(self.run(int(found[1])))

    @staticmethod
    def named(head):
        return f"{(head['repo'] or {'full_name': '/'})['full_name'].split('/')[0]}:{head['ref']}"

    def run(self, number):
        return next(run for run in self.runs if run["id"] == number)

    def request(self, method, path, body=None):
        self.asked.append(path)
        kind, number = re.fullmatch(rf"/repos/{REPO}/(pulls|actions/runs)/([0-9]+)", path).groups()
        assert method == "GET", method
        return dict(next(row for row in self.pulls if row["number"] == int(number)) if kind == "pulls" else self.run(int(number)))


class ReviewWakesResolverTests(unittest.TestCase):
    def resolved(self, waker, api, started_again=False):
        """What the resolver does when this run woke it: the pull request that it merged or found merged, or why none.
        `waits` is whether the run then ends green."""
        if waker["event"] == "pull_request" and waker not in api.runs:
            api.runs.append(waker)

        def merge(pr, its, *_):
            api.merges.append((pr["number"], its.run["id"]))
            return MERGED

        reads = mock.patch.multiple(
            ci_resolver, _merge_open_pr=merge, _confirm_pr_merge=lambda *_: None, _has_push_pipeline=lambda *_: False
        )
        event = {"repository": HERE, "workflow_run": waker}
        try:
            with reads:
                self.given = ci_resolver.resolve(event, REPO, api, started_again)
            return self.given["pr_number"]
        except PostMergeError as refused:
            self.waits = isinstance(refused, Held)
            return str(refused)

    def held(self, waker, api, message, waits=True):
        self.assertEqual(self.resolved(waker, api)[: len(message)], message)
        self.assertEqual((self.waits, api.merges), (waits, []))

    def test_whichever_ends_last_the_newest_pipeline_of_the_pull_request_is_the_one(self):
        for waker in (review(), pipeline(5)):
            for runs in ([pipeline(5), pipeline(9)], [pipeline(9), pipeline(5)]):
                with self.subTest(waker=waker["name"], first=runs[0]["id"]):
                    api = Github(runs)
                    self.assertEqual(self.resolved(waker, api), "7")
                    self.assertEqual(api.merges, [(7, 9)])
                    self.assertEqual((self.given["tested_sha"], self.given["run_tests"]), (MERGED, "true"))
                    path = f"/repos/{REPO}/actions/workflows/pipeline.yml/runs"
                    self.assertIn(f"{path}?head_sha={HEAD}&event=pull_request&status=success", api.asked)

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
                    # Its own failed, or has not ended.
                    if waker["id"] != 5:
                        for own in ([pipeline(5, conclusion="failure")], []):
                            self.held(waker, Github([*own, other]), NO_PIPELINE)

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
        for waker, tested in ((pipeline(5), "true"), (review(), "false")):
            with self.subTest(waker["name"]):
                api = Github([pipeline(5), pipeline(9, 8)], both)
                self.assertEqual(self.resolved(waker, api), "7")
                self.assertEqual((self.given["tested_sha"], self.given["run_tests"], api.merges), (MERGED, tested, []))

    def test_the_open_one_of_a_branch_comes_before_the_one_that_was_merged(self):
        for pulls in ([merged(number=3), pull()], [pull(), merged(number=3)]):
            with self.subTest(first=pulls[0]["number"]):
                self.assertEqual(self.resolved(review(), Github([pipeline()], pulls)), "7")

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
        """Each fact of a run is right or wrong, and GitHub names this pull request, another one, or none. The merge
        rests on one that is right in all and names this one. Without one, a right one that names none is said."""
        wrong = (None, {"event": "push"}, {"status": "queued"}, {"conclusion": "failure"}, {"head_repository": FORK},
                 {"path": ".github/workflows/x.yml"}, {"name": "x"}, {"head_branch": "other"}, {"head_branch": "main"},
                 {"head_sha": "d" * 40})  # fmt: skip
        named = {"this": called(7), "another": called(8), "none": [{k: v for k, v in called(7)[0].items() if k != "ref"}]}
        for pair in itertools.product(itertools.product(range(len(wrong)), named), repeat=2):
            runs = [
                pipeline(number, referenced_workflows=named[name], **(wrong[change] or {}))
                for number, (change, name) in enumerate(pair, 5)
            ]
            right = {name: number for number, (change, name) in enumerate(pair, 5) if wrong[change] is None}
            with self.subTest(pair):
                # GitHub gives them all, whatever it is asked for.
                api = Github(runs, filters=False)
                if "this" in right:
                    self.assertEqual((self.resolved(review(), api), api.merges), ("7", [(7, right["this"])]))
                else:
                    self.held(review(), api, SAYS_NONE if "none" in right else NO_PIPELINE)

    def test_a_run_that_calls_a_workflow_of_another_commit_says_nothing(self):
        """The Pipeline of another branch can call the proof of a commit that it chooses."""
        [ours] = called()
        elsewhere = f"{REPO}/.github/workflows/rattle-proof.yml"
        around = {"path": f"{REPO}/.github/workflows/around.yml@refs/pull/8/merge", "sha": "8" * 40, "ref": "refs/pull/8/merge"}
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
                silent = pipeline(9, referenced_workflows=calls)
                self.held(review(), Github([silent]), SAYS_NONE)
                # One that says nothing takes nothing from one that does.
                api = Github([silent, pipeline(5)])
                self.assertEqual((self.resolved(review(), api), api.merges), ("7", [(7, 5)]))

    def test_no_successful_pipeline_holds_the_merge(self):
        for runs in ([], [pipeline(head_sha=NOW)], [pipeline(conclusion="failure")]):
            with self.subTest(runs=len(runs)):
                self.held(review(), Github(runs), NO_PIPELINE)

    def test_a_run_that_is_no_source_is_refused(self):
        said = "source run is no Pipeline of a pull request, and no review of one, that completed successfully"
        for change in ({"conclusion": "failure"}, {"status": "in_progress"}):
            for waker in (review(**change), pipeline(**change)):
                with self.subTest(change=change, waker=waker["name"]):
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
                ci_resolver.resolve(event, repository, Github([]), False)
        for change, said in (
            *(({"id": number}, "invalid source run ID") for number in (0, -1, True, "9", None)),
            *(({"head_sha": sha}, "GitHub did not return a full commit SHA") for sha in (None, "main", "a" * 41)),
        ):
            with self.subTest(change):
                api = Github([pipeline()])
                # The event is of the moment when the run ended: GitHub is asked for the run by its number.
                api.request = lambda *_: pipeline()
                self.held(pipeline(**change), api, said, waits=False)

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

    def after(self, merged, pushed, woken_by_review, started_again=False):
        """What resolve() has tested, with its reads of GitHub replaced."""
        pr = {"number": 7, "merged": merged, "merge_commit_sha": "c" * 40}
        reads = mock.patch.multiple(
            ci_resolver,
            _woken_by=lambda *_: ci_resolver.Woken(HEAD, lambda _: True, woken_by_review),
            _pull_requests=lambda *_: [7],
            _pr_identity=lambda *_: None,
            _pipeline_of=lambda *_: (pipeline(), True),
            _merge_open_pr=lambda *_: "c" * 40,
            _confirm_pr_merge=lambda *_: None,
            _has_push_pipeline=lambda *_: pushed,
        )
        with reads:
            return ci_resolver.resolve({}, REPO, mock.Mock(request=lambda *_: pr), started_again)

    def test_a_pr_merged_before_the_review_ended_is_not_tested_twice(self):
        # The Pipeline's completion merged it and tests the merge commit.
        self.assertEqual(self.after(True, False, True)["run_tests"], "false")
        self.assertEqual(self.after(True, True, False)["run_tests"], "false")
        # Merged by a person without a run of main, or merged by this very run: it is tested here.
        for merged, woken_by_review in ((True, False), (False, True), (False, False)):
            with self.subTest(merged=merged, woken_by_review=woken_by_review):
                self.assertEqual(self.after(merged, False, woken_by_review)["run_tests"], "true")

    def test_a_run_that_is_started_again_tests_what_it_may_have_merged(self):
        self.assertEqual(self.after(True, False, True, started_again=True)["run_tests"], "true")
        # A run of main says how this commit is, whatever started this one.
        self.assertEqual(self.after(True, True, True, started_again=True)["run_tests"], "false")

    def test_both_workflows_wake_the_resolver(self):
        caller = yaml.safe_load((WORKFLOWS / "pipeline-after-merge.yml").read_text())
        # The filter compares the name of the workflow, not the title of its run. No branch is left out: the runs of
        # the review are the default branch's.
        self.assertEqual(caller[True], {"workflow_run": {"workflows": ["Pipeline", "PR Review"], "types": ["completed"]}})
        self.assertEqual(yaml.safe_load((WORKFLOWS / "claude-review.yml").read_text())["name"], "PR Review")

    def test_the_two_conditions_let_the_same_events_in(self):
        engine = yaml.safe_load((WORKFLOWS / "pipeline-post-merge.yml").read_text())["jobs"]["resolve"]["if"]
        caller = yaml.safe_load((WORKFLOWS / "pipeline-after-merge.yml").read_text())["jobs"]["pipeline"]["if"]
        admitted = (
            """contains(fromJSON('["pull_request", "workflow_run"]'), github.event.workflow_run.event)"""
            " && github.event.workflow_run.conclusion == 'success'"
        )
        self.assertEqual(caller, admitted)
        self.assertEqual(engine, "github.event_name == 'workflow_run' && " + admitted)


if __name__ == "__main__":
    unittest.main()
