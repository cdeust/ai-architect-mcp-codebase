"""What the resolver takes from GitHub once its run is green: the systems that were tested, and what the merge gave.

The commit that a merge gave is tested and can be tagged, so it is the one that the pull request names (ADR-0064,
`after_merge`). The tests run the resolver from the event to its answer.
"""

import base64
import json
from pathlib import Path
import sys
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import test_ci_proved_together as played  # noqa: E402
from proved_commits import CODE, PAGE, Commits  # noqa: E402
import ci_github  # noqa: E402
from ci_github import PostMergeError, Unanswered  # noqa: E402
from ci_steps import Held  # noqa: E402

GITHUB = played.FakeGitHub


class Refused(played.Resolved):
    def refused(self, reason, held=False, **methods):
        """The run ends red: it is not a merge that waits. With `held` it is one."""
        with mock.patch.multiple(GITHUB, **methods), self.assertRaises(PostMergeError) as caught:
            self.resolve(Commits(brings=played.brought(CODE)))
        self.assertEqual(isinstance(caught.exception, Held), held)
        self.assertIn(reason, str(caught.exception))


class MergeReceiptTests(Refused):
    def test_a_merge_that_github_did_not_confirm_is_refused(self):
        for answer in ({"merged": False, "sha": played.MERGED}, {"sha": played.MERGED}, {}):
            with self.subTest(answer):
                self.refused("GitHub did not confirm a completed merge", merge=lambda *_, said=answer: said)

    def test_a_pull_request_that_does_not_name_the_merge_is_refused(self):
        done = {"merged": True, "merge_commit_sha": played.MERGED}
        for wrong in ({"merged": False}, {"merged": None}, {"merge_commit_sha": "d" * 40}, {"merge_commit_sha": None}):

            def merge(api, path, body, said=done | wrong):
                api.pull |= said
                return {"merged": True, "sha": played.MERGED}

            with self.subTest(wrong):
                self.refused("PR does not confirm the returned merge commit", merge=merge)

    def test_a_merge_without_its_commit_is_refused(self):
        def merge(api, path, body):
            api.pull |= {"merged": True, "merge_commit_sha": None}
            return {"merged": True}

        self.refused("SHA", merge=merge)

    def test_a_pull_request_that_has_another_head_after_the_merge_is_refused(self):
        def merge(api, path, body):
            side = {**api.pull["head"], "sha": "d" * 40}
            # Another answer of GitHub, beside the one that the resolver has.
            api.pull = {**api.pull, "merged": True, "merge_commit_sha": played.MERGED, "head": side}
            return {"merged": True, "sha": played.MERGED}

        self.refused("PR after the merge is not the one that was tested", merge=merge)

    def test_a_head_that_moved_while_the_rest_was_read_waits_for_its_own_pipeline(self):
        """GitHub answers 409 to the merge of a head that is no longer that of the branch, and for a while after a push
        to that of the branch too: this one is asked for again."""

        def merge(api, path, body, moves=True):
            if moves:
                api.pull = {**api.pull, "head": {**api.pull["head"], "sha": "d" * 40}}
            raise Unanswered("GitHub PUT: HTTP 409", 409)

        self.refused("PR head advanced after testing", held=True, merge=merge)
        self.refused("GitHub PUT: HTTP 409", merge=lambda *args: merge(*args, moves=False))

    def test_a_pull_request_that_is_not_ready_any_more_waits(self):
        """What a person did in the last second is no failure of main."""
        waits = "merge held: this pull request is closed, or a draft"
        for kind in (Unanswered, ci_github.Refused):
            for change, reason, held in (
                ({"state": "closed"}, waits, True),
                ({"draft": True}, waits, True),
                ({}, "GitHub PUT: HTTP 405", False),
            ):

                def merge(api, path, body, kind=kind, change=change):
                    api.pull = {**api.pull, **change}
                    raise kind("GitHub PUT: HTTP 405", 405)

                with self.subTest(change, kind=kind.__name__):
                    self.refused(reason, held=held, merge=merge)

    def test_one_that_someone_merged_first_is_tested(self):
        """GitHub refuses to merge it again. A merge by a job starts no run of main, and one by a person does."""
        push = {"event": "push", "head_sha": "e" * 40, "head_branch": "main", "status": "queued", "conclusion": None,
                "path": ".github/workflows/pipeline.yml"}  # fmt: skip
        records = GITHUB.records
        for code in (405, 409):
            for pushes, tests in (([], "true"), ([push], "false")):

                def merge(api, path, body, code=code):
                    api.pull |= {"state": "closed", "merged": True, "merge_commit_sha": "e" * 40}
                    raise ci_github.Refused(f"GitHub PUT: HTTP {code}", code)

                def listed(api, path, key=None, pushes=pushes):
                    return pushes if "?event=push" in path else records(api, path, key)

                with self.subTest(code, pushes=len(pushes)), mock.patch.multiple(GITHUB, merge=merge, records=listed):
                    _, result = self.resolve(Commits(brings=played.brought(CODE)))
                    self.assertEqual((result["tested_sha"], result["run_tests"]), ("e" * 40, tests))

    def test_what_is_read_after_a_refusal_says_whether_someone_merged_it(self):
        """The refusal stays the answer of one that nobody merged into main. When nothing says that, or by which commit
        it was merged, the error has no status, as when a request to merge got no answer."""
        elsewhere = {"base": {"repo": {"full_name": played.REPO}, "ref": "release/1"}}
        request, refused, unnamed = GITHUB.request, "GitHub PUT: HTTP 405", "GitHub did not return a full commit SHA"
        for now, why, kind, status in (
            (elsewhere, f"{refused}, and then: PR base is not this main", ci_github.Refused, 405),
            ({"merged": True, "merge_commit_sha": None}, unnamed, PostMergeError, None),
            (ci_github.Refused("GET: HTTP 403", 403), f"{refused}, and then: GET: HTTP 403", PostMergeError, None),
            (Unanswered("GET: HTTP 502", 502), f"{refused}, and then: GET: HTTP 502", Unanswered, None),
            (OSError("cut"), f"{refused}, and then: cut", PostMergeError, None),
        ):

            def merge(api, path, body, now=now):
                api.after = now
                raise ci_github.Refused(refused, 405)

            def asked(api, method, path, body=None):
                after = getattr(api, "after", {}) if method == "GET" and path.endswith("/pulls/7") else {}
                if isinstance(after, Exception):
                    raise after
                answer = request(api, method, path, body)
                return {**answer, **after} if after else answer

            with self.subTest(why), mock.patch.multiple(GITHUB, merge=merge, request=asked):
                with self.assertRaises(PostMergeError) as caught:
                    self.resolve(Commits(brings=played.brought(CODE)))
                self.assertEqual(str(caught.exception), why)
                self.assertEqual((type(caught.exception), getattr(caught.exception, "status", None)), (kind, status))

    def test_another_refusal_of_the_merge_is_not_a_head_that_moved(self):
        def merge(api, path, body):
            api.pull = {**api.pull, "head": {**api.pull["head"], "sha": "d" * 40}}
            raise ci_github.Refused("GitHub PUT: HTTP 422", 422)

        self.refused("GitHub PUT: HTTP 422", merge=merge)


