"""A Dependabot minor or patch update of the dependency files merges without a
review; every other change keeps the reviewed path (ADR-1126)."""

import base64
import json
from pathlib import Path
import sys
from types import SimpleNamespace
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(ROOT / "scripts/tests")]
import ci_resolver  # noqa: E402
from proved_commits import HEAD, QUIET, REPOSITORY as REPO  # noqa: E402

MINOR = "version-update:semver-minor"
PATCH = "version-update:semver-patch"
MAJOR = "version-update:semver-major"
# source: ci.json at the repository root, `low_risk_files` (ADR-1131).
LISTED = json.loads((ROOT / "ci.json").read_text())["low_risk_files"]


def resolver():
    return vars(ci_resolver)


def commit(
    updates=(PATCH,), author="dependabot[bot]", verified=True, committer="web-flow"
):
    lines = "".join(f"- dependency-name: x\n  update-type: {u}\n" for u in updates)
    return {
        "author": {"login": author},
        "committer": {"login": committer},
        "commit": {
            "message": f"deps: bump x\n\n---\nupdated-dependencies:\n{lines}...\n",
            "verification": {"verified": verified},
        },
    }


def pull(login="dependabot[bot]", kind="Bot"):
    return {
        "number": 7,
        "state": "open",
        "draft": False,
        "title": "deps: bump x",
        "labels": [],
        "user": {"login": login, "type": kind},
        "created_at": "2026-12-01T00:00:00Z",
        "head": {"ref": "dependabot/cargo/x-1.2.3", "sha": HEAD, "repo": {"full_name": REPO}},
        "base": {"ref": "main", "repo": {"full_name": REPO}},
    }


def merging(*changed):
    """The resolver, where the merge of the head into main changes these files."""
    git = SimpleNamespace(merged=lambda head: "a tree", changed=lambda tree: list(changed))
    return mock.patch.object(ci_resolver, "Git", lambda folder, repository, token: git)


class FakeApi:
    token = "the token of the resolver"

    def __init__(self, commits, files):
        self.commits, self.files, self.puts = commits, files, []
        self.run = {"head_sha": HEAD, "referenced_workflows": QUIET.kept}

    def records(self, path, key=None):
        if path.endswith("/commits"):
            return self.commits
        if path.endswith("/files"):
            return [
                name if isinstance(name, dict) else {"filename": name}
                for name in self.files
            ]
        return []  # no review run: the reviewed path holds

    def request(self, method, path, body=None):
        if (method, path) == ("GET", f"/repos/{REPO}/contents/ci.json"):
            content = json.dumps({"low_risk_files": LISTED}).encode()
            return {"encoding": "base64", "content": base64.b64encode(content).decode()}
        if path == "/graphql":
            threads = {"pageInfo": {"hasNextPage": False}, "nodes": []}
            return {"data": {"repository": {"pullRequest": {"reviewThreads": threads}}}}
        if (method, path) == ("GET", f"/repos/{REPO}/pulls/7"):
            return pull()
        if method == "GET":
            raise ci_resolver.PostMergeError(f"GitHub {method} {path}: HTTP 404")
        self.puts.append((method, path, body))
        return {"merged": True, "sha": "c" * 40}


