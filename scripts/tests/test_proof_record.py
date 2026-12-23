"""What spares a proof: the record of a run of main that proved these very files, and nothing else (ADR-0062).

Any run can leave an artifact of any name. A script which believed the name, a red run, another workflow or another
commit fails a test here.
"""

import json
import re
import sys
import tempfile
import unittest
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
from played_proof import (  # noqa: E402
    CI_TABLE,
    ON_GITHUB,
    SERVER_TABLE,
    SUMS,
    SUMS_COPY,
    TABLES,
    WEAKENING,
    Played,
    git,
    left_by,
    record_of,
    write,
    write_repository,
)
import proof_record  # noqa: E402

OTHER = {"mode": "100644", "type": "blob", "sha": "f" * 40}
SPARED = "a run of main has proved these very files"


def held(path, **changes):
    """The tree of a run whose commit held another file at this path."""
    return {path: {**OTHER, "path": path, **changes}}


class RecordTests(unittest.TestCase):
    def assert_spared(self, played, requests):
        self.assertEqual(played.result.returncode, 0, played.result.stderr)
        self.assertIn(SPARED, played.result.stdout)
        self.assertTrue(all(call.startswith("gh") for call in played.calls), played.calls)
        self.assertEqual(len(played.calls), requests, played.calls)
        # The verdict gets its commit, and nobody a second record.
        self.assertEqual((played.output, played.left), (f"commit={played.head}\n", []))

    def test_a_run_names_the_record_of_what_it_proved(self):
        played = Played(runs=[], **ON_GITHUB)
        self.assertEqual(played.result.returncode, 0, played.result.stderr)
        said = re.fullmatch(r"record=(rattle-proof-[0-9a-f]{64})\ncommit=([0-9a-f]{40})\n", played.output)
        self.assertIsNotNone(said, played.output)
        self.assertEqual(said[2], played.head)
        asked = [call for call in played.calls if call.startswith("gh")]
        self.assertEqual(asked, [f"gh api repos/owner/server/actions/artifacts?name={said[1]}&per_page=100&page=1"])

    def test_what_a_run_of_main_proved_is_not_proved_again(self):
        cases = {
            "the schedule of main left the record": [left_by(7)],
            "a branch and then main left it": [left_by(6, branch="a-branch"), left_by(7)],
            "the proof succeeded when it was started again": [
                left_by(7, jobs=[("proof", "failure"), ("proof", "success")])
            ],
            "the artifact has expired, and its run is there": [left_by(7, expired=True)],
            "main had another file beside the inputs": [left_by(7, tree=held("src/lib.rs"))],
            "main had a table of something else": [left_by(7, tree=held("benches/scores.tsv"))],
        }
        for name, runs in cases.items():
            with self.subTest(name):
                self.assert_spared(Played(runs=runs, **ON_GITHUB), requests=4)

    def test_the_record_of_main_is_found_behind_those_of_any_number_of_branches(self):
        runs = [*(left_by(number, branch="a-branch") for number in range(250)), left_by(700)]
        # Three pages of the list; the run, its jobs and its tree are asked for the one that may count.
        self.assert_spared(Played(runs=runs, **ON_GITHUB), requests=6)

    def test_no_other_record_counts(self):
        # The requests: the list, then the run, then its jobs, then its tree. None is made once the answer is known.
        cases = {
            "there is none": (1, []),
            "a branch left it": (1, [left_by(7, branch="a-branch")]),
            "the main of a fork left it": (1, [left_by(7, repository=2)]),
            "a pull request from main left it": (2, [left_by(7, event="pull_request")]),
            "the run after a merge left it": (2, [left_by(7, event="workflow_run")]),
            "a push left it": (2, [left_by(7, event="push")]),
            "another schedule of main left it": (2, [left_by(7, path=".github/workflows/fuzz.yml")]),
            "the proof of that run failed": (3, [left_by(7, jobs=[("proof", "failure")])]),
            "it has no job of the proof": (3, [left_by(7, jobs=[("fuzz / proof", "success"), ("lint", "success")])]),
            "its proof has not ended": (3, [left_by(7, jobs=[("proof", None)])]),
            "that run proved another program": (4, [left_by(7, tree=held("rattle/alpha/src/main.rt"))]),
            "it read a link where a table is": (4, [left_by(7, tree=held(SERVER_TABLE, mode="120000"))]),
            "it had another workflow of the proof": (4, [left_by(7, tree=held(proof_record.WORKFLOW))]),
            "it had one file more": (4, [left_by(7, tree=held("rattle/gamma", mode="160000", type="commit"))]),
            "it had one file less": (4, [left_by(7, tree={SERVER_TABLE: None})]),
            "GitHub gives a part of its tree": (4, [left_by(7, truncated=True)]),
            "GitHub does not know the run": (2, [left_by(7, known=False)]),
            "GitHub does not answer": (1, None),
        }
        for name, (requests, runs) in cases.items():
            with self.subTest(name):
                played = Played(runs=runs, **ON_GITHUB)
                self.assertEqual(played.result.returncode, 0, played.result.stderr)
                self.assertIn("every program proved", played.result.stdout)
                self.assertRegex(played.output, r"^record=rattle-proof-\w+\ncommit=\w+\n$")
                self.assertEqual(len([call for call in played.calls if call.startswith("gh")]), requests)

    def test_no_record_speaks_for_a_loop_that_differs(self):
        played = Played(files={SUMS_COPY: "another"}, runs=[left_by(7)], **ON_GITHUB)
        self.assertEqual(played.result.returncode, 1, played.result.stderr)
        self.assertIn(f"{SUMS_COPY} is not the text of {SUMS}", played.result.stderr)

    def test_no_file_of_the_repository_stands_for_a_module_of_python(self):
        # Beside `python3 -` and `python3 -c` the working directory comes first, beside a program its own folder.
        names = ("functools", "hashlib", "json", "os", "pathlib", "re", "subprocess", "typing")
        planted = [f"{folder}{name}.py" for folder in ("", "scripts/") for name in names]
        # An import takes a folder before the file of the same name.
        planted += ["scripts/ci_decisions/__init__.py", "scripts/gh_rest/__init__.py"]
        planted = dict.fromkeys(planted, "raise SystemExit('planted')")
        for said, runs in (("every program proved", []), (SPARED, [left_by(7)])):
            with self.subTest(said):
                played = Played(files=planted, runs=runs, **ON_GITHUB)
                self.assertEqual(played.result.returncode, 0, played.result.stderr)
                self.assertIn(said, played.result.stdout)
                self.assertNotIn("planted", played.result.stderr)


