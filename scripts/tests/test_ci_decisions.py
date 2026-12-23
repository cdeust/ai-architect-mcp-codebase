"""scripts/ci_decisions.py: the CI reads its decisions from the proved tables, and says none itself (ADR-0064)."""

import ast
import itertools
from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[2]
SCRIPTS = ROOT / "scripts"
sys.path.insert(0, str(SCRIPTS))
from ci_decisions import TABLES, Undecided, decide, section_of  # noqa: E402

PROGRAMS = sorted(path.stem for path in TABLES.glob("*.tsv"))
# Whoever asks a table names its program and its section first.
READERS = [*SCRIPTS.glob("*.py"), *ROOT.glob(".github/*/publish.py")]
ASKS = {"decide", "step"}
# The sections of this one are functions of ci_review_decisions.py, by the same names: a script asks by a call of one.
FUNCTIONS = "pull_review"


def sections(program):
    lines = (TABLES / f"{program}.tsv").read_text(encoding="utf-8").splitlines()
    return sorted({line.split("\t", 1)[0] for line in lines})


def questions():
    """Every question of a script, as its place, what it asks, and the facts that it gives."""
    named = sections(FUNCTIONS)
    for path in sorted(READERS):
        for node in ast.walk(ast.parse(path.read_text(encoding="utf-8"))):
            if not isinstance(node, ast.Call):
                continue
            module, _, name = ast.unparse(node.func).rpartition(".")
            asked = tuple(it.value for it in node.args[:2] if isinstance(it, ast.Constant))
            if name in ASKS and len(asked) == 2:
                yield f"{path.name}:{node.lineno}", asked, node.keywords
            elif module == "decisions" and name in named:
                yield f"{path.name}:{node.lineno}", (FUNCTIONS, name), node.keywords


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

    def test_every_section_of_every_table_is_asked_by_a_script(self):
        # What is proved and printed for nobody is dead: it comes with the script that asks it.
        printed = {(program, name) for program in PROGRAMS for name in sections(program)}
        self.assertEqual({asked for _, asked, _ in questions()}, printed)

    def test_no_script_gives_a_fact_that_is_always_the_same(self):
        # Half of the lines would be for nobody.
        for place, asked, facts in questions():
            for fact in facts:
                with self.subTest(place=place, asked=asked, fact=fact.arg):
                    self.assertNotIsInstance(fact.value, ast.Constant)


class AQuestion(unittest.TestCase):
    def test_a_fact_that_changes_nothing_is_not_asked(self):
        def never():
            raise AssertionError("asked for nothing")

        # A record of another kind: nothing else of it is read.
        rest = dict.fromkeys(section_of("proof_record", "receipt").facts[1:], never)
        self.assertEqual(decide("proof_record", "receipt", this_kind=False, **rest), "passed_over")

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
        entry = {"has_a_place": True, "is_file": True, "is_program": False}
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