def answering(part, change):
    """The request of the stand-in, with `change` in what it answers for a path that has `part`."""
    request = GITHUB.request

    def changed(api, method, path, body=None):
        answer = request(api, method, path, body)
        return {**answer, **change} if method == "GET" and part in path else answer

    return changed


class WhatTheEventDoesNotSayTests(Refused):
    """The event is of the moment when the run ended. The resolver asks GitHub how things are now."""

    def test_a_run_that_was_started_again_since_is_no_success(self):
        for now, said in (
            ({"run_attempt": 2, "status": "in_progress", "conclusion": None}, "has not ended on this head"),
            ({"run_attempt": 2, "conclusion": "failure"}, "did not succeed on this head"),
        ):
            with self.subTest(now):
                asked = answering("/actions/runs/5", now)
                self.refused(f"the last Pipeline of this pull request {said}", held=True, request=asked)

    def test_the_review_that_woke_the_run_is_waited_for_at_a_later_attempt_alone(self):
        """GitHub can give a run for a while as it was before the event that says that it ended, and that event is spent."""
        goes_on = {"status": "in_progress", "conclusion": None}
        for ended, now, waits in ((1, 1, False), (2, 1, False), (2, 2, False), (1, 2, True)):
            commits = Commits(brings=played.brought(CODE))
            event = {"repository": {"full_name": played.REPO}, "workflow_run": {**played.review(commits), "run_attempt": ended}}
            asked = answering(f"/actions/runs/{played.REVIEW}", {**goes_on, "run_attempt": now})
            with self.subTest(ended=ended, now=now), mock.patch.object(GITHUB, "request", asked), commits.served():
                with self.assertRaises(PostMergeError) as caught:
                    played.ci_resolver.resolve(event, played.REPO, GITHUB(commits), played.FIRST)
                path = f"/repos/{played.REPO}/actions/runs/{played.REVIEW}"
                said = f"GitHub GET {path}: the run as it was before it ended"
                said = "merge held: a Claude review of this head has not ended" if waits else said
                self.assertEqual((type(caught.exception), str(caught.exception)), (Held if waits else Unanswered, said))

    def test_the_jobs_are_those_of_this_run_and_the_last_of_each_name(self):
        records = GITHUB.records
        for number, (change, said) in enumerate((
            *(({"run_attempt": attempt}, "invalid job attempt") for attempt in (0, 2, None, True)),
            *(({"id": identity}, "invalid or duplicate job identity") for identity in (0, None, True, 1)),
            ({"run_id": 1}, "job source identity differs"),
            ({"head_sha": "d" * 40}, "job source identity differs"),
            ({"name": None}, "invalid job name"),
            ({"name": "contract"}, "duplicate job name in one attempt"),
        )):  # fmt: skip

            def listed(api, path, key=None, change=change):
                rows = records(api, path, key)
                return [*rows[:1], {**rows[1], **change}, *rows[2:]] if path.endswith("/jobs?filter=all") else rows

            with self.subTest(change):
                self.refused(said, records=listed)

    def test_a_job_that_ran_again_says_what_its_last_attempt_did(self):
        records = GITHUB.records
        for earlier, last in (("failure", "success"), ("success", "failure")):
            for order in (1, -1):

                def listed(api, path, key=None, ends=(earlier, last), order=order):
                    rows = records(api, path, key)
                    if not path.endswith("/5/jobs?filter=all"):
                        return rows
                    first = {**rows[0], "conclusion": ends[0]}
                    return [*[first, {**first, "id": 99, "run_attempt": 2, "conclusion": ends[1]}][::order], *rows[1:]]

                again = answering("/actions/runs/5", {"run_attempt": 2})
                with self.subTest(last=last, order=order):
                    if last == "failure":
                        self.refused("requires completed contract", records=listed, request=again)
                    else:
                        with mock.patch.multiple(GITHUB, records=listed, request=again):
                            self.assertEqual(len(self.resolve(Commits(brings=played.brought(CODE)))[0].puts), 1)

    def test_a_title_that_holds_the_merge_holds_it(self):
        never = mock.Mock(side_effect=AssertionError("it was merged"))
        for title in ("Do Not Merge: x", "feat: x (do not merge)"):
            with self.subTest(title):
                asked = answering("/pulls/7", {"title": title})
                self.refused("the title of this pull request says so", held=True, request=asked, merge=never)


