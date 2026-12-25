"""A finding that a person left on a pull request, and that nobody settled, holds the merge.

Taken from ai-architect-mcp-spec, whose pull request 513 merged 41 minutes after a person
had left four findings on it: the Claude review and the checks had all passed.
"""

from pathlib import Path
import sys
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(ROOT / "scripts/tests")]
import ci_merge_policy  # noqa: E402
import ci_resolver  # noqa: E402
from ci_git import Git  # noqa: E402
from ci_github import Unanswered  # noqa: E402
from ci_merge_result import MergeResult  # noqa: E402
from ci_steps import Held  # noqa: E402
from proved_commits import CODE, Commits, REPOSITORY as REPO, changed  # noqa: E402


def thread(association="OWNER", resolved=False, path="scripts/a.py", line=12):
    """A review thread as GraphQL answers it; `line` is None once its code has moved."""
    comments = {"nodes": [{"authorAssociation": association}] if association else []}
    return {"isResolved": resolved, "path": path, "line": line, "comments": comments}


class FakeApi:
    """pages: one list of review threads for each page."""

    token = "the token of the resolver"
    pull = {"number": 7, "state": "open", "draft": False, "title": "x", "labels": []}

    def __init__(self, *pages):
        self.pages, self.puts = pages or ([],), []

    def request(self, method, path, body=None):
        if method == "GET":
            return self.pull
        if (method, path) != ("POST", "/graphql"):
            self.puts.append((method, path, body))
            return {"merged": True, "sha": "c" * 40}
        page = int(body["variables"]["after"] or 0)
        info = {"hasNextPage": page + 1 < len(self.pages), "endCursor": str(page + 1)}
        threads = {"pageInfo": info, "nodes": self.pages[page]}
        return {"data": {"repository": {"pullRequest": {"reviewThreads": threads}}}}


class ReviewThreadTests(unittest.TestCase):
    def held(self, api, message):
        with self.assertRaises(ci_merge_policy.PostMergeError) as caught:
            ci_merge_policy._no_open_thread(7, REPO, api)
        self.assertIn(message, str(caught.exception))
        return caught.exception

    def test_an_open_thread_of_a_person_with_a_role_holds_the_merge(self):
        for association in ("OWNER", "MEMBER", "COLLABORATOR"):
            with self.subTest(association=association):
                error = self.held(FakeApi([thread(association)]), "1 open review thread(s): scripts/a.py:12")
                # A merge that waits: the resolver ends green with this reason.
                self.assertIsInstance(error, Held)

    def test_every_open_thread_is_named_one_whose_code_moved_too(self):
        moved = [thread(), thread(path="scripts/b.py", line=None)]
        self.held(FakeApi(moved), "2 open review thread(s): scripts/a.py:12, scripts/b.py:outdated")

    def test_a_finding_past_the_first_page_holds_the_merge(self):
        api = FakeApi([thread(resolved=True)] * 100, [thread("NONE")] * 100, [thread(path="scripts/c.py")])
        self.held(api, "scripts/c.py:12")

    def test_a_settled_thread_or_one_without_a_role_holds_nothing(self):
        api = FakeApi([thread(resolved=True), thread("NONE"), thread("CONTRIBUTOR"), thread(None)])
        ci_merge_policy._no_open_thread(7, REPO, api)

    def test_an_answer_without_threads_does_not_merge(self):
        refusal = {"errors": [{"message": "Resource not accessible by integration"}]}
        limit = {"errors": [{"message": "API rate limit already exceeded for user ID 7."}], "data": None}
        lost = {"errors": [{"message": "Something went wrong while executing your query on 2026-12-24."}]}
        for answer, silent in (
            (refusal, False), (limit, True), (lost, True), ({"data": None}, True), ({"data": {"repository": None}}, True),
        ):  # fmt: skip
            with self.subTest(answer=answer):
                api = FakeApi()
                api.request = lambda *_, answer=answer: answer
                # The resolver says when GitHub was silent, and asks again later. A refusal waits for a person.
                error = self.held(api, "GitHub returned no review threads")
                self.assertEqual(isinstance(error, Unanswered), silent)

    def test_an_answer_that_lacks_a_part_of_the_threads_does_not_merge(self):
        api = FakeApi([thread(resolved=True)])
        whole = api.request("POST", "/graphql", {"variables": {"after": None}})
        limit = {"message": "API rate limit already exceeded for user ID 7."}
        for errors, holds, silent in (
            ([{"message": "x"}], True, False), ([{}], True, False), ([{"message": "x"}, limit], True, True),
            ([], False, None), (None, False, None),
        ):  # fmt: skip
            with self.subTest(errors=errors):
                api.request = lambda *_, errors=errors: {**whole, "errors": errors}
                if holds:
                    error = self.held(api, "GitHub returned a part of review threads")
                    self.assertEqual(isinstance(error, Unanswered), silent)
                else:
                    ci_merge_policy._no_open_thread(7, REPO, api)

    def test_a_thread_or_a_comment_that_github_left_out_is_no_answer(self):
        """GraphQL can give null for one of a list, without an error."""
        bare = {**thread(resolved=True), "comments": {"nodes": [None]}}
        for left_out in (None, bare, {**bare, "comments": {"nodes": None}}, {**bare, "comments": None}):
            for threads in ([left_out, thread(resolved=True)], [thread(resolved=True), left_out]):
                with self.subTest(left_out=left_out, first=threads[0]):
                    self.assertIsInstance(self.held(FakeApi(threads), "GitHub returned no review threads"), Unanswered)

    def test_what_it_reads_of_the_threads_is_what_it_asks_for(self):
        """GitHub gives what the query names, and nothing else."""
        asked = " ".join(ci_merge_policy.REVIEW_THREADS.split())
        self.assertEqual(asked, (
            "query($owner: String!, $name: String!, $number: Int!, $after: String) { "
            "repository(owner: $owner, name: $name) { pullRequest(number: $number) { "
            "reviewThreads(first: 100, after: $after) { pageInfo { hasNextPage endCursor } "
            "nodes { isResolved path line comments(first: 1) { nodes { authorAssociation } } } } } } }"
        ))  # fmt: skip

    def test_the_merge_asks_whatever_let_it_through(self):
        commits = Commits(brings=changed(CODE, by="the pull request"))
        self.enterContext(commits.served())
        run = {"head_sha": commits.head, "referenced_workflows": commits.kept}
        folder = self.enterContext(tempfile.TemporaryDirectory())
        merge = MergeResult(run, REPO, lambda: Git(folder, REPO, FakeApi.token))
        for low_risk in (True, False):
            # What the other questions of a merge answer has its own tests.
            reads = {name: lambda *_: None for name in ("review_approves", "_pr_identity")}
            reads["_is_low_risk"] = lambda *_, low=low_risk: low
            with self.subTest(low_risk=low_risk), mock.patch.multiple(ci_resolver, **reads):
                api = FakeApi([thread()])
                with self.assertRaises(ci_resolver.PostMergeError):
                    ci_resolver._let_in(api.pull, merge, api, REPO)
                whole = FakeApi()
                self.assertIs(ci_resolver._let_in(whole.pull, merge, whole, REPO), whole.pull)


if __name__ == "__main__":
    unittest.main()
