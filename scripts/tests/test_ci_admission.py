"""The jobs that let a commit into main, or publish it, ask for each job before them and for the proof of that very
commit (ADR-0062, point 14). The steps are those of the workflows, run as GitHub runs them."""

import itertools
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import ci_admission  # noqa: E402
from ci_decisions import decide  # noqa: E402

COMMIT, OTHER = "a" * 40, "b" * 40
ASK = "python3 -I scripts/ci_start.py scripts/ci_admission.py"
# Where a run says that its commit may be merged, or tagged, and whose copy of the scripts says so.
PLACES = {("pipeline", "merge"): "${{ github.sha }}", ("pipeline", "admission"): "refs/heads/main"}
PLACES |= {("pipeline-post-merge", "admission"): "refs/heads/main"}
TESTED = ["contract", "unit", "regression", "proof", "e2e", "environment", "install"]


def jobs(workflow):
    return yaml.safe_load((ROOT / f".github/workflows/{workflow}.yml").read_text())["jobs"]


def needs(tested=COMMIT, proved=COMMIT, names=TESTED, **results):
    """What GitHub gives as `needs`: the result of each job, and the outputs of the two that name a commit."""
    said = {name: {"result": results.get(name, "success"), "outputs": {}} for name in names}
    for job, output, value in (("contract", "tested_sha", tested), ("proof", "commit", proved)):
        if job in said and value is not None:
            said[job]["outputs"] = {output: value}
    return said


class WorkflowTests(unittest.TestCase):
    def test_every_place_that_admits_a_commit_asks_before_anything_else(self):
        for (workflow, name), ref in PLACES.items():
            with self.subTest(workflow=workflow, job=name):
                job = jobs(workflow)[name]
                self.assertEqual(job["needs"], TESTED)
                checkout, ask, *hands_over = job["steps"]
                # The job that tags has no checkout: this one gives it a program (test_ci_no_answer_of_a_step.py).
                self.assertEqual([step["id"] for step in hands_over], ["silence"] if name == "admission" else [])
                self.assertEqual(job["permissions"], {"contents": "read"})
                # A job that did not succeed would leave it out, and a job that is left out counts as passed.
                self.assertIn("always() && !cancelled()", " ".join(job["if"].split()))
                self.assertEqual(checkout["with"], {"ref": ref, "sparse-checkout": "scripts", "persist-credentials": False})
                self.assertEqual((ask["env"], ask["run"]), ({"NEEDS": "${{ toJSON(needs) }}"}, ASK))
                self.assertNotIn("if", ask)

    def test_no_other_step_asks_and_none_compares_the_two_commits_by_itself(self):
        for workflow in ("pipeline", "pipeline-post-merge"):
            text = (ROOT / f".github/workflows/{workflow}.yml").read_text()
            self.assertEqual(text.count(ASK), sum(1 for place in PLACES if place[0] == workflow))
            self.assertNotIn("needs.proof.outputs", text)

    def test_nothing_is_tagged_that_was_not_admitted(self):
        for workflow in ("pipeline", "pipeline-post-merge"):
            tag = jobs(workflow)["tag"]
            self.assertEqual(tag["needs"], ["contract", "admission"])
            self.assertIn("needs.admission.result == 'success'", " ".join(tag["if"].split()).split(" && "))

    def test_the_two_jobs_give_the_commits_that_are_read(self):
        for workflow in ("pipeline", "pipeline-post-merge"):
            self.assertIn("tested_sha", jobs(workflow)["contract"]["outputs"])
        called = yaml.safe_load((ROOT / ".github/workflows/rattle-proof.yml").read_text())
        self.assertIn("commit", called.get("on", called.get(True))["workflow_call"]["outputs"])


class AnswerTests(unittest.TestCase):
    def answer(self, said):
        """The exit code of the step, what it prints, and its line of the summary."""
        with tempfile.TemporaryDirectory() as folder:
            summary = Path(folder, "summary")
            variables = {**os.environ, "GITHUB_STEP_SUMMARY": str(summary), "NEEDS": json.dumps(said, indent=2)}
            command = ["bash", "-eo", "pipefail", "-c", ASK]
            done = subprocess.run(command, cwd=ROOT, capture_output=True, text=True, env=variables)
            return done.returncode, done.stdout, summary.read_text()

    def admitted(self, said):
        code, out, summary = self.answer(said)
        self.assertEqual((code, "::error::" in out), (0, False), out)
        self.assertEqual(summary, f"## Admitted: every job is green on {COMMIT}, and its decisions were proved\n")

    def refused(self, reason, said):
        code, out, summary = self.answer(said)
        self.assertEqual((code, summary), (1, f"## Refused: {reason}\n"))
        self.assertIn(f"::error::{reason}\n", out)

    def test_the_proof_of_the_tested_commit_is_admitted(self):
        self.admitted(needs())

    def test_a_proof_that_is_absent_or_of_another_commit_is_refused(self):
        self.refused("the job `proof` names no commit that it proved", needs(proved=None))
        self.refused("the proof is of another commit than the one that was tested", needs(proved=OTHER))
        self.refused("the job `contract` names no commit that was tested", needs(tested=None))
        # Two names that are not there are no commit in common.
        self.refused("the job `contract` names no commit that was tested", needs(tested=None, proved=None))

    def test_a_job_that_is_not_green_is_named(self):
        # The proof names its commit before it is made: that name alone is no word on how it ended.
        for name, result in itertools.product(TESTED, ("failure", "cancelled", "skipped", "")):
            with self.subTest(job=name, result=result):
                self.assertEqual(ci_admission.not_green(needs(**{name: result})), {name: result})
        self.refused("not green on this commit: e2e (skipped), proof (failure)", needs(proof="failure", e2e="skipped"))

    def test_a_job_that_names_a_commit_and_is_not_there_is_refused(self):
        rest = [name for name in TESTED if name not in ("contract", "proof")]
        self.refused("not green on this commit: contract (not there), proof (not there)", needs(names=rest))
        self.refused("not green on this commit: contract (not there), proof (not there)", {})

    def test_what_is_no_whole_commit_names_none(self):
        # What the text of an output names is read apart from what is decided of it.
        for text in ("", "main", "a" * 39, "a" * 41, "A" * 40, f"{COMMIT}\n", f" {COMMIT}"):
            with self.subTest(text):
                self.assertIsNone(ci_admission.named(needs(proved=text), "proof", "commit"))
        self.assertEqual(ci_admission.named(needs(proved=OTHER), "proof", "commit"), OTHER)

    def test_one_line_of_the_table_admits(self):
        facts = ("some_job_not_green", "names_tested", "names_proved", "same_commit")
        lines = itertools.product((False, True), repeat=len(facts))
        passes = [line for line in lines if decide("tested_run", "admission", **dict(zip(facts, line))) == "pass"]
        self.assertEqual(passes, [(False, True, True, True)])


if __name__ == "__main__":
    unittest.main()