class NameTests(unittest.TestCase):
    """The name of a record is that of the files, as git holds them."""

    def test_each_input_changes_the_name_and_nothing_else_does(self):
        inputs = {
            "a source": {"rattle/alpha/proofs/Lib.antt": "-- another"},
            "its name": {"rattle/alpha/proofs/Other.antt": "-- another"},
            "a table of the server": {SERVER_TABLE: "another"},
            "a table of the CI": {CI_TABLE: TABLES[CI_TABLE] + "more"},
            "a weakened set": {"rattle/weakened/rule.patch": f"Also {WEAKENING}"},
            **{path: {path: (ROOT / path).read_text() + "\n"} for path in proof_record.FILES},
        }
        others = {"the server": {"src/lib.rs": "mod decisions;"}, "its loop": {SUMS_COPY: "another"}}
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            write_repository(root, {})
            first, names = git(root, "rev-parse", "HEAD").strip(), {}
            before = record_of(root)
            for name, files in (inputs | others).items():
                write(root, files)
                git(root, "add", "--all")
                git(root, "commit", "--quiet", "--message", name)
                names[name] = record_of(root)
                git(root, "reset", "--quiet", "--hard", first)
            (root / SERVER_TABLE).chmod(0o755)
            git(root, "commit", "--quiet", "--all", "--message", "A mode")
            names["a mode"] = record_of(root)
        self.assertEqual([names.pop(name) for name in others], [before] * len(others))
        self.assertEqual(len({before, *names.values()}), len(inputs) + 2)

    def test_the_files_of_this_repository_are_inputs(self):
        for path in proof_record.FILES:
            self.assertTrue((ROOT / path).is_file(), path)
        tables = [*ROOT.glob("src/decisions/*.tsv"), *ROOT.glob("scripts/decisions/*.tsv")]
        self.assertTrue(tables)
        self.assertTrue(all(proof_record.is_input(path.relative_to(ROOT).as_posix()) for path in tables))
        # What the script starts or reads from its own folder, save the check of the server's copies: it runs each time.
        started = set(re.findall(r"\$here/([\w./-]+)", (ROOT / "scripts/ci_rattle.sh").read_text()))
        started -= {"proved_sources.py"}
        self.assertLessEqual({f"scripts/{name}" for name in started}, set(proof_record.FILES))
        read = re.findall(r'HERE / "([\w./-]+)"', (ROOT / "scripts/proof_record.py").read_text())
        self.assertEqual({f"scripts/{name}" for name in read}, {"scripts/ci_decisions.py", "scripts/gh_rest.py"})
        self.assertLessEqual({f"scripts/{name}" for name in read}, set(proof_record.FILES))


