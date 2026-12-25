"""The post-merge engine closes the issues a resolver-merged PR names.

GitHub ignores closing keywords when the merge is made with the workflow's
GITHUB_TOKEN: the 8 resolver merges with `Closes #N` before 2026-11-06 left every
issue open (#801 after #908), while merges by a person closed theirs within minutes.
The `close-issues` job closes what GitHub links to the PR. Its program,
scripts/ci_close_issues.py, is run here against a fake API that records each call.
"""

import contextlib
import io
from itertools import product
from pathlib import Path
import re
import sys
import unittest
from unittest import mock
from urllib.parse import parse_qs

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import ci_close_issues  # noqa: E402
from ci_github import GitHub, PostMergeError, Unanswered  # noqa: E402

ENGINE = ROOT / ".github/workflows/pipeline-post-merge.yml"
REPO = "cdeust/ai-architect-mcp-codebase"
BOT = {"login": "github-actions[bot]"}
BEFORE, MERGED, CLOSED = "2026-12-24T09:59:59Z", "2026-12-24T10:00:00Z", "2026-12-24T10:01:00Z"
SOMEONE = {"login": "someone"}
CHANGED = "#801 was closed or opened again since the merge of #908: left as it is\n"
SAID = (
    "#{}, merged by the resolver, resolves this issue. GitHub closes no issue for a merge made with GITHUB_TOKEN: "
    "that is left to the job close-issues."
)


QUERY = (
    "query($owner: String!, $name: String!, $number: Int!, $after: String) { repository(owner: $owner, name: $name) { "
    "pullRequest(number: $number) { merged mergedAt mergedBy { login } closingIssuesReferences(first: 100, after: $after) { "
    "pageInfo { hasNextPage endCursor } nodes { number state repository { nameWithOwner } } } } } }"
)


def comment(body=SAID.format(908), user=BOT, at=CLOSED):
    return {"user": user, "body": body, "updated_at": at}


def event(what="closed", by=BOT, at=CLOSED):
    return {"event": what, "actor": by, "created_at": at}


class Github:
    """The issues, their comments and the pull requests that name them, as GitHub answers for them. `issues`: number,
    state, and what is not usual. `cut`: the number of the write after which the job is cut."""

    def __init__(self, *issues, merger="github-actions", merged=True, size=100, cut=None):
        self.issues = {
            number: {"state": state, "repository": REPO, "comments": [], "events": [], **more}
            for number, state, more in issues
        }
        self.merger, self.merged, self.size, self.cut = merger, merged, size, cut
        self.calls, self.writes, self.change = [], [], lambda data: data
        self.number, self.merged_at = 908, MERGED

    def page(self, after):
        start = int(after or 0)
        numbers = sorted(self.issues)
        rows = [
            {"number": n, "state": self.issues[n]["state"], "repository": {"nameWithOwner": self.issues[n]["repository"]}}
            for n in numbers[start : start + self.size]
        ]
        end = start + self.size
        info = {"hasNextPage": end < len(numbers), "endCursor": str(end) if rows else None}
        pull = {
            "merged": self.merged,
            "mergedAt": self.merged_at if self.merged else None,
            "mergedBy": {"login": self.merger} if self.merged else None,
            "closingIssuesReferences": {"pageInfo": info, "nodes": rows},
        }
        return self.change({"data": {"repository": {"pullRequest": pull}}})

    def call(self, method, path, payload=None):
        self.calls.append((method, path, payload))
        if path == "/graphql":
            owner, name = REPO.split("/")
            asked = payload["variables"]
            wanted = {"owner": owner, "name": name, "number": self.number, "after": asked["after"]}
            assert (method, asked) == ("POST", wanted)
            # GitHub gives what the query names, and nothing else.
            assert " ".join(payload["query"].split()) == QUERY, payload["query"]
            return self.page(asked["after"])
        found = re.fullmatch(rf"/repos/{REPO}/issues/([0-9]+)(/comments|/events)?(?:\?(.*))?", path)
        issue = self.issues[int(found[1])]
        if method == "GET" and found[2]:
            asked = {name: values[0] for name, values in parse_qs(found[3], strict_parsing=True).items()}
            of_time = {"since"} if found[2] == "/comments" else set()
            assert asked.keys() == {"per_page", "page"} | of_time and asked["per_page"] == "100", asked
            rows = [one for one in issue[found[2][1:]] if not of_time or one["updated_at"] >= asked["since"]]
            start = 100 * (int(asked["page"]) - 1)
            return rows[start : start + 100]
        if found[2]:
            assert (method, found[2], payload.keys()) == ("POST", "/comments", {"body"})
            issue["comments"].append(comment(payload["body"]))
        else:
            assert (method, payload) == ("PATCH", {"state": "closed", "state_reason": "completed"})
            issue["state"] = "CLOSED"
            issue["events"].append(event())
        self.writes.append((method, int(found[1])))
        if len(self.writes) == self.cut:
            raise ConnectionError("the machine is lost")
        return {}

    def run(self, number=908, merged_at=MERGED):
        self.number, self.merged_at = number, merged_at
        env = {"GITHUB_REPOSITORY": REPO, "PR_NUMBER": str(number), "GH_TOKEN": "t"}
        with (
            mock.patch.dict("os.environ", env),
            mock.patch.object(GitHub, "request", lambda _, *asked: self.call(*asked)),
            contextlib.redirect_stdout(io.StringIO()) as out,
        ):
            assert ci_close_issues.main() == 0
        return out.getvalue()

    def run_cut(self, number=908, merged_at=MERGED):
        try:
            self.run(number, merged_at)
        except ConnectionError:
            return
        raise AssertionError("the job was not cut")

    def bodies(self, issue=801):
        return [one["body"] for one in self.issues[issue]["comments"]]


