"""What scripts/ci_rattle.sh answers to a proof, a table, a weakened set and a toolchain (ADR-0059, ADR-0062).

A script which ignores a failed proof, a table that differs, or a checker that accepts a weakened program fails a test
here. What spares a proof is in test_proof_record.py.
"""

import os
import subprocess
import sys
import unittest
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
from played_proof import CI_TABLE, COMMIT, LOOP, LOOP_COPY, TABLES, WEAKENING, Played, built  # noqa: E402
import proof_inputs  # noqa: E402

PINS = "scripts/rattle-tools.json"


class ProofScriptTests(unittest.TestCase):
    def test_proved_programs_that_print_their_tables_pass(self):
        played = Played()
        self.assertEqual(played.result.returncode, 0, played.result.stderr)
        self.assertIn("every table compared, every weakened set refused", played.result.stdout)
        self.assertTrue(any(COMMIT in call and "fetch" in call for call in played.calls))
        self.assertEqual(
            [call.split()[5] for call in played.calls if call.startswith("bazel")],
            ["build", "build", "shutdown"],
        )
        # No file of the machine or of the commit adds an option to those of the script.
        alone = "bazel --nosystem_rc --nohome_rc --noworkspace_rc --output_user_root="
        self.assertTrue(all(call.startswith(alone) for call in played.calls if call.startswith("bazel")))
        builds = [call for call in played.calls if " build " in call]
        self.assertTrue(all("--lockfile_mode=error" in call for call in builds))
        # GitHub is asked nothing outside of a run of it.
        self.assertFalse([call for call in played.calls if call.startswith("gh")])
        self.assertEqual(played.left, [])
        self.assertTrue(played.is_unchanged)

    def test_every_other_answer_stops_the_stage(self):
        patch, source = "rattle/weakened/rule.patch", "rattle/proof_record/src/main.rt"
        unnamed = WEAKENING.replace("Refused", "Changed")
        cases = {
            "a proof fails": ({"PROOF": "fails"}, "Checking the theorem"),
            "a table differs": ({"PRINTS": "another table"}, "commit its output"),
            "a table has no program": ({"files": {"src/decisions/gamma.tsv": ""}}, "gamma"),
            "a program has no table": (
                {"files": {"rattle/gamma/src/main.rt": "right\n", "rattle/gamma/BUILD.bazel": built("gamma")}},
                "gamma",
            ),
            "a program has two": ({"files": {"src/decisions/proof_record.tsv": TABLES[CI_TABLE]}}, "proof_record"),
            "a table of the CI differs": ({"files": {CI_TABLE: TABLES[CI_TABLE] + "more"}}, f"{CI_TABLE} is not what"),
            "a loop differs": ({"files": {LOOP_COPY: "another"}}, f"is not the text of {LOOP}"),
            "a weakened set is accepted": ({"WEAKENED": "accepted"}, "did not refuse"),
            "one of its programs is accepted": ({"WEAKENED": "partly"}, "did not refuse proof_record"),
            "it is refused at another place": ({"AT": "BUILD.bazel"}, "did not refuse complexity"),
            "its build fails elsewhere": ({"WEAKENED": "crashes"}, "did not refuse"),
            "a patch no longer applies": ({"files": {source: "other\n"}}, ""),
            "a patch names no file": ({"files": {patch: unnamed}}, "are to be refused"),
            "the compiler is not the pinned one": ({"BODY": "other"}, "pinned body changed"),
            "the system is not Linux": ({"SYSTEM": "Darwin"}, "not Darwin x86_64"),
            "the machine is not x86-64": ({"MACHINE": "aarch64"}, "not Linux aarch64"),
            "a table is a link": (
                {"files": {"kept.tsv": "the table", "src/decisions/complexity.tsv": ("->", "../../kept.tsv")}},
                "src/decisions/complexity.tsv has the mode 120000",
            ),
            "an input is another repository": ({"submodule": "rattle/gamma"}, "rattle/gamma has the mode 160000"),
            "a file is not in the commit": ({"beside": {"rattle/complexity/N.antt": ""}}, "?? rattle/complexity/N.antt"),
            "a file is not that of the commit": ({"beside": {PINS: "{}"}}, f" M {PINS}"),
            "a file of the commit is gone": ({"beside": {patch: None}}, f" D {patch}"),
        }
        for name, (change, message) in cases.items():
            with self.subTest(name):
                played = Played(**change)
                self.assertEqual(played.result.returncode, 1, played.result.stderr)
                self.assertIn(message, played.result.stderr)
                self.assertNotIn("every table compared", played.result.stdout)
                self.assertEqual((played.left, played.output), ([], ""))

    def test_nothing_that_could_turn_a_proof_off_is_built(self):
        build, module = "rattle/complexity/BUILD.bazel", "rattle/MODULE.bazel"
        lock = (ROOT / "rattle/MODULE.bazel.lock").read_text()
        patched = proof_inputs.MODULE.replace("path =", 'patches = ["//:a.patch"],\n    path =')
        cases = {
            "a program that is not proved": {build: built("complexity", "proved = False")},
            "a program that assumes": {build: built("complexity", 'axioms = ["Prim.Axiom.lem"]')},
            "a library that is not proved": {"rattle/row_rules/BUILD.bazel": built("row_rules", "proved = False")},
            "a crate without a build file": {build: None},
            "a program with the build file of another": {build: built("proof_record")},
            "options for Bazel": {"rattle/.bazelrc": "build --keep_going\n"},
            "folders that Bazel leaves out": {"rattle/REPO.bazel": 'ignore_directories(["complexity"])\n'},
            "a package around the crates": {"rattle/BUILD.bazel": ""},
            "a package in a crate": {"rattle/complexity/specs/BUILD.bazel": ""},
            "a rule of its own": {"rattle/complexity/rules.bzl": ""},
            "a source in Rust": {"rattle/complexity/src/other.rs": ""},
            "a module that is patched": {module: patched},
            "no module": {module: None},
            "other modules": {"rattle/MODULE.bazel.lock": lock.replace("https://bcr.bazel.build", "https://a.test")},
            "a crate that is a program and a library": {"rattle/complexity/src/lib.rt": ""},
            "a crate that is neither": {"rattle/complexity/src/main.rt": None},
        }
        for name, files in cases.items():
            with self.subTest(name):
                played = Played(files=files)
                self.assertEqual(played.result.returncode, 1, played.result.stderr)
                self.assertIn(f"rattle: {'/'.join(next(iter(files)).split('/')[:2])}", played.result.stderr)
                self.assertEqual((played.calls, played.left, played.output), ([], [], ""))

    def test_the_programs_of_this_repository_are_built_as_the_script_says(self):
        paths = [path for path in (ROOT / "rattle").rglob("*") if path.is_file()]
        names = {path.relative_to(ROOT).as_posix(): path for path in paths}
        # What a developer's Bazel left there.
        files = {name: path.read_bytes() for name, path in names.items() if not name.startswith("rattle/bazel-")}
        self.assertGreater(len(files), 100)
        self.assertEqual(list(proof_inputs.faults(files)), [])

    def test_a_file_that_the_proof_does_not_read_stops_nothing(self):
        for change in ({"files": {"kept.tsv": ("->", "elsewhere")}}, {"beside": {"src/lib.rs": "mod decisions;"}}):
            with self.subTest(change):
                played = Played(**change)
                self.assertEqual(played.result.returncode, 0, played.result.stderr)