class WorkflowTests(unittest.TestCase):
    """The one job whose success is that of the proof."""

    def rules_broken(self, workflow):
        broken = []
        job = workflow["jobs"].get("proof", {})
        steps = job.get("steps", [])
        runs = [step["run"] for step in steps if "run" in step]
        # `on` is a boolean in YAML 1.1.
        expected = {
            "its one event is the schedule": list(workflow[True]) == [proof_record.EVENT],
            "it has one job": list(workflow["jobs"]) == ["proof"] and job.get("name") == proof_record.JOB,
            "it runs the proof and nothing else": runs == ["bash scripts/ci_rattle.sh"] and len(steps) == 3,
            "nothing lets a failure pass": "continue-on-error" not in json.dumps(job),
            "the proof has no condition": "if" not in job and all("if" not in step for step in steps[:2]),
            "it takes the commit of the run": steps[0].get("with") == {"persist-credentials": False},
            "it reads and does not write": (workflow["permissions"], job.get("permissions"))
            == ({}, {"contents": "read", "actions": "read"}),
            "it keeps the record that was named": steps[-1].get("if") == "steps.proof.outputs.record != ''"
            and steps[-1]["with"]["name"] == "${{ steps.proof.outputs.record }}",
        }
        broken += [rule for rule, holds in expected.items() if not holds]
        return broken

    def test_the_workflow_of_the_proof_follows_its_rules(self):
        text = (ROOT / proof_record.WORKFLOW).read_text()
        self.assertEqual(self.rules_broken(yaml.safe_load(text)), [])
        run = "        run: bash scripts/ci_rattle.sh\n"
        copies = {
            "its one event is the schedule": ("on:\n", "on:\n  push:\n"),
            "it has one job": ("    name: proof\n", "    name: another\n"),
            "it runs the proof and nothing else": (run, run.replace("bash", "echo")),
            "nothing lets a failure pass": (run, run + "        continue-on-error: true\n"),
            "the proof has no condition": (run, run + "        if: github.actor != ''\n"),
            "it takes the commit of the run": ("persist-credentials: false", "ref: another"),
            "it reads and does not write": ("      actions: read\n", "      actions: write\n"),
            "it keeps the record that was named": ("steps.proof.outputs.record }}", "steps.proof.outputs.commit }}"),
        }
        for rule, (old, new) in copies.items():
            with self.subTest(rule):
                self.assertEqual(text.count(old), 1)
                self.assertEqual(self.rules_broken(yaml.safe_load(text.replace(old, new))), [rule])

    def test_no_other_workflow_leaves_a_record(self):
        for path in (ROOT / ".github/workflows").glob("*.yml"):
            with self.subTest(path.name):
                self.assertEqual("outputs.record" in path.read_text(), path.name == "rattle-proof.yml")


if __name__ == "__main__":
    unittest.main()
