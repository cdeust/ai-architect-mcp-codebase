"""A Dependabot pull request that is not low risk gets its review from the default branch (ADR-0063, issue #635).

GitHub gives a run that Dependabot starts no secret, so claude-review.yml skips its pull requests and the resolver
held them for ever. The review is made in the run that follows their Pipeline, and its verdict reaches the resolver
of the same run as an output. The tests run the admission and the resolver on one GitHub, from the event to the PUT.
"""

import base64
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(ROOT / "scripts/tests")]
import ci_dependabot_review as review  # noqa: E402
import ci_resolver  # noqa: E402
from ci_github import PostMergeError  # noqa: E402
from ci_merge_policy import Reviewed  # noqa: E402
from ci_steps import Held  # noqa: E402
from proved_commits import HEAD, QUIET, REPOSITORY as REPO, RULE, TABLE, Commits, changed  # noqa: E402

MERGED, OTHER = "c" * 40, "d" * 40
CHECKOUT = "3d3c42e5aac5ba805825da76410c181273ba90b1"
WORKFLOW = {"filename": ".github/workflows/release.yml"}
JOBS = ["contract", "unit", "regression", "proof / proof", "e2e", "merge"] + [
    f"{kind} ({system})"
    for kind in ("environment", "install")
    for system in ("ubuntu-latest", "macos-latest", "windows-latest")
]


def pipeline(**changes):
    run = {
        "id": 5, "run_attempt": 1, "name": "Pipeline", "path": ".github/workflows/pipeline.yml",
        "event": "pull_request", "status": "completed", "conclusion": "success", "head_sha": HEAD,
        "head_branch": "dependabot/github_actions/x", "head_repository": {"full_name": REPO},
        "pull_requests": [{"number": 7}], "actor": {"login": "dependabot[bot]"},
    }  # fmt: skip
    return {**run, **changes}


def commit(kind="minor"):
    message = f"ci: bump x\n\n- dependency-name: x\n  update-type: version-update:semver-{kind}\n"
    return {
        "author": {"login": "dependabot[bot]"},
        "committer": {"login": "web-flow"},
        "commit": {"message": message, "verification": {"verified": True}},
    }


class FakeGitHub:
    """One repository whose pull request 7 passed its Pipeline; `files` is what it touches, and `commits` has its head
    and main, which moves once GitHub is asked for the threads."""

    token = "the token of the resolver"

    def __init__(self, files=(WORKFLOW,), author="dependabot[bot]", threads=(), kind="minor", commits=None, **pull):
        self.files, self.threads, self.kind, self.puts = files, threads, kind, []
        self.commits = commits or QUIET
        side = {"repo": {"full_name": REPO}}
        self.pull = {
            "number": 7, "state": "open", "draft": False, "title": "ci: bump x", "labels": [], "merged": False,
            "user": {"login": author, "type": "Bot" if author.endswith("[bot]") else "User"},
            "head": {**side, "sha": self.commits.head}, "base": {**side, "ref": "main"}, **pull,
        }  # fmt: skip
        self.tags = {"/repos/actions/checkout/commits/v7.0.1": CHECKOUT}
        self.text = ""

    def records(self, path, key=None):
        if "/jobs" in path:
            return [
                {"id": n, "run_id": 5, "run_attempt": 1, "head_sha": self.commits.head, "name": name,
                 "status": "completed", "conclusion": "success"}
                for n, name in enumerate(JOBS, start=1)
            ]  # fmt: skip
        if path.endswith("/commits"):
            return [commit(self.kind)]
        return self.files if path.endswith("/files") else []

    def request(self, method, path, body=None):
        if method == "PUT":
            return self.merge(path, body)
        if path == "/graphql":
            self.commits.move()
            threads = {"pageInfo": {"hasNextPage": False}, "nodes": list(self.threads)}
            return {"data": {"repository": {"pullRequest": {"reviewThreads": threads}}}}
        if path.endswith("/contents/ci.json"):
            listed = json.dumps({"low_risk_files": ["Cargo.lock", "Cargo.toml"]}).encode()
            return {"encoding": "base64", "content": base64.b64encode(listed).decode()}
        if "/actions/runs/" in path:
            return pipeline(head_sha=self.commits.head, referenced_workflows=self.commits.kept)
        if path.endswith("/pulls/7"):
            return self.pull
        if path in self.tags:
            return {"sha": self.tags[path]}
        raise PostMergeError(f"GitHub {method} {path}: HTTP 404")

    def merge(self, path, body):
        self.puts.append((path, body))
        self.pull |= {"merged": True, "merge_commit_sha": MERGED}
        return {"merged": True, "sha": MERGED}

    def diff(self, path):
        return self.text


def event_of(commits):
    return {"repository": {"full_name": REPO}, "workflow_run": pipeline(head_sha=commits.head)}


EVENT = event_of(QUIET)