class CloseIssuesTests(unittest.TestCase):
    def test_each_open_linked_issue_is_told_then_closed(self):
        github = Github((801, "OPEN", {}), (802, "OPEN", {}))
        self.assertEqual(github.run(), "#801 closed by #908\n#802 closed by #908\n")
        self.assertEqual(github.writes, [("POST", 801), ("PATCH", 801), ("POST", 802), ("PATCH", 802)])
        self.assertEqual(github.bodies(), [SAID.format(908)])

    def test_an_issue_of_another_repository_is_left_alone(self):
        github = Github((12, "OPEN", {"repository": "someone/other"}))
        self.assertEqual(github.run(), "someone/other#12: another repository, left alone\n")
        self.assertEqual([method for method, _, _ in github.calls], ["POST"])  # the query only

    def test_the_issues_of_every_page_are_closed(self):
        github = Github(*[(number, "OPEN", {}) for number in range(1, 102)])
        github.run()
        asked = [sent["variables"]["after"] for _, path, sent in github.calls if path == "/graphql"]
        self.assertEqual(asked, [None, "100"])
        self.assertEqual([number for method, number in github.writes if method == "PATCH"], list(range(1, 102)))

    def test_a_pull_request_that_names_no_issue_closes_none(self):
        github = Github()
        self.assertEqual((github.run(), github.writes), ("PR #908 names no issue to close\n", []))

    def test_a_merge_by_a_person_is_left_to_github(self):
        github = Github((801, "OPEN", {}), merger="cdeust")
        self.assertEqual(github.run(), "PR #908 merged by cdeust: GitHub closes its issues\n")
        self.assertEqual([method for method, _, _ in github.calls], ["POST"])  # the query only

    def test_an_issue_that_is_closed_gets_no_word_whoever_closed_it(self):
        """This job too, for another pull request, or an older one: it says nothing of an end that it did not make."""
        others = [comment(user=SOMEONE), comment(user=None), comment(SAID.format(910))]
        others += [comment("See: " + SAID.format(908))]
        for by in (BOT, SOMEONE, None):
            for at in (BEFORE, MERGED, CLOSED):
                for comments in ([], others):
                    with self.subTest(by=by, at=at, comments=len(comments)):
                        github = Github((801, "CLOSED", {"events": [event(by=by, at=at)], "comments": comments}))
                        self.assertEqual((github.run(), github.writes), ("#801 was closed already\n", []))
                        self.assertEqual([method for method, _, _ in github.calls], ["POST"])  # the query only

    def test_a_job_that_was_cut_does_the_rest_and_nothing_twice(self):
        """Wherever it was cut, and again the next time."""
        whole = [("POST", 801), ("PATCH", 801), ("POST", 802), ("PATCH", 802)]
        for cut in range(1, 5):
            for again in range(cut, 5):
                with self.subTest(cut=cut, again=again):
                    github = Github((801, "OPEN", {}), (802, "OPEN", {}), cut=cut)
                    github.run_cut()
                    self.assertEqual(github.writes, whole[:cut])
                    if again > cut:
                        github.cut = again
                        github.run_cut()
                    github.run()
                    self.assertEqual(github.writes, whole)
                    self.assertEqual([github.issues[number]["state"] for number in (801, 802)], ["CLOSED"] * 2)

    def test_a_word_that_is_not_its_own_is_no_receipt(self):
        """That of another pull request, of another account, or one that names it elsewhere: it says its own."""
        for there in (
            comment(SAID.format(910)), comment(SAID.format(90)), comment(SAID.format(9081)), comment(user=SOMEONE),
            comment(user=None), comment("See: " + SAID.format(908)), comment("Closed by #908, merged by the resolver."),
        ):  # fmt: skip
            with self.subTest(there):
                github = Github((801, "OPEN", {"comments": [there]}))
                self.assertEqual(github.run(), "#801 closed by #908\n")
                self.assertEqual(github.writes, [("POST", 801), ("PATCH", 801)])

    def test_its_word_is_found_behind_many_others(self):
        many = [comment("me too", SOMEONE) for _ in range(250)]
        github = Github((801, "OPEN", {"comments": [*many, comment()]}))
        self.assertEqual((github.run(), github.writes), ("#801 closed by #908\n", [("PATCH", 801)]))

    def test_two_pull_requests_that_name_one_issue_each_say_it_at_most_once(self):
        """The first closes it, and the second says nothing. A first that was cut before the end leaves it to the
        second, and says nothing more."""
        github = Github((801, "OPEN", {}))
        said = github.run(908), github.run(910, CLOSED)
        self.assertEqual(said, ("#801 closed by #908\n", "#801 was closed already\n"))
        self.assertEqual(github.bodies(), [SAID.format(908)])
        github = Github((801, "OPEN", {}), cut=1)
        github.run_cut(908)
        self.assertEqual((github.run(910), github.run(908)), ("#801 closed by #910\n", "#801 was closed already\n"))
        self.assertEqual(github.bodies(), [SAID.format(908), SAID.format(910)])
        self.assertEqual(github.writes, [("POST", 801), ("POST", 801), ("PATCH", 801)])

    def test_one_that_was_closed_since_stays_as_it_is_though_its_opening_is_not_listed_yet(self):
        """It was closed since the merge and is open: somebody opened it again, or its state is of before."""
        for by in (BOT, SOMEONE, None):
            for comments in ([], [comment()]):
                with self.subTest(by=by, comments=len(comments)):
                    events = [event("labeled", at=BEFORE), event(by=by)]
                    github = Github((801, "OPEN", {"events": events, "comments": comments}))
                    self.assertEqual((github.run(), github.writes), (CHANGED, []))

    def test_an_issue_that_was_opened_again_since_the_merge_stays_open_whoever_did_it(self):
        """And whoever had closed it, before the merge or since. Who opens it again wants it open."""
        many = [event("labeled") for _ in range(250)]
        closed = (event(by=SOMEONE, at=BEFORE), event(by=BOT, at=BEFORE), event(by=SOMEONE), event(), event(by=None))
        for closed, by, at, since, comments in product(
            closed, (SOMEONE, {"login": "cdeust"}, BOT, None), (MERGED, CLOSED), ([], many), ([], [comment()])
        ):
            with self.subTest(closed=closed, by=by, at=at, since=len(since), comments=len(comments)):
                events = [closed, event("reopened", by, at), *since]
                github = Github((801, "OPEN", {"events": events, "comments": comments}))
                self.assertEqual((github.run(), github.writes), (CHANGED, []))

    def test_what_happened_to_it_is_asked_before_what_was_said_on_it(self):
        """Two requests for an issue of few events, and one for an issue that is left as it is."""
        issue = f"/repos/{REPO}/issues/801"
        events, comments = f"{issue}/events?per_page=100&page=1", f"{issue}/comments?since={MERGED}&per_page=100&page=1"
        for at, asked in ((BEFORE, [events, comments]), (CLOSED, [events])):
            with self.subTest(at):
                github = Github((801, "OPEN", {"events": [event(at=at), event("reopened", at=at)]}))
                github.run()
                self.assertEqual([url for method, url, _ in github.calls if method == "GET"], asked)

    def test_one_that_was_cut_leaves_an_issue_opened_again_since(self):
        github = Github((801, "OPEN", {}), cut=2)
        github.run_cut()
        github.issues[801]["state"] = "OPEN"
        github.issues[801]["events"].append(event("reopened", SOMEONE))
        self.assertEqual(github.run(), CHANGED)
        self.assertEqual(github.writes, [("POST", 801), ("PATCH", 801)])

    def test_an_issue_that_was_open_at_the_merge_and_is_since_is_closed(self):
        """What happened to it before the merge says nothing of the merge, and neither does a label since."""
        for name, there in {
            "never closed": [],
            "a label": [event("labeled")],
            "closed by an earlier merge and opened again": [event(at=BEFORE), event("reopened", SOMEONE, BEFORE)],
            "closed and opened again by an account that is gone": [event(by=None, at=BEFORE), event("reopened", None, BEFORE)],
        }.items():
            with self.subTest(name):
                github = Github((801, "OPEN", {"events": there, "comments": [comment(at=BEFORE)]}))
                self.assertEqual(github.run(), "#801 closed by #908\n")

    def test_a_pr_that_is_not_merged_stops_the_job_until_github_says_that_it_is(self):
        """The resolver names it once GitHub confirmed the merge, so the answer is of before."""
        github = Github((801, "OPEN", {}), merged=False)
        with self.assertRaisesRegex(Unanswered, "^PR #908 is not merged$"):
            github.run()
        self.assertEqual(github.writes, [])

    def test_an_answer_with_an_error_or_without_a_part_stops_the_job_before_it_closes_anything(self):
        def lacks(*path):
            def change(answer):
                at = answer["data"]
                for name in path[:-1]:
                    at = at[name]
                at[path[-1]] = None
                return answer

            return change

        pull = ("repository", "pullRequest")
        nodes = (*pull, "closingIssuesReferences", "nodes")
        for name, change in {
            "data": lambda answer: {**answer, "data": None},
            **{" ".join(map(str, path)): lacks(*path) for path in (
                ("repository",), pull, (*pull, "mergedBy"), (*pull, "mergedAt"), nodes, (*nodes, 1), (*nodes, 1, "state"),
            )},
        }.items():  # fmt: skip
            with self.subTest(name):
                github = Github((801, "OPEN", {}), (802, "OPEN", {}))
                github.change = change
                with self.assertRaisesRegex(Unanswered, "^GitHub gave no whole answer about #908$"):
                    github.run()
                self.assertEqual(github.writes, [])

    def test_an_error_of_graphql_is_a_refusal_or_a_silence_by_what_it_says(self):
        """It comes with the status 200, and it can come beside a part of the data."""
        for message, raised in (
            ("Resource not accessible by integration", PostMergeError),
            ("Something went wrong while executing your query on 2026-12-24T10:00:00Z.", Unanswered),
            ("API rate limit already exceeded for user ID 7.", Unanswered),
        ):
            for data in ({}, {"data": None}):
                with self.subTest(message, data=data):
                    github = Github((801, "OPEN", {}))
                    github.change = lambda answer: {**answer, "errors": [{"message": message}], **data}
                    with self.assertRaises(PostMergeError) as caught:
                        github.run()
                    self.assertIs(type(caught.exception), raised)
                    self.assertEqual(github.writes, [])