class AfterTheMergeTests(unittest.TestCase):
    """The commit that a merge gave is tested once: by this run, or by one that GitHub started for a push."""

    def setUp(self):
        self.commits, self.pushes = Commits(brings=played.brought(CODE)), []
        self.api = GITHUB(commits=self.commits)
        self.pipeline = self.api.request("GET", f"/repos/{played.REPO}/actions/runs/5")
        records = GITHUB.records

        def listed(api, path, key=None):
            if path.endswith("/actions/runs/77/jobs?filter=all"):
                return []
            if "/workflows/pipeline.yml/runs" in path:
                return records(api, path, key) if "event=pull_request" in path else self.pushes
            return records(api, path, key)

        lists = mock.patch.object(GITHUB, "records", listed)
        lists.start()
        self.addCleanup(lists.stop)

    def is_tested(self, run, attempt=1):
        event = {"repository": {"full_name": played.REPO}, "workflow_run": run}
        with self.commits.served():
            return played.ci_resolver.resolve(event, played.REPO, self.api, played.ci_resolver.Attempt("77", attempt))["run_tests"] == "true"

    def test_a_review_that_ends_after_the_merge_tests_nothing_again(self):
        review = played.review(self.commits)
        self.assertEqual([self.is_tested(run) for run in (self.pipeline, review, self.pipeline)], [True, False, True])
        self.assertEqual(len(self.api.puts), 1)

    def test_a_review_that_merged_and_is_started_again_tests_its_merge(self):
        # Its first attempt can have ended in red once GitHub had made the merge, before any test ran.
        review = played.review(self.commits)
        self.assertTrue(self.is_tested(review))
        self.assertTrue(self.is_tested(review, attempt=2))
        self.assertEqual(len(self.api.puts), 1)

    def test_only_a_push_run_that_tells_of_this_commit_spares_the_tests(self):
        self.assertTrue(self.is_tested(self.pipeline))
        push = {"event": "push", "head_sha": played.MERGED, "head_branch": "main", "status": "completed",
                "path": ".github/workflows/pipeline.yml", "conclusion": "success"}  # fmt: skip
        tells = [{}, {"conclusion": "failure"}, {"status": "queued", "conclusion": None}]
        says_nothing = [{"conclusion": "cancelled"}, {"event": "schedule"}, {"head_sha": "d" * 40},
                        {"head_branch": "other"}, {"path": ".github/workflows/other.yml"}]  # fmt: skip
        for of_this_commit, changes in ((True, tells), (False, says_nothing)):
            for change in changes:
                with self.subTest(change):
                    self.pushes = [{**push, **change}]
                    self.assertEqual(self.is_tested(self.pipeline), not of_this_commit)


