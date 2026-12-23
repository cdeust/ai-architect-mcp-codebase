"""The post-merge engine closes the issues a resolver-merged PR names.

GitHub ignores closing keywords when the merge is made with the workflow's
GITHUB_TOKEN: the 8 resolver merges with `Closes #N` before 2026-11-06 left every
issue open (#801 after #908), while merges by a person closed theirs within minutes.
The `close-issues` job closes what GitHub links to the PR. Its script is run here
against a fake API that records each call.
"""

from pathlib import Path
import re
import textwrap
import unittest
import unittest.mock

ROOT = Path(__file__).resolve().parents[2]
ENGINE = ROOT / ".github/workflows/pipeline-post-merge.yml"
REPO = "cdeust/ai-architect-mcp-codebase"


def closer(responses):
    """The job's script, with `call` replaced by a recorder serving `responses`; a list
    of answers is served one by one."""
    text = ENGINE.read_text(encoding="utf-8")
    source = text.split("python3 -I - <<'CLOSE'\n", 1)[1].split("\n          CLOSE", 1)[0]
    namespace = {"__name__": "close_issues_test"}
    exec(compile(textwrap.dedent(source), "close_issues", "exec"), namespace)
    calls = []

    def call(method, url, payload=None):
        calls.append((method, url, payload))
        found = responses.get((method, url.rsplit("/", 1)[-1]), {})
        return found.pop(0) if isinstance(found, list) else found

    namespace["call"] = call
    return namespace, calls


def graphql(merged, issues, merger="github-actions", more=False):
    nodes = [
        {"number": n, "state": state, "repository": {"nameWithOwner": repo}}
        for n, state, repo in ((*i, REPO) if len(i) == 2 else i for i in issues)
    ]
    links = {"pageInfo": {"hasNextPage": more, "endCursor": "next" if more else None}, "nodes": nodes}
    pull = {"merged": merged, "mergedBy": {"login": merger}}
    pull["closingIssuesReferences"] = links
    return {("POST", "graphql"): {"data": {"repository": {"pullRequest": pull}}}}


class CloseIssuesTests(unittest.TestCase):
    def run_main(self, responses):
        ns, calls = closer(responses)
        env = {"GITHUB_REPOSITORY": REPO, "PR_NUMBER": "908", "GH_TOKEN": "t"}
        with unittest.mock.patch.dict("os.environ", env):
            ns["main"]()
        return calls

    def test_each_open_linked_issue_is_closed_then_commented(self):
        calls = self.run_main(graphql(True, [(801, "OPEN")]))
        writes = [
            (m, u.removeprefix("https://api.github.com"), p) for m, u, p in calls[1:]
        ]
        self.assertEqual(
            writes[0],
            (
                "PATCH",
                f"/repos/{REPO}/issues/801",
                {"state": "closed", "state_reason": "completed"},
            ),
        )
        self.assertEqual(writes[1][:2], ("POST", f"/repos/{REPO}/issues/801/comments"))
        self.assertIn("Closed by #908", writes[1][2]["body"])

    def test_an_issue_of_another_repository_is_left_alone(self):
        calls = self.run_main(graphql(True, [(12, "OPEN", "someone/other")]))
        self.assertEqual([m for m, _, _ in calls], ["POST"])  # the query only

    def test_the_issues_of_every_page_are_closed(self):
        full = graphql(True, [(n, "OPEN") for n in range(1, 101)], more=True)
        last = graphql(True, [(101, "OPEN")])
        query = ("POST", "graphql")
        calls = self.run_main({query: [full[query], last[query]]})
        self.assertEqual([p["variables"]["after"] for _, u, p in calls if u.endswith("/graphql")], [None, "next"])
        closed = [int(u.rsplit("/", 1)[-1]) for m, u, _ in calls if m == "PATCH"]
        self.assertEqual(closed, list(range(1, 102)))

    def test_a_merge_by_a_person_is_left_to_github(self):
        calls = self.run_main(graphql(True, [(801, "OPEN")], merger="cdeust"))
        self.assertEqual([m for m, _, _ in calls], ["POST"])  # the query only

    def test_an_issue_already_closed_is_left_alone(self):
        calls = self.run_main(graphql(True, [(801, "CLOSED")]))
        self.assertEqual([m for m, _, _ in calls], ["POST"])  # the query only

    def test_a_pr_that_is_not_merged_stops_the_job(self):
        with self.assertRaises(SystemExit):
            self.run_main(graphql(False, [(801, "OPEN")]))

    def test_graphql_errors_stop_the_job(self):
        with self.assertRaises(SystemExit):
            self.run_main({("POST", "graphql"): {"errors": [{"message": "nope"}]}})


class JobContractTests(unittest.TestCase):
    def job(self):
        text = ENGINE.read_text(encoding="utf-8")
        return re.search(
            r"\n  close-issues:\n(.*?)\n  # ci\.json first", text, re.S
        ).group(1)

    def test_the_job_runs_after_a_successful_resolve_only(self):
        body = self.job()
        self.assertIn("needs: resolve", body)
        self.assertIn("needs.resolve.result == 'success'", body)

    def test_the_job_can_write_issues_and_nothing_else(self):
        permissions = re.search(r"permissions:\n((?:      \S.*\n)+)", self.job()).group(
            1
        )
        self.assertEqual(
            permissions.split(), ["issues:", "write", "pull-requests:", "read"]
        )

    def test_the_resolver_exposes_the_merged_pr_number(self):
        text = ENGINE.read_text(encoding="utf-8")
        self.assertIn("pr_number: ${{ steps.resolve.outputs.pr_number }}", text)


if __name__ == "__main__":
    unittest.main()