class VerdictTests(unittest.TestCase):
    """The jobs that let a commit into main or publish it refuse the proof of another one, or none."""

    @staticmethod
    def jobs(name):
        return yaml.safe_load((ROOT / f".github/workflows/{name}.yml").read_text())["jobs"]

    def answer(self, step, tested, proved):
        variables = {"TESTED_SHA": tested, "PROVED_SHA": proved}
        command = ["bash", "-eo", "pipefail", "-c", step["run"]]
        return subprocess.run(command, env={**os.environ, **variables}).returncode

    def test_a_verdict_asks_for_the_proof_of_its_commit(self):
        # `merge` first asks for the jobs that it needs, and the job that starts a run again knows it by that step.
        verdicts = (("pipeline", "merge", 1), ("pipeline", "tag", 0), ("pipeline-post-merge", "tag", 0))
        for workflow, name, place in verdicts:
            with self.subTest(workflow=workflow, job=name):
                jobs = self.jobs(workflow)
                self.assertEqual(jobs["regression"]["outputs"], {"proved": "${{ steps.regression.outputs.commit }}"})
                self.assertTrue({"contract", "regression"} <= set(jobs[name]["needs"]))
                # The commit of main has to be there: without it the proof is always made.
                self.assertEqual(jobs["regression"]["steps"][0]["with"]["fetch-depth"], 2)
                step = jobs[name]["steps"][place]
                self.assertEqual(set(step), {"name", "env", "run"})
                self.assertEqual(step["env"]["TESTED_SHA"], "${{ needs.contract.outputs.tested_sha }}")
                self.assertEqual(step["env"]["PROVED_SHA"], "${{ needs.regression.outputs.proved }}")
                self.assertEqual(self.answer(step, COMMIT, COMMIT), 0)
                for tested, proved in ((COMMIT, "b" * 40), (COMMIT, ""), ("", "")):
                    self.assertEqual(self.answer(step, tested, proved), 1, (tested, proved))


class WeakenedTests(unittest.TestCase):
    """The weakened sets of this repository."""

    RATTLE = ROOT / "rattle"

    def refused(self, name):
        lines = (self.RATTLE / "weakened" / f"{name}.patch").read_text().splitlines()
        return [line.removeprefix("Refused: ") for line in lines if line.startswith("Refused: ")]

    def test_each_program_is_weakened_in_its_rule_its_printing_and_its_meaning(self):
        programs = {path.parts[-3] for path in self.RATTLE.glob("*/src/main.rt")}
        self.assertEqual({it.split("/")[0] for it in self.refused("rule")}, programs)
        self.assertEqual({it.split("/")[1] for it in self.refused("rule")}, {"src"})
        printing = [f"{it}/proofs/Lib.antt" for it in sorted(programs)]
        self.assertEqual(self.refused("printing"), printing)
        meaning = {file.split("/")[0] for file in self.refused("meaning")}
        self.assertEqual(meaning, programs)

    def test_each_library_and_each_loop_is_weakened_in_its_code_and_in_its_meaning(self):
        libraries = {path.parts[-3] for path in self.RATTLE.glob("*/src/lib.rt")}
        code = [f"{it}/src/lib.rt" for it in sorted(libraries)]
        self.assertEqual(self.refused("library-code"), code)
        meaning = {file.split("/")[0] for file in self.refused("library-meaning")}
        self.assertEqual(meaning, libraries)


if __name__ == "__main__":
    unittest.main()
