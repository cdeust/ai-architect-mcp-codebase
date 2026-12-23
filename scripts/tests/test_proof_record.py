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
    SERVER_TABLE,
    SUMS_COPY,
    TABLES,
    WEAKENING,
    WORKFLOW,
    PlayedJob,
    git,
    left_by,
    record_of,
    write,
    write_repository,
)
import proof_inputs  # noqa: E402
import proof_record  # noqa: E402

OTHER = {"mode": "100644", "type": "blob", "sha": "f" * 40}
SPARED = "the run 7 of main has proved these very files"
NAME = re.compile(r"rattle-proof-[0-9a-f]{64}")
# The change of one word that would leave every proof out, if the commit under judgement were asked.
ALWAYS_DONE = TABLES[CI_TABLE].replace("proof\t0\tneeded", "proof\t0\tdone")
# The question, for a pull request that brings it to main.
KEPT = {"scripts/proof_record.py": (ROOT / "scripts/proof_record.py").read_text()}
PULL = "pull_request"


def held(path, **changes):
    """The tree of a run whose commit held another file at this path."""
    return {path: {**OTHER, "path": path, **changes}}


def asked(played):
    return [call for call in played.calls if call.startswith("gh")]


class RecordTests(unittest.TestCase):
    def assert_spared(self, played, requests, run=7):
        self.assertTrue(played.succeeded, played.stderr)
        self.assertIn(f"the run {run} of main has proved these very files", played.stderr)
        self.assertEqual((len(played.calls), asked(played)), (requests, played.calls))
        # The verdict gets its commit, and nobody a second record.
        self.assertEqual((played.outputs, played.kept, played.left), ({"commit": played.head}, None, []))

    def assert_made(self, played, requests, succeeds=True):
        """The proof was made, and the verdict got its commit, whatever came of the tables."""
        self.assertEqual(played.succeeded, succeeds, played.stderr)
        self.assertTrue(any(" build " in call for call in played.calls), played.calls)
        self.assertNotIn(SPARED, played.stderr)
        self.assertEqual("every program proved" in played.stdout, succeeds)
        self.assertEqual((played.outputs, played.left), ({"commit": played.head}, []))
        self.assertEqual(len(asked(played)), requests, played.calls)

    def test_a_run_of_main_leaves_the_record_of_what_it_proved(self):
        played = PlayedJob(runs=[])
        self.assert_made(played, requests=1)
        self.assertRegex(played.kept, NAME)
        question = f"actions/artifacts?name={played.kept}&per_page=100&page=1"
        self.assertEqual(asked(played), [f"gh api repos/owner/server/{question}"])

    def test_no_other_run_leaves_one(self):
        # A run after a merge has the event `workflow_run`.
        for event in ("push", PULL, "workflow_run"):
            with self.subTest(event):
                played = PlayedJob(runs=[], event=event)
                self.assert_made(played, requests=1)
                self.assertIsNone(played.kept)

    def test_a_proof_that_fails_leaves_none(self):
        played = PlayedJob(runs=[], PROOF="fails")
        self.assert_made(played, requests=1, succeeds=False)
        self.assertIsNone(played.kept)

    def test_what_a_run_of_main_proved_is_not_proved_again(self):
        cases = {
            "the schedule of main left the record": [left_by(7)],
            "a branch and then main left it": [left_by(6, branch="a-branch"), left_by(7)],
            "the proof succeeded when it was started again": [
                left_by(7, jobs=[("proof", "failure", "skipped"), ("proof", "success", "success")])
            ],
            "the artifact has expired, and its run is there": [left_by(7, expired=True)],
            "main had another file beside the inputs": [left_by(7, tree=held("src/lib.rs"))],
            "main had a table of something else": [left_by(7, tree=held("benches/scores.tsv"))],
        }
        for name, runs in cases.items():
            with self.subTest(name):
                self.assert_spared(PlayedJob(runs=runs), requests=4)
        for event in ("push", PULL, "workflow_run"):
            with self.subTest(f"{event}, of a commit that changes none of them"):
                files = {"src/lib.rs": "mod decisions;"}
                self.assert_spared(PlayedJob(files=files, runs=[left_by(7)], event=event), requests=4)

    def test_the_record_of_main_is_found_behind_those_of_any_number_of_branches(self):
        runs = [*(left_by(number, branch="a-branch") for number in range(250)), left_by(700)]
        # Three pages of the list; the run, its jobs and its tree are asked for the one that may count.
        self.assert_spared(PlayedJob(runs=runs), requests=6, run=700)

    def test_a_tree_that_is_too_long_for_one_answer_is_read_folder_by_folder(self):
        # The whole and its first level; then .github, rattle, scripts and src, which can hold an input, and no other.
        beside = {"docs/page.md": "text", "benches/run/scores.tsv": "text"}
        self.assert_spared(PlayedJob(files=beside, runs=[left_by(7, deep=[""])]), requests=9)
        # The same of rattle/, with the five folders below it.
        self.assert_spared(PlayedJob(runs=[left_by(7, deep=["", "rattle/"])]), requests=15)
        # A list that is whole at each level is that of a commit that proved something else.
        another = left_by(7, deep=[""], tree=held("rattle/complexity/src/main.rt"))
        self.assert_made(PlayedJob(runs=[another]), requests=9)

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
            "the proof of that run failed": (3, [left_by(7, jobs=[("proof", "failure", "skipped")])]),
            "the Pipeline had it made": (3, [left_by(7, jobs=[("proof / proof", "success", "success")])]),
            "its proof has not ended": (3, [left_by(7, jobs=[("proof", None, None)])]),
            "that run found the record of another": (3, [left_by(7, jobs=[("proof", "success", "skipped")])]),
            "one attempt made the proof and failed, the next found it": (
                3,
                [left_by(7, jobs=[("proof", "failure", "success"), ("proof", "success", "skipped")])],
            ),
            "that run proved another program": (4, [left_by(7, tree=held("rattle/complexity/src/main.rt"))]),
            "it read a link where a table is": (4, [left_by(7, tree=held(SERVER_TABLE, mode="120000"))]),
            "it had another workflow of the proof": (4, [left_by(7, tree=held(proof_record.WORKFLOW))]),
            "it had one file more": (4, [left_by(7, tree=held("rattle/gamma", mode="160000", type="commit"))]),
            "it had one file less": (4, [left_by(7, tree={SERVER_TABLE: None})]),
            "GitHub gives a part of its tree, and a part of one folder": (5, [left_by(7, deep=[""], wide=[""])]),
            "GitHub does not know the run": (2, [left_by(7, known=False)]),
            "GitHub does not answer": (1, None),
        }
        for name, (requests, runs) in cases.items():
            with self.subTest(name):
                played = PlayedJob(runs=runs)
                self.assert_made(played, requests)
                self.assertRegex(played.kept, NAME)

    def test_a_commit_that_changes_what_judges_is_proved(self):
        # The run that is offered proved these very files. It is not looked at.
        for path in proof_record.JUDGING:
            with self.subTest(path):
                files = {path: (ROOT / path).read_text() + "\n"}
                if path == "scripts/rattle-tools.json":
                    files = {path: None}
                played = PlayedJob(files=files, runs=[left_by(7)], event=PULL)
                self.assertIn("the commit changes what would say so", played.stderr)
                self.assertIn("Prove the decisions", played.done)
                self.assertEqual(asked(played), [])
        with self.subTest("the table, so that it always says that a proof was made"):
            played = PlayedJob(files={CI_TABLE: ALWAYS_DONE}, runs=[], event=PULL)
            self.assertIn(f"{CI_TABLE} is not what rattle/proof_record prints", played.stderr)
            self.assert_made(played, requests=0, succeeds=False)

    def test_no_table_spares_a_proof_that_no_run_made(self):
        # Main itself holds the table that always says `done`.
        for runs in ([], [left_by(7, branch="a-branch")]):
            played = PlayedJob(main={CI_TABLE: ALWAYS_DONE}, runs=runs)
            self.assertIn(f"{CI_TABLE} is not what rattle/proof_record prints", played.stderr)
            self.assert_made(played, requests=1, succeeds=False)

    def test_main_alone_says_that_a_proof_was_made(self):
        with self.subTest("main does not hold the question yet"):
            played = PlayedJob(files=KEPT, main=dict.fromkeys(KEPT), runs=[left_by(7)], event=PULL)
            self.assertIn("::notice::Main has no answer on this proof, so it is made.", played.stdout)
            self.assert_made(played, requests=0)
        with self.subTest("main moved, and judges by other files, while its own run began"):
            others = {"scripts/gh_rest.py": (ROOT / "scripts/gh_rest.py").read_text() + "\n"}
            played = PlayedJob(files=others, runs=[left_by(7)], main_at="HEAD^")
            self.assert_made(played, requests=0)
            self.assertIsNone(played.kept)

    def test_the_question_runs_from_main_and_outside_of_the_commit(self):
        text = (ROOT / "scripts/gh_rest.py").read_text() + "\nimport sys\nprint('ran', __file__, file=sys.stderr)\n"
        played = PlayedJob(main={"scripts/gh_rest.py": text}, runs=[left_by(7)], event=PULL)
        self.assert_spared(played, requests=4)
        self.assertEqual(re.findall(r"(?m)^ran (.*)$", played.stderr), [f"{played.folder}/main/scripts/gh_rest.py"])

    def test_a_question_that_fails_spares_nothing(self):
        for text in ("raise SystemExit(1)", "raise SystemExit(0)", "import nothing", "raise KeyError"):
            with self.subTest(text):
                played = PlayedJob(main={"scripts/gh_rest.py": text}, runs=[left_by(7)])
                self.assert_made(played, requests=0)

    def test_the_commit_has_no_token_in_reach_and_no_word_in_what_the_job_gives(self):
        with self.subTest("the proof"):
            played = PlayedJob(runs=[])
            self.assert_made(played, requests=1)
            self.assertNotIn("token in reach", played.calls)
        # The stand-in finds one that the step was given and then took from the environment of the script.
        given = "        run: bash judged/scripts/ci_rattle.sh\n"
        self.assertEqual(WORKFLOW.count(given), 1)
        dropped = "        env:\n          GH_TOKEN: ${{ github.token }}\n" + given.replace(
            "bash", "env -u GH_TOKEN bash"
        )
        with self.subTest("a token that is only unset"):
            played = PlayedJob(runs=[], workflow=WORKFLOW.replace(given, dropped))
            self.assertIn("token in reach", played.calls)
        with self.subTest("a script that names another commit, another record and a run"):
            lies = "".join(f"echo '{line}' >> \"$GITHUB_OUTPUT\"\n" for line in ("commit=b", "record=b", "run=7"))
            played = PlayedJob(main={"scripts/ci_rattle.sh": lies}, runs=[])
            self.assertTrue(played.succeeded)
            self.assertEqual(played.outputs, {"commit": played.head})
            self.assertRegex(played.kept, NAME)

    def test_no_file_of_the_repository_stands_for_a_module_of_python(self):
        # Beside `python3 -` and `python3 -c` the working directory comes first, beside a program its own folder.
        names = ("functools", "hashlib", "json", "os", "pathlib", "re", "subprocess", "typing")
        planted = [f"{folder}{name}.py" for folder in ("", "scripts/") for name in names]
        # An import takes a folder before the file of the same name.
        planted += [f"scripts/{name}/__init__.py" for name in ("ci_decisions", "gh_rest", "proof_inputs")]
        planted = dict.fromkeys(planted, "raise SystemExit('planted')")
        for runs in ([], [left_by(7)]):
            with self.subTest(runs):
                played = PlayedJob(files=planted, runs=runs)
                self.assertNotIn("planted", played.stderr)
                self.assert_spared(played, requests=4) if runs else self.assert_made(played, requests=1)


