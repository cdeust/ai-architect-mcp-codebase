"""A Dependabot minor or patch update of the dependency files merges without a
review; every other change keeps the reviewed path (ADR-1126)."""

import base64
import json
from pathlib import Path
import sys
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(ROOT / "scripts/tests")]
import ci_resolver  # noqa: E402
from proved_commits import CODE, FILES, OTHER_RULE, REPOSITORY as REPO, RULE, Commits, changed  # noqa: E402

MINOR = "version-update:semver-minor"
PATCH = "version-update:semver-patch"
MAJOR = "version-update:semver-major"
# source: ci.json at the repository root, `low_risk_files` (ADR-1131).
LISTED = json.loads((ROOT / "ci.json").read_text())["low_risk_files"]
LOCK = {"Cargo.lock": "x 1.0.1\n"}
HEAD, BEFORE = "a" * 40, "b" * 40


def resolver():
    return vars(ci_resolver)


def commit(
    updates=(PATCH,), author="dependabot[bot]", verified=True, committer="web-flow", **changed
):
    lines = "".join(f"- dependency-name: x\n  update-type: {u}\n" for u in updates)
    return {
        "author": {"login": author},
        "committer": {"login": committer},
        "commit": {
            "message": f"deps: bump x\n\n---\nupdated-dependencies:\n{lines}...\n",
            "verification": {"verified": verified},
        },
        **changed,
    }


def pull(login="dependabot[bot]", kind="Bot"):
    return {
        "number": 7,
        "state": "open",
        "draft": False,
        "title": "deps: bump x",
        "labels": [],
        "user": {"login": login, "type": kind},
        "head": {"sha": HEAD},
    }


def its(commits, head):
    """The commits of the pull request, the last of which is its head unless one has a number of its own."""
    return [{"sha": BEFORE, **one} for one in commits[:-1]] + [{"sha": head, **one} for one in commits[-1:]]


class FakeApi:
    token = "the token of the resolver"

    def __init__(self, commits, pr=None, main_moves=None):
        self.commits, self.pr, self.puts, self.main_moves = commits, pr, [], main_moves

    def records(self, path, key=None):
        # GitHub's list of the files of a pull request stops at 3000, so nothing may ask for it.
        assert not path.endswith("/files"), path
        # No run of the review: the reviewed path holds.
        return self.commits if path.endswith("/commits") else []

    def request(self, method, path, body=None):
        if (method, path) == ("GET", f"/repos/{REPO}/contents/ci.json"):
            content = json.dumps({"low_risk_files": LISTED}).encode()
            return {"encoding": "base64", "content": base64.b64encode(content).decode()}
        if path == "/graphql":
            # They are read after the rest, and everything is read again after them. Main can have moved by then.
            self.main_moves()
            threads = {"pageInfo": {"hasNextPage": False}, "nodes": []}
            return {"data": {"repository": {"pullRequest": {"reviewThreads": threads}}}}
        if (method, path) == ("GET", f"/repos/{REPO}/pulls/7"):
            return self.pr
        if method == "GET":
            raise ci_resolver.PostMergeError(f"GitHub {method} {path}: HTTP 404")
        self.puts.append((method, path, body))
        return {"merged": True, "sha": "c" * 40}


class LowRiskTierTests(unittest.TestCase):
    def low(self, commits=None, files=("Cargo.lock",), pr=None):
        api = FakeApi(its([commit()] if commits is None else commits, HEAD))
        return resolver()["_is_low_risk"](pr or pull(), REPO, api, lambda: files)

    def merge(self, commits=None, pr=None, **history):
        """What the resolver asks GitHub to merge, of a pull request that brings these files."""
        served, side = Commits(**history), {"repo": {"full_name": REPO}}
        head = {**side, "ref": "dependabot/cargo/x-1.2.3", "sha": served.head}
        pr = {**(pr or pull()), "head": head, "base": {**side, "ref": "main"}}
        api = FakeApi(its([commit()] if commits is None else commits, served.head), pr, served.move)
        run = {"id": 5, "run_attempt": 1, "head_sha": served.head, "referenced_workflows": served.kept}
        with served.served(), mock.patch.object(ci_resolver, "pipeline_of", return_value=(run, True)):
            try:
                asked = resolver()["_judge"](7, served.head, REPO, api)
                self.assertEqual(resolver()["_merge"](asked, api, REPO), (False, "c" * 40))
            except resolver()["PostMergeError"]:
                self.assertEqual(api.puts, [])
                raise
        asked = ("PUT", f"/repos/{REPO}/pulls/7/merge", {"sha": served.head, "merge_method": "squash"})
        self.assertEqual(api.puts, [asked])

    def is_reviewed(self, **history):
        with self.assertRaisesRegex(resolver()["PostMergeError"], "no Claude review ran"):
            self.merge(**history)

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

    def test_a_commit_that_is_not_the_head_that_is_judged_is_not(self):
        """GitHub lists the commits of the branch as it has it then: of another one than the head, what it says does not
        count, however the head came to be."""
        self.assertFalse(self.low([commit(sha=BEFORE)]))
        self.is_reviewed(brings=LOCK, commits=[commit(sha=BEFORE)])

    def test_a_dependency_without_its_update_type_is_not(self):
        untyped = commit()
        untyped["commit"]["message"] += "- dependency-name: y\n"
        self.assertFalse(self.low([untyped]))

    def test_a_file_renamed_to_a_dependency_file_is_not(self):
        # Git says that a file moved by the two places where it differs.
        self.is_reviewed(brings={CODE: None, "Cargo.lock": FILES[CODE]})

    def test_a_low_risk_pr_merges_without_a_review(self):
        self.merge(brings=LOCK)

    def test_any_other_pr_still_needs_the_review(self):
        self.is_reviewed(brings=LOCK, commits=[commit((MAJOR,))])
        self.is_reviewed(brings={".github/workflows/scorecard.yml": "a\n"})

    def test_every_file_is_read_however_many_there_are(self):
        # source: "Responses include a maximum of 3000 files", the list of GitHub that this does not read. The files are
        # in the order of their names, and the one that is no manifest is the last.
        many = {f"packages/{index % 60}/{index}/Cargo.toml": "a\n" for index in range(3001)}
        self.merge(brings=many)
        self.is_reviewed(brings={**many, "src/main.rs": "a\n"})

    def test_what_counts_is_what_the_merge_changes_in_main_as_it_is_now(self):
        # Main took the change of the code as well, then took it back: the merge brings it again.
        code = changed(CODE, by="the pull request")
        self.merge(brings={**LOCK, **code}, before=[code])
        self.is_reviewed(brings={**LOCK, **code}, before=[code], since=[{CODE: FILES[CODE]}])
        # Main takes it back while GitHub answers the rest.
        self.is_reviewed(brings={**LOCK, **code}, before=[code], since=[{}, {CODE: FILES[CODE]}])
        # And while it is looked at for the last time, after both judgements.
        self.is_reviewed(brings={**LOCK, **code}, before=[code], since=[{}, {}, {}, {CODE: FILES[CODE]}])

    def test_a_hold_label_still_holds_a_low_risk_pr(self):
        with self.assertRaisesRegex(resolver()["Held"], "a label of this pull request says so"):
            self.merge(brings=LOCK, pr={**pull(), "labels": [{"name": "hold"}]})

    def test_a_low_risk_pr_is_held_by_what_the_merge_gives_main(self):
        with self.assertRaisesRegex(resolver()["PostMergeError"], "neither those of main"):
            self.merge(brings=changed(RULE, by="the pull request"), since=[changed(OTHER_RULE)])


if __name__ == "__main__":
    unittest.main()