class AdmissionTests(unittest.TestCase):
    def setUp(self):
        self.enterContext(QUIET.served())

    def head(self, api):
        return review.admit(EVENT, REPO, api).get("head")

    def test_an_update_of_the_actions_needs_a_review(self):
        self.assertEqual(self.head(FakeGitHub()), HEAD)

    def test_a_major_update_of_the_dependencies_needs_one_too(self):
        locks = ({"filename": "Cargo.lock"},)
        self.assertEqual(self.head(FakeGitHub(locks, kind="major")), HEAD)
        self.assertIsNone(self.head(FakeGitHub(locks)))

    def test_a_person_s_or_a_merged_pull_request_needs_none(self):
        self.assertIsNone(self.head(FakeGitHub(author="someone")))
        self.assertIsNone(self.head(FakeGitHub(merged=True)))

    def test_what_holds_the_merge_anyway_costs_no_review(self):
        thread = {"isResolved": False, "path": "a", "line": 1, "comments": {"nodes": [{"authorAssociation": "OWNER"}]}}
        moved = {"repo": {"full_name": REPO}, "sha": OTHER}
        for api in (
            FakeGitHub(threads=[thread]),
            FakeGitHub(labels=[{"name": "hold"}]),
            FakeGitHub(draft=True),
            FakeGitHub(head=moved),
        ):
            with self.assertRaises(PostMergeError):
                review.admit(EVENT, REPO, api)
        apart = Commits(brings=changed(RULE, by="the pull request"), since=[changed(TABLE)])
        with apart.served(), self.assertRaisesRegex(Held, "neither those of main"):
            review.admit(event_of(apart), REPO, FakeGitHub(commits=apart))

    def test_a_pipeline_that_did_not_pass_admits_nothing(self):
        failed = {**EVENT, "workflow_run": pipeline(conclusion="failure")}
        with self.assertRaises(PostMergeError):
            review.admit(failed, REPO, FakeGitHub())


class VerdictTests(unittest.TestCase):
    def setUp(self):
        self.enterContext(QUIET.served())

    def merge(self, reviewed, api=None):
        api = api or FakeGitHub()
        return ci_resolver.resolve(EVENT, REPO, api, False, reviewed), api

    def held(self, reviewed, reason):
        api = FakeGitHub()
        with self.assertRaises(PostMergeError) as caught:
            self.merge(reviewed, api)
        self.assertIn(reason, str(caught.exception))
        self.assertEqual(api.puts, [])

    def test_an_approve_of_this_run_merges_the_head_it_read(self):
        result, api = self.merge(Reviewed(HEAD, "approve"))
        self.assertEqual((result["tested_sha"], result["run_tests"]), (MERGED, "true"))
        self.assertEqual([body["sha"] for _, body in api.puts], [HEAD])

    def test_a_block_a_missing_verdict_or_another_head_does_not_merge(self):
        self.held(Reviewed(HEAD, "block"), "verdict is block")
        self.held(Reviewed(HEAD, ""), "gave no verdict")
        self.held(Reviewed(HEAD, "approved"), "verdict is block")
        self.held(Reviewed(OTHER, "approve"), "another head")

    def test_without_a_review_of_this_run_the_ordinary_one_decides(self):
        self.held(Reviewed(), "no Claude review ran on this head")
        self.held(Reviewed("", "approve"), "no Claude review ran on this head")

    def test_the_resolver_takes_the_review_and_its_attempt_from_the_environment(self):
        for attempt, started_again in (("1", False), ("2", True)):
            seen = []
            env = {"REVIEWED_HEAD": HEAD, "REVIEW_VERDICT": "approve", "GITHUB_RUN_ATTEMPT": attempt}
            with (
                self.subTest(attempt),
                mock.patch.dict("os.environ", env),
                mock.patch.object(ci_resolver, "resolve", lambda *asked: seen.append(asked[3:])),
                mock.patch.object(ci_resolver, "run", lambda decide: decide({}, REPO, None)),
            ):
                ci_resolver.main()
                self.assertEqual(seen, [(started_again, Reviewed(HEAD, "approve"))])


class InputTests(unittest.TestCase):
    DIFF = (
        f"-      - uses: actions/checkout@{OTHER} # v7.0.0\n"
        f"+      - uses: actions/checkout@{CHECKOUT} # v7.0.1\n"
        f"+        uses: actions/checkout@{CHECKOUT} # v7.0.1\n"
        f'+        uses: "github/codeql-action/init@{OTHER}" # v4.39.7\n'
        f"       - uses: actions/cache@{OTHER} # v6\n"
    )

    def test_each_new_pin_is_compared_with_the_version_it_names_once(self):
        api = FakeGitHub()
        lines = list(review.pins(self.DIFF, api))
        self.assertEqual([line.split()[0] for line in lines], ["SAME", "UNKNOWN"])
        self.assertIn("github/codeql-action@", lines[1])
        api.tags = {"/repos/actions/checkout/commits/v7.0.1": "e" * 40}
        self.assertTrue(next(iter(review.pins(self.DIFF, api))).startswith("DIFFERENT actions/checkout@"))

    def write(self, api, directory):
        with mock.patch.dict("os.environ", {"PR": "7", "HEAD_SHA": HEAD}):
            return review.write_input(REPO, api, Path(directory) / "review-input")

    def test_the_reviewer_reads_the_whole_diff_of_the_head(self):
        api = FakeGitHub()
        api.text = self.DIFF * 40_000
        with tempfile.TemporaryDirectory() as directory:
            self.assertEqual(self.write(api, directory), {"ready": "true"})
            self.assertEqual((Path(directory) / "review-input/pr.diff").read_text(), api.text)
            self.assertIn("SAME", (Path(directory) / "review-input/pins.txt").read_text())

    def test_a_head_that_moved_or_a_diff_that_github_refuses_calls_no_model(self):
        moved = FakeGitHub(head={"repo": {"full_name": REPO}, "sha": OTHER})
        with tempfile.TemporaryDirectory() as directory:
            with self.assertRaises(PostMergeError) as caught:
                self.write(moved, directory)
            # Its new head has a run of its own: a merge that waits, not a failure.
            self.assertIsInstance(caught.exception, Held)
            self.assertEqual(list(Path(directory).iterdir()), [])
            refused = FakeGitHub()
            refused.diff = mock.Mock(side_effect=PostMergeError("GitHub GET /pulls/7: HTTP 406"))
            with self.assertRaises(PostMergeError) as caught:
                self.write(refused, directory)
            self.assertNotIsInstance(caught.exception, Held)


if __name__ == "__main__":
    unittest.main()