class LowRiskTierTests(unittest.TestCase):
    def setUp(self):
        self.enterContext(QUIET.served())

    def low(self, commits=None, files=("Cargo.lock",), pr=None):
        api = FakeApi([commit()] if commits is None else commits, files)
        return resolver()["_is_low_risk"](pr or pull(), REPO, api)

    def test_a_dependabot_patch_of_the_lock_is_low_risk(self):
        self.assertTrue(self.low())

    def test_a_grouped_minor_and_patch_update_is_low_risk(self):
        self.assertTrue(self.low([commit((MINOR, PATCH, PATCH))]))
        self.assertTrue(self.low(files=("Cargo.lock", "Cargo.toml")))

    def test_a_major_update_is_not(self):
        self.assertFalse(self.low([commit((MAJOR,))]))
        self.assertFalse(self.low([commit((PATCH, MAJOR))]))

    def test_an_update_type_it_does_not_know_is_not(self):
        self.assertFalse(self.low([commit(("version-update:semver-minorx",))]))
        self.assertFalse(self.low([commit(())]))
        self.assertFalse(self.low([]))

    def test_a_workflow_or_any_other_file_is_not(self):
        self.assertFalse(self.low(files=(".github/workflows/scorecard.yml",)))
        self.assertFalse(self.low(files=("Cargo.lock", "src/main.x")))
        self.assertFalse(self.low(files=()))

    def test_a_manifest_counts_wherever_the_package_lives(self):
        self.assertTrue(self.low(files=("Cargo.lock", "packages/x/Cargo.toml")))
        self.assertFalse(self.low(files=(".github/actions/x/Cargo.toml",)))

    def test_another_author_or_an_unsigned_commit_is_not(self):
        self.assertFalse(self.low(pr=pull(login="cdeust", kind="User")))
        self.assertFalse(self.low(pr=pull(kind="User")))
        self.assertFalse(self.low([commit(author="cdeust")]))
        self.assertFalse(self.low([commit(verified=False)]))

    def test_a_bot_attributed_commit_signed_by_a_person_is_not(self):
        # Dependabot's e-mail as author, a contributor's own verified key.
        self.assertFalse(self.low([commit(committer="cdeust")]))
        self.assertFalse(self.low([commit(committer=None)]))

    def test_a_second_commit_on_the_branch_is_not(self):
        self.assertFalse(self.low([commit(), commit()]))

    def test_a_dependency_without_its_update_type_is_not(self):
        untyped = commit()
        untyped["commit"]["message"] += "- dependency-name: y\n"
        self.assertFalse(self.low([untyped]))

    def test_a_file_renamed_to_a_dependency_file_is_not(self):
        renamed = {
            "filename": "Cargo.lock",
            "previous_filename": ".github/workflows/pipeline.yml",
        }
        self.assertFalse(self.low(files=(renamed,)))

    def test_a_low_risk_pr_merges_without_a_review(self):
        api = FakeApi([commit()], ("Cargo.lock",))
        with merging("Cargo.lock"):
            self.assertEqual(ci_resolver._merge_open_pr(pull(), api.run, api, REPO), "c" * 40)
        self.assertEqual(
            api.puts, [("PUT", f"/repos/{REPO}/pulls/7/merge", {"sha": HEAD, "merge_method": "squash"})]
        )

    def test_a_low_risk_pr_whose_merge_changes_a_judge_is_held(self):
        # A manifest that main moved, for one: the merge writes where main has it now.
        api = FakeApi([commit()], ("Cargo.lock",))
        with merging("Cargo.lock", "scripts/ci_review_x.py"):
            with self.assertRaises(ci_resolver.Held) as caught:
                ci_resolver._merge_open_pr(pull(), api.run, api, REPO)
        self.assertIn('by hand: "scripts/ci_review_x.py"', str(caught.exception))
        self.assertEqual(api.puts, [])

    def test_any_other_pr_still_needs_the_review(self):
        ns = resolver()
        for api in (
            FakeApi([commit((MAJOR,))], ("Cargo.lock",)),
            FakeApi([commit()], (".github/workflows/pipeline.yml",)),
        ):
            with self.assertRaises(ns["PostMergeError"]) as caught:
                ns["_merge_open_pr"](pull(), api.run, api, REPO)
            self.assertIn("no Claude review ran", str(caught.exception))
            self.assertEqual(api.puts, [])

    def test_a_hold_label_still_holds_a_low_risk_pr(self):
        ns = resolver()
        pr = {**pull(), "labels": [{"name": "hold"}]}
        api = FakeApi([commit()], ("Cargo.lock",))
        with self.assertRaises(ns["PostMergeError"]):
            ns["_merge_open_pr"](pr, api.run, api, REPO)
        self.assertEqual(api.puts, [])


if __name__ == "__main__":
    unittest.main()
