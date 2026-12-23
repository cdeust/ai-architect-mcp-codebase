"""What scripts/ci_rattle.sh answers to a proof, a table, a weakened set and a toolchain (ADR-0059, ADR-0062).

A script which ignores a failed proof, a table that differs, or a checker that accepts a weakened program fails a test
here. So does one which runs a program that may do more than print, or takes a weakened set that changes more than
sources. What spares a proof is in test_proof_record.py.
"""

import json
import os
import subprocess
import sys
import unittest
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
from played_proof import CI_TABLE, COMMIT, LISTED, PRINTING, TABLES, WEAKENING, Played, built  # noqa: E402
import proof_inputs  # noqa: E402

PINS = proof_inputs.PINS
PATCH = "rattle/weakened/rule.patch"
CLAIM, PROOFS = (f"rattle/verify_verdict/proofs/{name}.antt" for name in ("Guarantee", "Lib"))


def patched(path, before="right", after="wrong"):
    """The weakened set of a file of one line, whose first line says what is to be refused."""
    return f"Refused: verify_verdict/src/main.rt\n\n--- a/{path}\n+++ b/{path}\n@@ -1 +1 @@\n-{before}\n+{after}\n"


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
        # GitHub is asked nothing here.
        self.assertFalse([call for call in played.calls if call.startswith("gh")])
        self.assertEqual(played.left, [])
        self.assertTrue(played.is_unchanged)

    def test_every_other_answer_stops_the_proof(self):
        source = "rattle/proof_record/src/main.rt"
        unnamed = WEAKENING.replace("Refused", "Changed")
        cases = {
            "a proof fails": ({"PROOF": "fails"}, "Checking the theorem"),
            "a table differs": ({"PRINTS": "another table"}, "commit its output"),
            "a table has no program": ({"files": {"src/decisions/gamma.tsv": ""}}, "gamma"),
            "a program has no table": (
                {"files": {f"rattle/gamma/{name}": body for name, body in self.program("gamma").items()}},
                "gamma",
            ),
            "a program has two": ({"files": {"src/decisions/proof_record.tsv": TABLES[CI_TABLE]}}, "proof_record"),
            "a table of the CI differs": ({"files": {CI_TABLE: TABLES[CI_TABLE] + "more"}}, f"{CI_TABLE} is not what"),
            "a weakened set is accepted": ({"WEAKENED": "accepted"}, "did not refuse"),
            "one of its programs is accepted": ({"WEAKENED": "partly"}, "did not refuse proof_record"),
            "it is refused at another place": ({"AT": "BUILD.bazel"}, "did not refuse verify_verdict"),
            "its build fails elsewhere": ({"WEAKENED": "crashes"}, "did not refuse"),
            "a patch no longer applies": ({"files": {source: "other\n"}}, ""),
            "a patch names no file": ({"files": {PATCH: unnamed}}, "are to be refused"),
            "the compiler is not the pinned one": ({"BODY": "other"}, "pinned body changed"),
            "the system is not Linux": ({"SYSTEM": "Darwin"}, "not Darwin x86_64"),
            "the machine is not x86-64": ({"MACHINE": "aarch64"}, "not Linux aarch64"),
            "a table is a link": (
                {"files": {"kept.tsv": "the table", "src/decisions/verify_verdict.tsv": ("->", "../../kept.tsv")}},
                "src/decisions/verify_verdict.tsv, of the mode 120000, is no file that a proof reads",
            ),
            "an input is another repository": ({"submodule": "rattle/gamma"}, "rattle/gamma, of the mode 160000"),
            "a table is in a folder of the tables": (
                {"files": {"src/decisions/more/gamma.tsv": ""}},
                "src/decisions/more/gamma.tsv, of the mode 100644, is no file that a proof reads",
            ),
            "a file is not in the commit": (
                {"beside": {"rattle/verify_verdict/N.antt": ""}},
                "?? rattle/verify_verdict/N.antt",
            ),
            "a file is not that of the commit": ({"beside": {PINS: "{}"}}, f" M {PINS}"),
            "a file of the commit is gone": ({"beside": {PATCH: None}}, f" D {PATCH}"),
        }
        for name, (change, message) in cases.items():
            with self.subTest(name):
                played = Played(**change)
                self.assertEqual(played.result.returncode, 1, played.result.stderr)
                self.assertIn(message, played.result.stderr)
                self.assertNotIn("every table compared", played.result.stdout)
                self.assertEqual(played.left, [])

    @staticmethod
    def program(name):
        """The files of a program, as another one has them."""
        claim = (ROOT / CLAIM).read_text().replace(" Rattle.verify_verdict.", f" Rattle.{name}.")
        return {
            "src/main.rt": "right\n",
            "BUILD.bazel": built(name),
            "proofs/Lib.antt": proof_inputs.PROOFS,
            "proofs/Guarantee.antt": claim,
        }

    def assert_refused_before_anything_runs(self, played, *said):
        self.assertEqual(played.result.returncode, 1, played.result.stderr)
        for message in said:
            self.assertIn(message, played.result.stderr)
        self.assertEqual((played.calls, played.left), ([], []))

    def test_nothing_that_could_turn_a_proof_off_is_built(self):
        build, module = "rattle/verify_verdict/BUILD.bazel", "rattle/MODULE.bazel"
        lock = (ROOT / "rattle/MODULE.bazel.lock").read_text()
        patched = proof_inputs.MODULE.replace("path =", 'patches = ["//:a.patch"],\n    path =')
        cases = {
            "a program that is not proved": {build: built("verify_verdict", "proved = False")},
            "a program that assumes": {build: built("verify_verdict", 'axioms = ["Prim.Axiom.lem"]')},
            "a library that is not proved": {"rattle/row_rules/BUILD.bazel": built("row_rules", "proved = False")},
            "a crate without a build file": {build: None},
            "a program with the build file of another": {build: built("proof_record")},
            "options for Bazel": {"rattle/.bazelrc": "build --keep_going\n"},
            "folders that Bazel leaves out": {"rattle/REPO.bazel": 'ignore_directories(["verify_verdict"])\n'},
            "a package around the crates": {"rattle/BUILD.bazel": ""},
            "a package in a crate": {"rattle/verify_verdict/specs/BUILD.bazel": ""},
            "a rule of its own": {"rattle/verify_verdict/rules.bzl": ""},
            "a source in Rust": {"rattle/verify_verdict/src/other.rs": ""},
            "a module that is patched": {module: patched},
            "no module": {module: None},
            "other modules": {"rattle/MODULE.bazel.lock": lock.replace("https://bcr.bazel.build", "https://a.test")},
            "a crate that is a program and a library": {"rattle/verify_verdict/src/lib.rt": ""},
            "a crate that is neither": {"rattle/verify_verdict/src/main.rt": None},
            "another Bazel": {"rattle/.bazelversion": "9.3.0\n"},
            "no word on the Bazel": {"rattle/.bazelversion": None},
        }
        for name, files in cases.items():
            with self.subTest(name):
                played = Played(files=files)
                said = f"rattle: {'/'.join(next(iter(files)).split('/')[:2])}"
                self.assert_refused_before_anything_runs(played, said)

    def test_no_program_runs_that_claims_more_than_to_print_its_table(self):
        claim, proofs = (ROOT / CLAIM).read_text(), proof_inputs.PROOFS
        unnamed = "is not a claim that scripts/proof_inputs.py names"
        unchecked = "so nothing checks the claim"
        cases = {
            "it may do more than print": (CLAIM, claim.replace("AlwaysOfCalls (Printing table)", "λ _. ⊤"), unnamed),
            "it may stop with a panic": (CLAIM, claim.replace("may_panic = false", "may_panic = true"), unnamed),
            "its last line is a comment": (
                CLAIM,
                claim.replace("\nits_claim = refl", "\n-- its_claim = refl"),
                unnamed,
            ),
            "it has the claim of another program": (
                CLAIM,
                claim.replace(" Rattle.verify_verdict.", " Rattle.proof_record."),
                unnamed,
            ),
            "it claims nothing": (CLAIM, None, unnamed),
            "its proofs don't name its claim": (PROOFS, proofs.replace("mod Guarantee\n", ""), unchecked),
            "they name it in a comment": (PROOFS, proofs.replace("mod Guarantee", "-- mod Guarantee"), unchecked),
            "they name it after a comment is opened": (PROOFS, "{-\n" + proofs, unchecked),
            "it has no proofs": (PROOFS, None, unchecked),
            "printing is another thing": (PRINTING, (ROOT / PRINTING).read_text() + "\n", "is not the one that"),
            "printing is nothing": (PRINTING, None, "is not the one that"),
        }
        for name, (path, body, message) in cases.items():
            with self.subTest(name):
                self.assertNotEqual(body, (ROOT / path).read_text())
                self.assert_refused_before_anything_runs(Played(files={path: body}), f"rattle: {path} ", message)

    def test_a_weakened_set_changes_sources_and_nothing_else(self):
        source, build = "verify_verdict/src/main.rt", "verify_verdict/BUILD.bazel"
        tables = "scripts/decisions/verify_verdict.tsv"
        header = "Refused: verify_verdict/src/main.rt\n\n"
        moved = f"diff --git a/{source} b/verify_verdict/src/other.rt\nsimilarity index 100%\n"
        cases = {
            "a build file": (patched(build), build),
            "Bazel's options": (f"{header}--- /dev/null\n+++ b/.bazelrc\n@@ -0,0 +1 @@\n+build\n", ".bazelrc"),
            "a program beside a source": (patched(source) + patched(build).partition("\n\n")[2], build),
            "it adds a source": (
                f"{header}--- /dev/null\n+++ b/verify_verdict/src/other.rt\n@@ -0,0 +1 @@\n+right\n",
                "verify_verdict/src/other.rt",
            ),
            "it changes one that is not there": (patched("verify_verdict/src/other.rt"), "verify_verdict/src/other.rt"),
            "it removes a source": (f"{header}--- a/{source}\n+++ /dev/null\n@@ -1 +0,0 @@\n-right\n", source),
            "it renames a source": (
                f"{header}{moved}rename from {source}\nrename to verify_verdict/src/other.rt\n",
                "verify_verdict/src/other.rt",
            ),
            "it lets a source be started": (
                f"{header}diff --git a/{source} b/{source}\nold mode 100644\nnew mode 100755\n",
                source,
            ),
            "a table above the folder": (patched(f"../{tables}"), tables),
            "a file of the machine": (patched("/etc/passwd"), "etc/passwd"),
            "itself": (patched("weakened/rule.patch"), PATCH),
        }
        for name, (body, path) in cases.items():
            with self.subTest(name):
                played = Played(files={PATCH: body})
                said = f"rattle: {PATCH} has to change sources of the commit and nothing else"
                self.assert_refused_before_anything_runs(played, said, path)
        for name, body in {"a script": "Refused: a\n#!/bin/sh\ntouch a\n", "nothing": ""}.items():
            with self.subTest(name):
                played = Played(files={PATCH: body})
                self.assert_refused_before_anything_runs(played, f"rattle: {PATCH} is no patch that git reads")
        with self.subTest("a set for ed, which `patch` would hand to it"):
            played = Played(files={PATCH: f"{header}--- a/{source}\n+++ b/{source}\n1c\nwrong\n.\nw\n"})
            self.assert_refused_before_anything_runs(played, f"rattle: {PATCH} ")

    def test_the_tools_that_prove_are_pinned_whole(self):
        pins = json.loads((ROOT / PINS).read_text())
        elsewhere = pins["bazel"] | {"url": pins["bazel"]["url"].replace("github.com", "a.test")}
        whole, releases = "doesn't say where Bazel and Rattle come from", "takes Bazel from elsewhere than its releases"
        cases = {
            "no Rattle": ({"bazel": pins["bazel"]}, whole),
            "a digest that is empty": (pins | {"rattle": pins["rattle"] | {"sha256": ""}}, whole),
            "a list": ([], whole),
            "another place": (pins | {"bazel": elsewhere}, releases),
        }
        for name, (body, message) in cases.items():
            with self.subTest(name):
                played = Played(files={PINS: json.dumps(body)})
                self.assert_refused_before_anything_runs(played, f"rattle: {PINS} {message}")

    def test_the_list_of_what_decides_has_the_files_of_the_proof(self):
        name = proof_inputs.LIST
        cases = {
            "it leaves out a file": (LISTED[1:], f"leaves out {LISTED[0]}, which the proof reads"),
            "it leaves out the programs": ([it for it in LISTED if it != "rattle"], "leaves out rattle, which"),
            "it names a file that is not there": ([*LISTED, "z"], "names z, which the commit doesn't have"),
            "it has another order": (LISTED[::-1], "has to be in order, with each path once"),
            "it is no list": ({}, "is not a list of paths"),
            "it has nothing": ([], "is not a list of paths"),
        }
        for case, (body, message) in cases.items():
            with self.subTest(case):
                self.assert_refused_before_anything_runs(Played(files={name: json.dumps(body)}), f"{name} {message}")
        self.assert_refused_before_anything_runs(Played(files={name: None}), f"rattle: {name} is missing")

    def test_a_refusal_names_every_file_at_fault(self):
        lock, build = "rattle/MODULE.bazel.lock", "rattle/verify_verdict/BUILD.bazel"
        missing = dict.fromkeys((PINS, proof_inputs.WORKFLOW, CLAIM, lock))
        files = {**missing, PATCH: None, build: "", PROOFS: "", "rattle/a.sh": ""}
        played = Played(files=files, beside={"rattle/b.sh": ""})
        named = (*missing, build, PROOFS, "rattle/a.sh,", "?? rattle/b.sh", "rattle/weakened/ has no set")
        self.assert_refused_before_anything_runs(played, *(f"rattle: {name}" for name in named))

    def test_the_programs_of_this_repository_are_built_as_the_script_says(self):
        paths = [path for path in (ROOT / "rattle").rglob("*") if path.is_file()]
        names = {path.relative_to(ROOT).as_posix(): path for path in paths}
        # What a developer's Bazel left there.
        files = {name: path.read_bytes() for name, path in names.items() if not name.startswith("rattle/bazel-")}
        programs = {name.split("/")[1] for name in files if name.endswith("/src/main.rt")}
        self.assertEqual(programs, {path.stem for path in ROOT.glob("s*/decisions/*.tsv")})
        files |= {PINS: (ROOT / PINS).read_bytes()}
        for fact in (proof_inputs.builds, proof_inputs.toolchain, proof_inputs.modules, proof_inputs.claims):
            with self.subTest(fact.__name__):
                self.assertEqual([*fact(files)], [])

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

    def answer(self, step, **variables):
        command = ["bash", "-eo", "pipefail", "-c", step["run"]]
        environment = {**os.environ, "GITHUB_STEP_SUMMARY": os.devnull, **variables}
        return subprocess.run(command, capture_output=True, env=environment).returncode

    def test_each_pipeline_has_its_commit_proved_in_a_job_of_its_own(self):
        # The commit is that of the run. The run after a merge has the one before it, and names the merge.
        merge = {"with": {"merge": "${{ needs.contract.outputs.tested_sha }}"}}
        for workflow, named in {"pipeline": {}, "pipeline-post-merge": merge}.items():
            with self.subTest(workflow):
                jobs = self.jobs(workflow)
                condition = "!cancelled() && needs.contract.result == 'success'"
                proof = {
                    "needs": "contract",
                    "if": condition,
                    # What the called job asks for: a caller that gives less stops the whole run.
                    "permissions": {"contents": "read", "attestations": "read"},
                    "uses": f"./{proof_inputs.WORKFLOW}",
                    **named,
                }
                self.assertEqual(jobs["proof"], proof)
                # Nothing else of the run speaks of the proof, and no command of ci.json is given a token.
                self.assertNotIn("outputs", jobs["regression"])
                self.assertNotIn("github.token", str(jobs["regression"]))

    def test_a_verdict_asks_for_the_proof_of_its_commit(self):
        # `merge` first asks for the jobs that it needs, and the job that starts a run again knows it by that step.
        verdicts = (("pipeline", "merge", 1), ("pipeline", "tag", 0), ("pipeline-post-merge", "tag", 0))
        for workflow, name, place in verdicts:
            with self.subTest(workflow=workflow, job=name):
                job = self.jobs(workflow)[name]
                self.assertLessEqual({"contract", "proof"}, set(job["needs"]))
                step = job["steps"][place]
                self.assertEqual(set(step), {"name", "env", "run"})
                self.assertEqual(step["env"]["TESTED_SHA"], "${{ needs.contract.outputs.tested_sha }}")
                self.assertEqual(step["env"]["PROVED_SHA"], "${{ needs.proof.outputs.commit }}")
                self.assertEqual(self.answer(step, TESTED_SHA=COMMIT, PROVED_SHA=COMMIT), 0)
                for tested, proved in ((COMMIT, "b" * 40), (COMMIT, ""), ("", "")):
                    self.assertEqual(self.answer(step, TESTED_SHA=tested, PROVED_SHA=proved), 1, (tested, proved))

    def test_a_proof_that_did_not_succeed_stops_the_merge_and_the_tag(self):
        # The job names its commit before the proof: that name alone is no word on how the proof ended.
        step = self.jobs("pipeline")["merge"]["steps"][0]
        self.assertEqual(step["env"]["PROOF"], "${{ needs.proof.result }}")
        for result in ("success", "failure", "cancelled", "skipped", ""):
            with self.subTest(result):
                results = {**dict.fromkeys(step["env"], "success"), "PROOF": result}
                self.assertEqual(self.answer(step, **results), int(result != "success"))
        for workflow in ("pipeline", "pipeline-post-merge"):
            terms = " ".join(self.jobs(workflow)["tag"]["if"].split()).split(" && ")
            self.assertIn("needs.proof.result == 'success'", terms)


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

    def test_each_library_is_weakened_in_its_meaning_and_in_its_code_if_it_has_some(self):
        sources = {path.parts[-3]: path.read_text() for path in self.RATTLE.glob("*/src/lib.rt")}
        libraries = set(sources)
        code = [f"{name}/src/lib.rt" for name, text in sorted(sources.items()) if "fn " in text]
        self.assertEqual(self.refused("library-code"), code)
        meaning = {file.split("/")[0] for file in self.refused("library-meaning")}
        self.assertEqual(meaning, libraries)


if __name__ == "__main__":
    unittest.main()
