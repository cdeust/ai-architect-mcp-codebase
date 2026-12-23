"""A finding that a person left on a pull request, and that nobody settled, holds the merge.

Taken from ai-architect-mcp-spec, whose pull request 513 merged 41 minutes after a person
had left four findings on it: the Claude review and the checks had all passed.
"""

from pathlib import Path
import sys
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(ROOT / "scripts/tests")]
import ci_merge_policy  # noqa: E402
import ci_resolver  # noqa: E402
from ci_steps import Held  # noqa: E402
from proved_commits import Commits  # noqa: E402

REPO = "owner/any-repository"
HEAD = "a" * 40


def thread(association="OWNER", resolved=False, path="scripts/a.py", line=12):
    """A review thread as GraphQL answers it; `line` is None once its code has moved."""
    comments = {"nodes": [{"authorAssociation": association}] if association else []}
    return {"isResolved": resolved, "path": path, "line": line, "comments": comments}


class FakeApi:
    """pages: one list of review threads for each page."""

    def __init__(self, *pages):
        self.pages, self.puts, self.proved = pages or ([],), [], Commits(REPO, HEAD)

    def request(self, method, path, body=None):
        if method == "GET":
            return self.proved.request(method, path)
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
        for answer in ({"errors": [{"message": "x"}]}, {"data": None}, {"data": {"repository": None}}):
            with self.subTest(answer=answer):
                api = FakeApi()
                api.request = lambda *_, answer=answer: answer
                self.held(api, "GitHub returned no review threads")

    def test_the_merge_asks_whatever_let_it_through(self):
        pull = {"number": 7, "state": "open", "draft": False, "title": "x", "labels": []}
        run = {"head_sha": HEAD, "referenced_workflows": Commits(REPO, HEAD).kept}
        for low_risk in (True, False):
            reads = {"_is_low_risk": lambda *_, low=low_risk: low, "_review_approves": lambda *_: None}
            with self.subTest(low_risk=low_risk), mock.patch.multiple(ci_resolver, **reads):
                api = FakeApi([thread()])
                with self.assertRaises(ci_resolver.PostMergeError):
                    ci_resolver._merge_open_pr(pull, run, api, REPO)
                self.assertEqual(api.puts, [])
                self.assertEqual(ci_resolver._merge_open_pr(pull, run, FakeApi(), REPO), "c" * 40)


if __name__ == "__main__":
    unittest.main()