class NameTests(unittest.TestCase):
    """The name of a record is that of the files, as git holds them."""

    def test_each_input_changes_the_name_and_nothing_else_does(self):
        inputs = {
            "a source": {"rattle/complexity/proofs/Lib.antt": f"{proof_inputs.PROOFS}-- another"},
            "its name": {"rattle/complexity/proofs/Other.antt": "-- another"},
            "a table of the server": {SERVER_TABLE: "another"},
            "a table of the CI": {CI_TABLE: TABLES[CI_TABLE] + "more"},
            "a weakened set": {"rattle/weakened/rule.patch": f"Also {WEAKENING}"},
            **{path: {path: (ROOT / path).read_text() + "\n"} for path in proof_inputs.FILES},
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
        for path in proof_inputs.FILES:
            self.assertTrue((ROOT / path).is_file(), path)
        tables = [*ROOT.glob("src/decisions/*.tsv"), *ROOT.glob("scripts/decisions/*.tsv")]
        self.assertTrue(tables)
        self.assertTrue(all(proof_inputs.is_input(path.relative_to(ROOT).as_posix()) for path in tables))
        # What the script starts or reads from its own folder.
        script = (ROOT / "scripts/ci_rattle.sh").read_text()
        started = set(re.findall(r"\$here/([\w./-]+)", script))
        self.assertEqual(started, {"lib/pinned-fetch.sh", "proof_inputs.py"})
        self.assertLessEqual({f"scripts/{name}" for name in started}, set(proof_inputs.FILES))
        # What judges is all that these and the question read, and an input.
        read = re.compile(r'"((?:ci|gh|proof)_\w+\.py)"')
        for name in ("proof_record.py", "proof_inputs.py"):
            found = read.findall((ROOT / "scripts" / name).read_text())
            self.assertLessEqual({f"scripts/{it}" for it in (*found, name)}, set(proof_record.JUDGING))
        self.assertTrue(all(map(proof_inputs.is_input, proof_record.JUDGING)))


class WorkflowTests(unittest.TestCase):
    """The one job whose success is that of the proof."""

    ASK = """\
echo "commit=$(git -C judged rev-parse HEAD)" >> "$GITHUB_OUTPUT"
python3 -I main/scripts/proof_record.py judged >> "$GITHUB_OUTPUT" ||
  echo "::notice::Main has no answer on this proof, so it is made."
"""
    PROVED = "github.event_name == 'schedule' && steps.proof.outcome == 'success'"

    def rules_broken(self, workflow):
        # `on` is a boolean in YAML 1.1.
        events, jobs = workflow[True], workflow["jobs"]
        job = jobs.get("proof", {})
        steps = job.get("steps", [])
        judged, main, record, proof, keeps = steps if len(steps) == 5 else [{"with": {}}] * 5
        checkout = {"persist-credentials": False}
        spoken = json.dumps({"jobs": job.get("outputs"), "keeps": keeps})
        rules = {
            "its events are the schedule and a call": list(events) == [proof_record.EVENT, "workflow_call"],
            "it has one job": list(jobs) == ["proof"] and job.get("name") == proof_record.JOB and "if" not in job,
            "it has five steps": len(steps) == 5,
            "nothing lets a failure pass": "continue-on-error" not in json.dumps(job),
            "it judges the commit that it is given, or that of its run": judged["with"]
            == {"ref": "${{ inputs.commit || github.sha }}", "path": "judged", **checkout},
            "it asks the files of main": main["with"]
            == {"ref": "refs/heads/main", "path": "main", "sparse-checkout": "scripts", **checkout},
            "it reads and does not write": (workflow["permissions"], job.get("permissions"))
            == ({}, {"contents": "read", "actions": "read"}),
            "one step has the token": [
                step for step in (workflow, job, *steps) if "token" in json.dumps(step.get("env")).lower()
            ]
            == [record],
            "that step starts no file of the commit": record.get("run") == self.ASK and "if" not in record,
            "a proof is left out only for a run of main": proof.get("if") == "steps.record.outputs.run == ''",
            "it runs the proof and nothing else": proof.get("run") == "bash judged/scripts/ci_rattle.sh",
            "the proof is given nothing": set(proof) == {"name", "id", "if", "run"},
            "all that it gives was written before the proof": set(re.findall(r"steps\.(\w+)\.outputs", spoken))
            == {"record"}
            and events["workflow_call"]["outputs"]["commit"]["value"] == "${{ jobs.proof.outputs.commit }}",
            "it keeps the record of main alone, once it proved": keeps.get("name") == proof_record.KEEPS
            and keeps.get("if") == f"{self.PROVED} && steps.record.outputs.record != ''",
            "it waits for no other run than those of main": job.get("concurrency")
            == {"group": "rattle-proof-${{ github.event_name == 'schedule' && 'main' || github.run_id }}"},
        }
        return [rule for rule, holds in rules.items() if not holds]

    def test_the_workflow_of_the_proof_follows_its_rules(self):
        self.assertEqual(self.rules_broken(yaml.safe_load(WORKFLOW)), [])
        run = "        run: bash judged/scripts/ci_rattle.sh\n"
        token = "        env:\n          GH_TOKEN: ${{ github.token }}\n"
        copies = {
            "its events are the schedule and a call": [("  workflow_call:\n", "  push:\n  workflow_call:\n")],
            "it has one job": [
                ("    name: proof\n", "    name: another\n"),
                ("    name: proof\n", "    name: proof\n    if: false\n"),
            ],
            "nothing lets a failure pass": [("    name: proof\n", "    name: proof\n    continue-on-error: true\n")],
            "it judges the commit that it is given, or that of its run": [
                ("${{ inputs.commit || github.sha }}", "${{ github.sha }}")
            ],
            "it asks the files of main": [("ref: refs/heads/main", "ref: ${{ github.head_ref }}")],
            "it reads and does not write": [("      actions: read\n", "      actions: write\n")],
            "one step has the token": [
                (run, token + run),
                ("    steps:\n", "    env:\n      GH_TOKEN: ${{ github.token }}\n    steps:\n"),
                ("permissions: {}\n", "permissions: {}\nenv:\n  GH_TOKEN: ${{ secrets.GITHUB_TOKEN }}\n"),
            ],
            "that step starts no file of the commit": [
                ("python3 -I main/scripts", "python3 -I judged/scripts"),
                ("python3 -I main", "python3 main"),
            ],
            "a proof is left out only for a run of main": [("steps.record.outputs.run == ''", "github.actor != ''")],
            "it runs the proof and nothing else": [(run, run.replace("bash", "echo"))],
            "the proof is given nothing": [(run, "        shell: sh\n" + run)],
            "all that it gives was written before the proof": [
                ("commit: ${{ steps.record.outputs.commit }}", "commit: ${{ steps.proof.outputs.commit }}"),
                ("name: ${{ steps.record.outputs.record }}", "name: ${{ steps.proof.outputs.record }}"),
            ],
            "it keeps the record of main alone, once it proved": [
                ("github.event_name == 'schedule' && steps", "steps"),
                ("steps.proof.outcome == 'success' && ", ""),
                ("name: Keep the record", "name: Keep a record"),
            ],
            "it waits for no other run than those of main": [("|| github.run_id }}", "|| 'main' }}")],
        }
        # A token that is given to the proof breaks the rule of the proof as well.
        also = {token + run: ["the proof is given nothing"]}
        for rule, changes in copies.items():
            for old, new in changes:
                with self.subTest(rule, change=new):
                    self.assertEqual(WORKFLOW.count(old), 1)
                    broken = self.rules_broken(yaml.safe_load(WORKFLOW.replace(old, new)))
                    self.assertEqual(broken, [rule, *also.get(new, [])])
        with self.subTest("a step more"):
            more = WORKFLOW.replace("    steps:\n", "    steps:\n      - run: bash judged/scripts/other.sh\n")
            self.assertIn("it has five steps", self.rules_broken(yaml.safe_load(more)))

    def test_no_other_workflow_leaves_a_record(self):
        for path in (ROOT / ".github/workflows").glob("*.yml"):
            with self.subTest(path.name):
                self.assertEqual("outputs.record" in path.read_text(), path.name == "rattle-proof.yml")


if __name__ == "__main__":
    unittest.main()
