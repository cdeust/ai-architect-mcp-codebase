"""The workflow of the gate of the marketplace pins: what the rule on the MCP registry needs of it (ADR-0064).

The gate can wait for a release only if its job may read the runs of that release, and a change of what it says is
tried in its own pull request only if that change starts it. A copy of the workflow without one of these breaks a rule.
"""

import ast
from os.path import isfile
from pathlib import Path
import sys
import unittest

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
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
# The files of the repository that it judges, by the paths that it writes. Of a workflow it asks for the runs, and does
# not read the text.
SAID = set().union(*(says((ROOT / path).read_text(encoding="utf-8")) for path in CODE if path.endswith(".py")))
JUDGED = sorted(path for path in SAID if isfile(ROOT / path) and not path.startswith(".github/"))
TESTS = sorted(path.relative_to(ROOT).as_posix() for path in (ROOT / "scripts/tests").glob("*marketplace_pins*.py"))


class TheWorkflow(test_rattle_workflows.Rules):
    def rules(self, workflow):
        # `on` is a boolean in YAML 1.1.
        job = workflow["jobs"]["check-pins"]
        others = [it for name, it in workflow["jobs"].items() if name != "check-pins"]
        [asks] = [step for step in job["steps"] if f"scripts/{PROGRAM}" in step.get("run", "")]
        words = [word for step in job["steps"] for word in step.get("run", "").split()]
        starts = workflow[True]["pull_request"]["paths"]
        tested = [path.removesuffix(".py").replace("/", ".") for path in TESTS if "/test_check_" in path]
        reads = {"contents": "read"}
        return {
            "a change of the gate, of what it judges or of a test starts it": sorted(starts)
            == sorted([*CODE, *JUDGED, *TESTS, WORKFLOW]),
            "its job may read the runs, and nothing may write": job.get("permissions") == {**reads, "actions": "read"}
            and workflow["permissions"] == reads
            and not any("permissions" in it for it in others),
            "it asks GitHub with the token of the job": asks.get("env")
            == {"GITHUB_TOKEN": "${{ secrets.GITHUB_TOKEN }}"},
            "its tests run": sorted(word for word in words if word.startswith("scripts.tests.")) == tested,
        }

    def test_the_gate_is_more_than_its_program(self):
        for name in ("ci_decisions.py", "decisions/registry_version.tsv", "marketplace_pins_registry.py"):
            self.assertIn(name, GATE)
        for path in ("server.json", "manifest.json", ".claude-plugin/marketplace.json"):
            self.assertIn(path, JUDGED)

    def test_a_workflow_without_one_of_these_breaks_its_rule(self):
        starts, job, asks, tests = self.rules(yaml.safe_load((ROOT / WORKFLOW).read_text()))
        # The list of the marketplace is there for `push` too.
        lines = [f'      - "{path}"\n' for path in (*CODE, *JUDGED, *TESTS, WORKFLOW) if "marketplace.json" not in path]
        copies = {
            starts: [(line, "") for line in lines],
            job: [("      actions: read\n", ""), ("      actions: read\n", "      actions: write\n")],
            asks: [("          GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}\n", "          OTHER: 1\n")],
            tests: [(" \\\n            scripts.tests.test_check_marketplace_pins_registry_rule\n", "\n")],
        }
        self.assert_each_rule_is_broken_alone((ROOT / WORKFLOW).read_text(encoding="utf-8"), copies, {})


if __name__ == "__main__":
    unittest.main()
