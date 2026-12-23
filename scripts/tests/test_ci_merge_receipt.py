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
from ci_github import PostMergeError  # noqa: E402
from ci_steps import Held  # noqa: E402

GITHUB = played.FakeGitHub


class Refused(played.Resolved):
    def refused(self, reason, **methods):
        """The run ends red: it is not a merge that waits."""
        with mock.patch.multiple(GITHUB, **methods), self.assertRaises(PostMergeError) as caught:
            self.resolve(Commits(brings=played.brought(CODE)))
        self.assertNotIsInstance(caught.exception, Held)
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


def answering(part, change):
    """The request of the stand-in, with `change` in what it answers for a path that has `part`."""
    request = GITHUB.request

    def changed(api, method, path, body=None):
        answer = request(api, method, path, body)
        return {**answer, **change} if method == "GET" and part in path else answer

    return changed


class WhatTheEventDoesNotSayTests(Refused):
    """The event is of the moment when the run ended. The resolver asks GitHub how things are now."""

    def test_a_run_that_has_a_newer_attempt_is_refused(self):
        self.refused("source run has a newer attempt", request=answering("/actions/runs/", {"run_attempt": 2}))

    def test_a_run_that_github_gives_as_another_is_refused(self):
        for other in ({"id": 6}, {"head_sha": "d" * 40}):
            with self.subTest(other):
                self.refused("source run identity changed", request=answering("/actions/runs/", other))

    def test_a_title_that_holds_the_merge_holds_it(self):
        never = mock.Mock(side_effect=AssertionError("it was merged"))
        for title in ("Do Not Merge: x", "feat: x (do not merge)"):
            with self.subTest(title):
                asked = answering("/pulls/7", {"title": title})
                self.refused("PR title holds merge", request=asked, merge=never)


class AfterTheMergeTests(unittest.TestCase):
    """The commit that a merge gave is tested once: by this run, or by one that GitHub started for a push."""

    def setUp(self):
        self.commits, self.pushes = Commits(brings=played.brought(CODE)), []
        self.api = GITHUB(commits=self.commits)
        self.reviewed = played.Reviewed(self.commits.head, "approve")
        self.pipeline = self.api.request("GET", f"/repos/{played.REPO}/actions/runs/5")
        records = GITHUB.records

        def listed(api, path, key=None):
            if "/workflows/pipeline.yml/runs" in path:
                return [self.pipeline] if "event=pull_request" in path else self.pushes
            return records(api, path, key)

        lists = mock.patch.object(GITHUB, "records", listed)
        lists.start()
        self.addCleanup(lists.stop)

    def is_tested(self, run, started_again=False):
        event = {"repository": {"full_name": played.REPO}, "workflow_run": run}
        with self.commits.served():
            answer = played.ci_resolver.resolve(event, played.REPO, self.api, started_again, self.reviewed)
        return answer["run_tests"] == "true"

    def test_a_review_that_ends_after_the_merge_tests_nothing_again(self):
        review = {**self.pipeline, "name": "PR Review", "path": ".github/workflows/claude-review.yml"}
        self.assertEqual([self.is_tested(run) for run in (self.pipeline, review, self.pipeline)], [True, False, True])
        self.assertEqual(len(self.api.puts), 1)

    def test_a_review_that_merged_and_is_started_again_tests_its_merge(self):
        # Its first attempt can have ended in red once GitHub had made the merge, before any test ran.
        review = {**self.pipeline, "name": "PR Review", "path": ".github/workflows/claude-review.yml"}
        self.assertTrue(self.is_tested(review))
        self.assertTrue(self.is_tested(review, started_again=True))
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
                listed = json.dumps({"docs_paths": [PAGE], "low_risk_files": ["Cargo.lock"]}).encode()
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
