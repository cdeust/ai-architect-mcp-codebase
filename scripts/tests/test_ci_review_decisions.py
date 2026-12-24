"""The decisions of the Claude reviews, whole: each is a finite table over named facts (ADR-0065).

A table that a proved program prints can take the place of a function here; these tests then hold it to the same
rows. The decision of the resolver, `_review_hold`, is in test_ci_review_dictates_merge.py.
"""

from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ci_review_decisions  # noqa: E402


class DecisionTests(unittest.TestCase):
    def setUp(self):
        self.ns = ci_review_decisions

    def table(self, name, count):
        rows = list(self.ns.rows(getattr(self.ns, name)))
        self.assertEqual(len(rows), count)
        return rows

    def test_the_repository_knows_the_author_of_a_pull_request_it_reviews(self):
        for facts, said in self.table("author", 8):
            with self.subTest(**facts):
                self.assertEqual(said, "admitted" if any(facts.values()) else "stranger")
        self.assertEqual([facts for facts, said in self.table("candidate", 64) if said], [dict.fromkeys(
            ("is_open", "this_head", "from_here", "into_default", "into_here", "admitted"), True
        )])

    def test_a_head_has_one_pull_request_to_review_when_it_is_alone_and_no_draft(self):
        one = [facts for facts, said in self.table("found", 8) if said]
        self.assertEqual(one, [{"some": True, "several": False, "ready": True}])

    def test_the_model_is_called_only_for_a_pull_request_with_budget_whose_head_is_new_or_asked_again(self):
        for facts, said in self.table("admission", 32):
            new = not facts["merges_unread"] and not facts["head_reviewed"]
            called = facts["pull_found"] and facts["budget_left"] and (facts["asked_again"] or new)
            with self.subTest(**facts):
                self.assertEqual(said == self.ns.REVIEW, called)
        self.assertEqual(
            {said for _, said in self.table("admission", 32)},
            {"review", "no pull request", "merges unread", "budget spent", "head reviewed"},
        )

    def test_an_attempt_that_answered_is_read_and_is_a_review_when_every_part_did(self):
        for facts, said in self.table("attempt", 4):
            with self.subTest(**facts):
                self.assertEqual(said != self.ns.NOTHING, facts["answered_now"])
                self.assertEqual(said == self.ns.REVIEW, all(facts.values()))
        self.assertEqual({said for _, said in self.table("attempt", 4)}, {"review", "in part", "nothing"})

    def test_a_result_is_open_or_lost_until_another_review_answers_for_it(self):
        for facts, said in self.table("standing", 8):
            with self.subTest(**facts):
                self.assertEqual(said == "open", facts["readable"] and not facts["taken_up"])
                self.assertEqual(said == "lost", not any(facts.values()))
        self.assertEqual({said for _, said in self.table("standing", 8)}, {"taken", "open", "lost"})

    def test_a_review_starts_from_the_last_one_only_when_every_fact_holds(self):
        for facts, said in self.table("scope", 32):
            with self.subTest(**facts):
                self.assertEqual(said, "since" if all(facts.values()) else "whole")

    def test_only_a_change_that_was_shown_is_left_out(self):
        for facts, said in self.table("reading", 32):
            with self.subTest(**facts):
                self.assertEqual(said == "read", facts["before_shown"] and facts["same_change"])
                # What was pushed says nothing of a side that moved under it, nor of lines that were not shown.
                others = all(facts[name] for name in ("same_base", "modified_since", "before_shown", "pushed_shown"))
                self.assertEqual(said == "pushed", not facts["same_change"] and others)
        self.assertEqual({said for _, said in self.table("reading", 32)}, {"read", "pushed", "whole"})

    def test_a_file_is_recorded_as_shown_when_its_lines_were_here_or_before(self):
        never = [facts for facts, said in self.table("seen", 4) if not said]
        self.assertEqual(never, [{"given_whole": True, "lines_shown": False}])

    def test_a_loss_is_carried_until_it_is_said(self):
        carried = [facts for facts, said in self.table("loss_carried", 4) if said]
        self.assertEqual(carried, [{"results_known": False, "loss_said": False}])

    def test_a_run_leaves_a_name_once(self):
        left = [facts for facts, said in self.table("leaves", 4) if said]
        self.assertEqual(left, [{"looked_for": True, "left_before": False}])

    def test_a_file_nobody_can_read_is_a_cut(self):
        for facts, said in self.table("display", 8):
            with self.subTest(**facts):
                self.assertEqual(said == "cut", not any(facts.values()))
                self.assertEqual(said == "shown", facts["readable"] and not facts["known_type"])

    def test_the_input_is_whole_only_when_nothing_is_missing_or_refused(self):
        whole = [facts for facts, said in self.table("complete", 8) if said]
        self.assertEqual(whole, [{"lists_agree": True, "files_shown": True, "controls_found": False}])

    def test_a_block_without_a_reason_of_its_own_part_is_not_explained(self):
        unexplained = [facts for facts, said in self.table("explained", 8) if not said]
        self.assertEqual(unexplained, [{"approves": False, "names_blocker": False, "earlier_open": False}])

    def test_the_next_review_starts_from_this_one_only_when_every_fact_holds(self):
        for facts, said in self.table("resumable", 8):
            with self.subTest(**facts):
                self.assertIs(said, all(facts.values()))

    def test_one_row_alone_approves(self):
        rows = self.table("verdict", 32)
        approved = [facts for facts, said in rows if said == "approve"]
        self.assertEqual(
            approved,
            [{
                "input_complete": True, "results_known": True, "all_answered": True, "all_approve": True,
                "blocker_open": False,
            }],
        )
        for facts, said in rows:
            with self.subTest(**facts):
                # An input that is not whole, or a result that is lost, blocks whatever was answered; a part without
                # an answer gives no verdict.
                if not facts["input_complete"] or not facts["results_known"]:
                    self.assertEqual(said, "block")
                elif not facts["all_answered"]:
                    self.assertEqual(said, "none")


if __name__ == "__main__":
    unittest.main()
