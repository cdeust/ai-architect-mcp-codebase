"""The workflow of the gate of the marketplace pins: what the rule on the MCP registry needs of it (ADR-0064).

A change of what the gate says is tried in its own pull request only if that change starts it, and the job starts again
after a silence only by the word that job-retry.yml reads. A copy of the workflow without its part breaks a rule.
"""

import ast
from os.path import isfile
from pathlib import Path
import sys
import unittest

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(Path(__file__).resolve().parent)]
import check_marketplace_pins  # noqa: E402
import ci_github  # noqa: E402
from test_decision_surface import says  # noqa: E402
import test_rattle_workflows  # noqa: E402

WORKFLOW = ".github/workflows/marketplace-pins.yml"
PROGRAM = "check_marketplace_pins.py"


def takes(name):
    """What a file of the gate takes from scripts/: what it imports, and the table that it asks."""
    for node in ast.walk(ast.parse((ROOT / "scripts" / name).read_text(encoding="utf-8"))):
        if isinstance(node, ast.ImportFrom):
            yield f"{node.module}.py"
        elif isinstance(node, ast.Import):
            yield from (f"{it.name}.py" for it in node.names)
        elif isinstance(node, ast.Call) and ast.unparse(node.func) == "decide":
            yield f"decisions/{node.args[0].value}.tsv"


def gate():
    """Every file of scripts/ that the gate is made of."""
    found, more = set(), {PROGRAM}
    while more:
        found |= more
        taken = {it for name in more if name.endswith(".py") for it in takes(name)}
        more = {it for it in taken - found if isfile(ROOT / "scripts" / it)}
    return sorted(found)


GATE = gate()
CODE = [f"scripts/{name}" for name in GATE]
# The files of the repository that it judges, by the paths that it writes. It names a workflow, and does not read it.
SAID = set().union(*(says((ROOT / path).read_text(encoding="utf-8")) for path in CODE if path.endswith(".py")))
JUDGED = sorted(path for path in SAID if isfile(ROOT / path) and not path.startswith(".github/"))
TESTS = sorted(path.relative_to(ROOT).as_posix() for path in (ROOT / "scripts/tests").glob("*marketplace_pins*.py"))


class TheWorkflow(test_rattle_workflows.Rules):
    def rules(self, workflow):
        # `on` is a boolean in YAML 1.1.
        job = workflow["jobs"]["check-pins"]
        [asks] = [step for step in job["steps"] if f"scripts/{PROGRAM}" in step.get("run", "")]
        words = [word for step in job["steps"] for word in step.get("run", "").split()]
        starts = workflow[True]["pull_request"]["paths"]
        tested = [path.removesuffix(".py").replace("/", ".") for path in TESTS if "/test_check_" in path]
        return {
            "a change of the gate, of what it judges or of a test starts it": sorted(starts)
            == sorted([*CODE, *JUDGED, *TESTS, WORKFLOW]),
            "no job may write": workflow["permissions"] == {"contents": "read"}
            and not any("permissions" in it for it in workflow["jobs"].values()),
            "it asks GitHub with the token of the job": asks.get("env")
            == {"GITHUB_TOKEN": "${{ secrets.GITHUB_TOKEN }}"},
            "its tests run": sorted(word for word in words if word.startswith("scripts.tests.")) == tested,
        }

    def test_the_gate_is_more_than_its_program(self):
        for name in ("ci_decisions.py", "decisions/registry_version.tsv", "marketplace_pins_registry.py"):
            self.assertIn(name, GATE)
        for path in ("server.json", "manifest.json", ".claude-plugin/marketplace.json"):
            self.assertIn(path, JUDGED)

    def test_its_word_for_a_silence_is_the_one_that_starts_a_job_again(self):
        self.assertEqual(check_marketplace_pins.SILENCE, ci_github.SILENCE)

    def test_a_workflow_without_one_of_these_breaks_its_rule(self):
        starts, job, asks, tests = self.rules(yaml.safe_load((ROOT / WORKFLOW).read_text()))
        # The list of the marketplace is there for `push` too.
        lines = [f'      - "{path}"\n' for path in (*CODE, *JUDGED, *TESTS, WORKFLOW) if "marketplace.json" not in path]
        copies = {
            starts: [(line, "") for line in lines],
            job: [
                ("permissions:\n  contents: read\n", "permissions:\n  contents: write\n"),
                ("permissions:\n  contents: read\n", "permissions:\n  contents: read\n  actions: write\n"),
                ("  check-pins:\n", "  check-pins:\n    permissions: write-all\n"),
                ("  canonical-drift:\n", "  canonical-drift:\n    permissions: write-all\n"),
            ],
            asks: [("          GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}\n", "          OTHER: 1\n")],
            tests: [(" \\\n            scripts.tests.test_check_marketplace_pins_registry_rule\n", "\n")],
        }
        self.assert_each_rule_is_broken_alone((ROOT / WORKFLOW).read_text(encoding="utf-8"), copies, {})


if __name__ == "__main__":
    unittest.main()
