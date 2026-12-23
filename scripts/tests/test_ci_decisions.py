"""scripts/ci_decisions.py: the CI reads its decisions from the proved tables, and says none itself (ADR-0064)."""

import itertools
from pathlib import Path
import re
import sys
import unittest

ROOT = Path(__file__).resolve().parents[2]
SCRIPTS = ROOT / "scripts"
sys.path.insert(0, str(SCRIPTS))
from ci_decisions import TABLES, Undecided, decide, section_of  # noqa: E402

PROGRAMS = sorted(path.stem for path in TABLES.glob("*.tsv"))
READERS = [*SCRIPTS.glob("*.py"), *ROOT.glob(".github/*/publish.py")]


def sections(program):
    lines = (TABLES / f"{program}.tsv").read_text(encoding="utf-8").splitlines()
    return sorted({line.split("\t", 1)[0] for line in lines})


class TheTables(unittest.TestCase):
    def test_each_line_is_the_answer_to_its_facts(self):
        for program in PROGRAMS:
            for name in sections(program):
                facts, lines = section_of(program, name)
                with self.subTest(program=program, section=name):
                    # One line for each combination, so that no question is left without an answer.
                    combinations = list(itertools.product((False, True), repeat=len(facts)))
                    self.assertEqual([cells for cells, _ in lines], combinations)
                    for cells, answer in lines:
                        self.assertEqual(decide(program, name, **dict(zip(facts, cells))), answer)

    def test_every_section_is_read_by_a_script(self):
        code = "\n".join(path.read_text(encoding="utf-8") for path in READERS)
        asked = set(re.findall(r'(?:decide|step)\(\s*"(\w+)",\s*"(\w+)"', code))
        self.assertEqual(asked, {(program, name) for program in PROGRAMS for name in sections(program)})


class AQuestion(unittest.TestCase):
    def test_a_fact_that_changes_nothing_is_not_asked(self):
        def never():
            raise AssertionError("asked for nothing")

        # The record of another repository: what its run was, GitHub is not asked.
        rest = dict.fromkeys(section_of("proof_record", "receipt").facts[1:], never)
        self.assertEqual(decide("proof_record", "receipt", same_repository=False, **rest), "passed_over")

    def test_the_facts_are_asked_in_the_order_of_the_table(self):
        asked = []

        def said(fact, answer):
            asked.append(fact)
            return answer

        facts = section_of("proof_record", "receipt").facts
        given = {fact: lambda fact=fact: said(fact, True) for fact in reversed(facts)}
        self.assertEqual(decide("proof_record", "receipt", **given), "kept")
        self.assertEqual(asked, list(facts))

    def test_a_question_that_is_not_the_table_s_is_an_error(self):
        entry = {"is_file": True, "is_program": False}
        self.assertEqual(decide("proof_record", "entry", **entry), "counted")
        for what, ask in {
            "another program": lambda: decide("unknown", "entry", **entry),
            "another section": lambda: decide("proof_record", "unknown", **entry),
            "a fact is missing": lambda: decide("proof_record", "entry", is_file=False),
            "a fact too many": lambda: decide("proof_record", "entry", **entry, more=True),
            "no yes or no": lambda: decide("proof_record", "entry", **{**entry, "is_file": 0}),
            "a function that says neither": lambda: decide("proof_record", "entry", **{**entry, "is_file": str}),
        }.items():
            with self.subTest(what), self.assertRaises((Undecided, FileNotFoundError)):
                ask()


if __name__ == "__main__":
    unittest.main()