class JobContractTests(unittest.TestCase):
    def setUp(self):
        self.job = yaml.safe_load(ENGINE.read_text(encoding="utf-8"))["jobs"]["close-issues"]

    def test_the_job_runs_after_a_successful_resolve_only(self):
        self.assertEqual(self.job["needs"], "resolve")
        self.assertIn("needs.resolve.result == 'success'", self.job["if"])

    def test_the_job_can_write_issues_and_nothing_else(self):
        self.assertEqual(self.job["permissions"], {"contents": "read", "issues": "write", "pull-requests": "read"})

    def test_the_program_is_the_one_of_main_as_the_resolver_is(self):
        """A pull request does not say what closes issues."""
        checkout, close = self.job["steps"]
        given = {"ref": "refs/heads/main", "sparse-checkout": "scripts", "persist-credentials": False}
        self.assertEqual(checkout["with"], given)
        self.assertEqual(close["run"], "python3 -I scripts/ci_start.py scripts/ci_close_issues.py")
        self.assertEqual({*close["env"]}, {"GH_TOKEN", "PR_NUMBER"})

    def test_one_job_at_a_time_closes_the_issues_of_a_pull_request_and_none_is_cancelled(self):
        """Two that read an issue before either wrote would both close it, or close one that was opened again between."""
        group = "close-issues-${{ needs.resolve.outputs.pr_number }}"
        self.assertEqual(self.job["concurrency"], {"group": group, "queue": "max"})

    def test_the_resolver_exposes_the_merged_pr_number(self):
        text = ENGINE.read_text(encoding="utf-8")
        self.assertIn("pr_number: ${{ steps.resolve.outputs.pr_number }}", text)


if __name__ == "__main__":
    unittest.main()
