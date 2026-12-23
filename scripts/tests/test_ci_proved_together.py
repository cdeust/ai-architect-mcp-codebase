"""A merge gives main nothing that was proved only in parts (ADR-0062).

GitHub pins the head of a merge and not its base. Two pull requests that each change the decisions can so each be proved
alone, and both reach main. The tests run the resolver from the event to the PUT, on what GitHub says of the commits.
"""

import itertools
from pathlib import Path
import sys
import unittest

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
from proved_commits import BASE, CODE, OTHER_RULE, PINS, RULE, SERVER_TABLE, TABLE, TESTED, Commits  # noqa: E402
from test_ci_held_merge_is_not_a_failure import run_main  # noqa: E402
from test_ci_review_dependabot import EVENT, HEAD, MERGED, REPO, FakeGitHub  # noqa: E402
import ci_resolver  # noqa: E402
from ci_github import PostMergeError  # noqa: E402
from ci_merge_policy import Reviewed  # noqa: E402
from ci_steps import Held  # noqa: E402
from proof_inputs import FILES, WORKFLOW  # noqa: E402

APPROVED = Reviewed(HEAD, "approve")
MAIN = "git/ref/heads/main"
APART = f"both changed decisions or what proves them since {BASE}"
GONE = PostMergeError("GitHub GET: HTTP 502")


class Resolved(unittest.TestCase):
    """What the resolver did."""

    def merges(self, reviewed=APPROVED, **commits):
        api = FakeGitHub(commits=Commits(REPO, HEAD, **commits))
        self.assertEqual(ci_resolver.resolve(EVENT, REPO, api, reviewed)["tested_sha"], MERGED)
        self.assertEqual([body["sha"] for _, body in api.puts], [HEAD])
        return api

    def waits(self, reason, api=None, reviewed=APPROVED, **commits):
        """Nothing is merged, the run is green, and its notice says why and what starts the merge again."""
        api = api or FakeGitHub(commits=Commits(REPO, HEAD, **commits))
        with self.assertRaises(Held) as caught:
            ci_resolver.resolve(EVENT, REPO, api, reviewed)
        self.assertEqual(api.puts, [])
        self.assertIn(reason, str(caught.exception))
        self.assertIn("run of its new head", str(caught.exception))
        code, out, _, outputs = run_main(caught.exception)
        self.assertEqual((code, outputs), (0, ""))
        self.assertIn(f"::notice title=Merge not made::{caught.exception}", out)
        return api


class ProvedTogetherTests(Resolved):
    def test_two_changes_that_nobody_proved_together_wait(self):
        covered = (RULE, OTHER_RULE, TABLE, SERVER_TABLE, PINS, WORKFLOW)
        for brought, moved in itertools.product(covered, repeat=2):
            with self.subTest(brought=brought, moved=moved):
                self.waits(APART, brings=[brought], main=[[moved]])

    def test_a_change_of_one_side_alone_merges(self):
        for path in (RULE, TABLE, SERVER_TABLE, PINS, WORKFLOW):
            with self.subTest(path):
                self.merges(brings=[path])
                self.merges(brings=[path], main=[[CODE]])
                self.merges(main=[[path]])
                self.merges(brings=[CODE], main=[[path]])

    def test_what_the_proof_does_not_cover_holds_nothing(self):
        self.merges()
        self.merges(brings=[CODE], main=[[CODE]])

    def test_main_that_moves_while_github_answers_the_rest_holds_the_merge(self):
        api = self.waits(APART, brings=[RULE], main=[(), [OTHER_RULE]])
        self.assertEqual(api.commits.asked.count(MAIN), 2)
        self.merges(brings=[RULE], main=[(), [CODE]])

    def test_a_merge_that_waits_asks_for_no_review(self):
        # The reason is the proof, and not the review that this head lacks as well.
        self.waits(APART, brings=[RULE], main=[[RULE]], reviewed=Reviewed())

    def test_the_second_reading_costs_one_request_when_main_stays(self):
        asked = self.merges(brings=[RULE], main=[[CODE]]).commits.asked
        self.assertEqual((len(asked), asked[-1], asked.count(MAIN)), (7, MAIN, 2))

    def test_a_tree_that_is_too_long_for_one_answer_is_read_folder_by_folder(self):
        for deep in ([""], ["", "rattle/"], ["", "scripts/", "scripts/decisions/"]):
            with self.subTest(deep):
                self.waits(APART, brings=[TABLE], main=[[RULE]], deep=deep)
                self.merges(brings=[TABLE], main=[[CODE]], deep=deep)

    def test_a_proof_with_another_branch_waits(self):
        api = FakeGitHub(commits=Commits(REPO, HEAD))
        api.commits.instead["compare/"] = {"behind_by": 1}
        self.waits(f"ran on a merge into {BASE}, which main does not have", api)


