"""The decisions of the Claude reviews, whole: each is a finite table over named facts (ADR-0064).

A table that a proved program prints can take the place of a function here; these tests then hold it to the same
rows. The decision of the resolver, `_review_hold`, is in test_ci_review_dictates_merge.py.
"""

from pathlib import Path
import importlib.util
import unittest

ROOT = Path(__file__).resolve().parents[2]


def load():
    spec = importlib.util.spec_from_file_location("decisions", ROOT / "scripts/ci_review_decisions.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class DecisionTests(unittest.TestCase):
    def setUp(self):
        self.ns = load()

    def table(self, name, count):
        rows = list(self.ns.rows(getattr(self.ns, name)))
        self.assertEqual(len(rows), count)
        return rows

    def test_the_model_is_called_only_for_a_pull_request_with_budget_whose_head_is_new_or_asked_again(self):
        for facts, said in self.table("admission", 16):
            called = facts["pull_found"] and facts["budget_left"] and (facts["asked_again"] or not facts["head_reviewed"])
            with self.subTest(**facts):
                self.assertEqual(said == self.ns.REVIEW, called)
        self.assertEqual(
            {said for _, said in self.table("admission", 16)},
            {"review", "no pull request", "budget spent", "head reviewed"},
        )

    def test_a_review_reads_what_was_pushed_only_when_every_fact_holds(self):
        for facts, said in self.table("scope", 8):
            with self.subTest(**facts):
                self.assertEqual(said, "since" if all(facts.values()) else "whole")

    def test_the_input_is_whole_only_when_the_lists_agree_and_nothing_was_refused(self):
        whole = [facts for facts, said in self.table("complete", 4) if said]
        self.assertEqual(whole, [{"lists_agree": True, "controls_found": False}])

    def test_one_row_alone_approves(self):
        rows = self.table("verdict", 16)
        approved = [facts for facts, said in rows if said == "approve"]
        self.assertEqual(
            approved,
            [{"input_complete": True, "all_answered": True, "all_approve": True, "blocker_open": False}],
        )
        for facts, said in rows:
            with self.subTest(**facts):
                # An input that is not whole blocks whatever was answered; a part without an answer gives no verdict.
                if not facts["input_complete"]:
                    self.assertEqual(said, "block")
                elif not facts["all_answered"]:
                    self.assertEqual(said, "none")


if __name__ == "__main__":
    unittest.main()