class ReducedMatrixTests(played.Resolved):
    """The run tested Linux alone, which is enough for documentation and for nothing else (ADR-1133)."""

    def reduced(self, path, **history):
        records, request = GITHUB.records, GITHUB.request

        def linux_alone(api, asked, key=None):
            if asked.endswith("/files"):
                return [{"filename": path}]
            others = ("(macos-latest)", "(windows-latest)")
            return [row for row in records(api, asked, key) if not row.get("name", "").endswith(others)]

        def documented(api, method, asked, body=None):
            if asked.endswith("/contents/ci.json"):
                listed = json.dumps({"docs_paths": [PAGE]}).encode()
                return {"encoding": "base64", "content": base64.b64encode(listed).decode()}
            return request(api, method, asked, body)

        with mock.patch.multiple(GITHUB, records=linux_alone, request=documented):
            return self.resolve(Commits(brings=played.brought(path), **history))

    def test_documentation_merges(self):
        api, result = self.reduced(PAGE)
        self.assertEqual((result["tested_sha"], len(api.puts)), (played.MERGED, 1))

    def test_documentation_that_was_tested_with_another_branch_waits(self):
        with mock.patch.object(GITHUB, "merge", side_effect=AssertionError("it was merged")):
            with self.assertRaises(Held) as caught:
                self.reduced(PAGE, beside=played.changed(CODE))
        self.assertIn(played.ELSEWHERE, str(caught.exception))

    def test_code_is_refused(self):
        with mock.patch.object(GITHUB, "merge", side_effect=AssertionError("it was merged")):
            with self.assertRaises(PostMergeError) as caught:
                self.reduced(CODE)
        self.assertNotIsInstance(caught.exception, Held)
        self.assertIn("requires the three systems", str(caught.exception))


if __name__ == "__main__":
    unittest.main()