class UnreadableTests(Resolved):
    """What the pull request was proved with is not known. The merge waits, and the notice names the cause."""

    def unread(self, reason, instead=None, kept=None, **commits):
        api = FakeGitHub(commits=Commits(REPO, HEAD, **commits))
        api.commits.instead |= instead or {}
        if kept is not None:
            api.commits.kept = kept
        self.waits("GitHub did not say what this pull request was proved with", api)
        self.waits(reason, api)

    def test_a_run_without_the_record_of_one_proof(self):
        row = Commits(REPO, HEAD).kept[0]
        others = {
            "no workflow was called": [],
            "another file was": [{**row, "path": f"{REPO}/.github/workflows/other.yml@{TESTED}"}],
            "the same file of another repository was": [{**row, "path": f"other/repository/{WORKFLOW}@{TESTED}"}],
            "the proof was called at two commits": [row, {**row, "sha": BASE}],
        }
        for name, kept in others.items():
            with self.subTest(name):
                self.unread("GitHub names no commit for the proof of this run", kept=kept)
        self.unread("GitHub gave another answer than the one expected", kept=[{**row, "path": None}])

    def test_a_proved_commit_that_is_not_the_merge_of_the_tested_head(self):
        base, head, other = ({"sha": sha} for sha in (BASE, HEAD, "d" * 40))
        for parents in ([], [base], [base, other], [head, base], [base, head, other]):
            with self.subTest(parents):
                made = {f"git/commits/{TESTED}": {"parents": parents}}
                self.unread(f"{TESTED}, which this run proved, is not the merge of its head", made)

    def test_a_question_that_github_does_not_answer(self):
        paths = (f"git/commits/{TESTED}", MAIN, f"git/trees/{BASE}", f"git/trees/{TESTED}", "compare/")
        for path in paths:
            with self.subTest(path):
                self.unread("HTTP 502", {path: GONE})

    def test_an_answer_of_another_shape(self):
        for path in (f"git/commits/{TESTED}", MAIN, f"git/trees/{BASE}", f"git/trees/{TESTED}", "compare/"):
            for answer in ([], {}, {"object": None, "parents": None, "tree": None, "truncated": False}, "text"):
                with self.subTest(path=path, answer=answer):
                    self.unread("(", {path: answer})
        self.unread("GitHub did not return a full commit SHA", {MAIN: {"object": {"sha": "main"}}})

    def test_a_folder_with_more_rows_than_github_gives(self):
        self.unread("GitHub gives only a part of the list of /", deep=[""], wide=[""])
        self.unread("GitHub gives only a part of the list of /rattle/", deep=["", "rattle/"], wide=["rattle/"])


class RecordTests(unittest.TestCase):
    """What makes the commit that GitHub keeps with the run the one that was proved."""

    pipeline = yaml.safe_load((ROOT / ".github/workflows/pipeline.yml").read_text())["jobs"]

    def test_the_proof_is_called_from_the_commit_that_is_tested(self):
        self.assertEqual(self.pipeline["proof"]["uses"], f"./{WORKFLOW}")
        self.assertEqual(self.pipeline["proof"]["with"], {"commit": "${{ needs.contract.outputs.tested_sha }}"})
        tested = next(step for step in self.pipeline["contract"]["steps"] if "EXPECTED_SHA" in step.get("env", {}))
        self.assertEqual(tested["env"]["EXPECTED_SHA"], "${{ github.sha }}")
        self.assertIn(WORKFLOW, FILES)

    def test_the_resolver_has_the_files_that_name_what_is_covered(self):
        jobs = yaml.safe_load((ROOT / ".github/workflows/pipeline-post-merge.yml").read_text())["jobs"]
        checkout = jobs["resolve"]["steps"][0]["with"]
        self.assertEqual((checkout["ref"], checkout["sparse-checkout"]), ("refs/heads/main", "scripts"))


if __name__ == "__main__":
    unittest.main()
