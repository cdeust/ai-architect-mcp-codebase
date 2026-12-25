"""What spares a proof: the signed record of a run of main that proved these very files, and nothing else (ADR-0062).

A record is kept when all that it says agrees with the certificate of the job that signed it, and with the files of the
commit. A script which believed another signer, another run, another attempt or other files fails a test here.
"""

import copy
import json
import re
import sys
import tempfile
import unittest
from functools import cache
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
from played_proof import (  # noqa: E402
    CI_TABLE,
    LISTED,
    REPOSITORY,
    RUN,
    SERVER_TABLE,
    SUMS_COPY,
    TABLES,
    TOKEN,
    WEAKENING,
    WORKFLOW,
    PlayedJob,
    digest_of,
    git,
    install_tools,
    start,
    write,
    write_repository,
)
import proof_inputs  # noqa: E402
import proof_record  # noqa: E402

SPARED = f"the run {RUN} of main has proved these very files"
HOME = f"https://github.com/{REPOSITORY}"
SIGNER = ("verificationResult", "signature", "certificate")
STATEMENT = ("verificationResult", "statement")
PREDICATE = (*STATEMENT, "predicate")
# The change of one word that would leave every proof out, if the commit under judgement were asked.
ALWAYS_DONE = TABLES[CI_TABLE].replace("proof\t0\tneeded", "proof\t0\tdone")
CODE = {"src/lib.rs": "mod decisions;"}


@cache
def of_main():
    """The record that a run of main signs once it proved the commit of these tests."""
    return PlayedJob().record


def changed(place, value, record=None):
    """That record with another value at this place, or without it."""
    record = copy.deepcopy(record or of_main())
    *above, last = place
    at = record
    for name in above:
        at = at[name]
    at.pop(last) if value is None else at.update({last: value})
    return record


def asked(played):
    return [call for call in played.calls if call.startswith("gh")]


class JobTests(unittest.TestCase):
    """What the job of the proof does with a record, and what a run of main signs."""

    def assert_spared(self, played):
        self.assertTrue(played.succeeded, played.stderr)
        self.assertIn(SPARED, played.stderr)
        self.assertEqual((len(played.calls), asked(played)), (1, played.calls))
        # The verdict gets its commit, and nobody a second record.
        self.assertEqual(played.outputs, {"commit": played.head, "attempt": "1", "proved": "false"})
        self.assertEqual((played.record, played.left), (None, []))

    def assert_made(self, played, questions=1, succeeds=True):
        """The proof was made, and the verdict got its commit, whatever came of the tables."""
        self.assertEqual(played.succeeded, succeeds, played.stderr)
        self.assertTrue(any(" build " in call for call in played.calls), played.calls)
        self.assertNotIn(SPARED, played.stderr)
        self.assertEqual("every program proved" in played.stdout, succeeds)
        self.assertEqual((played.outputs["commit"], played.outputs["proved"]), (played.head, str(succeeds).lower()))
        self.assertEqual((len(asked(played)), played.left), (questions, []), played.calls)

    def test_a_run_of_main_signs_what_it_proved(self):
        played = PlayedJob()
        self.assert_made(played)
        said = played.record["verificationResult"]["statement"]["predicate"]
        self.assertEqual(
            {name: value for name, value in said.items() if name != "manifest"},
            {"commit": played.head, "judge": played.head, "run": RUN, "attempt": 1, "job": "proof / proof"},
        )
        self.assertEqual(set(said["manifest"]["judging"]), set(proof_inputs.FILES))
        self.assertEqual(set(said["manifest"]["judged"]), {"rattle", *TABLES})
        self.assertEqual([*said["manifest"]["listed"]], LISTED)
        # What it is about has the digest that the proof said.
        about = played.record["verificationResult"]["statement"]["subject"]
        self.assertIn(f"the manifest of these files is sha256:{about}", played.stdout)

    def test_no_other_run_signs_and_no_failed_proof_is_signed(self):
        self.assertIsNone(PlayedJob(of_main=False).record)
        played = PlayedJob(PROOF="fails")
        self.assert_made(played, succeeds=False)
        self.assertIsNone(played.record)

    def test_what_is_signed_is_the_commit_of_the_run(self):
        # The job of the proof names its commit before it runs a program. One of another commit is not signed.
        given = WORKFLOW.replace("git -C judged rev-parse HEAD", "git -C judged rev-parse HEAD^")
        self.assertNotEqual(given, WORKFLOW)
        played = PlayedJob(workflow=given)
        self.assertIsNone(played.record)
        self.assertIn(f"and this run is of {played.head}", played.stderr)

    def test_what_a_run_of_main_proved_is_not_proved_again(self):
        self.assert_spared(PlayedJob(records=[of_main()]))
        with self.subTest("a pull request that changes none of the files"):
            for files in (CODE, {"docs/a.md": "a"}, {"benches/scores.tsv": "a"}):
                self.assert_spared(PlayedJob(files=files, records=[of_main()], of_main=False))
        with self.subTest("another record of the same files came first"):
            other = changed((*PREDICATE, "run"), 8)
            self.assert_spared(PlayedJob(records=[other, of_main()]))

    def test_a_commit_without_a_file_of_the_list_is_proved_again(self):
        # The proof refuses a list that names a file that is not there. What the file says is not its concern.
        asks = "scripts/ci_asks.py"
        main = {proof_inputs.LIST: json.dumps(sorted([*LISTED, asks])), asks: "asks"}
        record = PlayedJob(main=main).record
        self.assert_spared(PlayedJob(main=main, files={asks: "asks more"}, records=[record], of_main=False))
        played = PlayedJob(main=main, files={asks: None}, records=[record], of_main=False)
        self.assertIn("Prove the decisions", played.done)
        self.assertIn(f"{proof_inputs.LIST} names {asks}, which the commit doesn't have", played.stderr)
        self.assertFalse(played.succeeded)

    def test_a_proof_that_a_later_attempt_signed_counts(self):
        # The job that signs failed and was started again alone: the proof is that of the first attempt.
        record = PlayedJob(SIGNING_ATTEMPT="2").record
        self.assertEqual(record["verificationResult"]["statement"]["predicate"]["attempt"], 1)
        self.assert_spared(PlayedJob(records=[record]))
        # The proof was made by the second attempt, and says so.
        record = PlayedJob(SIGNING_ATTEMPT="2", GITHUB_RUN_ATTEMPT="2").record
        self.assertEqual(record["verificationResult"]["statement"]["predicate"]["attempt"], 2)
        self.assert_spared(PlayedJob(records=[record]))

    def test_a_commit_that_changes_what_judges_is_proved(self):
        # The way that the proof is called is one of these: its workflow. The record is not even looked for.
        for path in proof_inputs.FILES:
            with self.subTest(path):
                files = {path: (ROOT / path).read_text() + "\n"}
                if path == proof_inputs.PINS:
                    files = {path: None}
                played = PlayedJob(files=files, records=[of_main()], of_main=False)
                self.assertIn("the commit changes what would say so", played.stderr)
                self.assertIn("Prove the decisions", played.done)
                self.assertEqual(asked(played), [])
        with self.subTest("the table, so that it always says that a proof was made"):
            played = PlayedJob(files={CI_TABLE: ALWAYS_DONE}, of_main=False)
            self.assertIn(f"{CI_TABLE} is not what rattle/proof_record prints", played.stderr)
            self.assert_made(played, questions=0, succeeds=False)

    def test_main_that_proves_in_another_way_signs_another_record(self):
        main = {proof_inputs.WORKFLOW: WORKFLOW + "\n"}
        self.assert_made(PlayedJob(main=main, records=[of_main()]))
        self.assert_spared(PlayedJob(main=main, records=[PlayedJob(main=main).record]))

    def test_no_table_spares_a_proof_that_no_run_made(self):
        # Main itself holds the table that always says `done`.
        played = PlayedJob(main={CI_TABLE: ALWAYS_DONE})
        self.assertIn(f"{CI_TABLE} is not what rattle/proof_record prints", played.stderr)
        self.assert_made(played, succeeds=False)

    def test_main_alone_says_that_a_proof_was_made(self):
        question = "scripts/proof_record.py"
        with self.subTest("main does not hold the question yet"):
            files = {question: (ROOT / question).read_text()}
            played = PlayedJob(files=files, main={question: None}, records=[of_main()], of_main=False)
            self.assertIn("::notice::Main has no answer on this proof, so it is made.", played.stdout)
            self.assert_made(played, questions=0)
        with self.subTest("main moved, and judges by other files, while its own run began"):
            files = {question: (ROOT / question).read_text() + "\n"}
            self.assert_made(PlayedJob(files=files, records=[of_main()], main_at="HEAD^"), questions=0)

    def test_the_question_runs_from_main_and_outside_of_the_commit(self):
        question = "scripts/proof_record.py"
        text = (ROOT / question).read_text() + "\nprint('ran', __file__, file=sys.stderr)\n"
        played = PlayedJob(main={question: text}, records=lambda root: [of_main()], of_main=False)
        self.assertEqual(re.findall(r"(?m)^ran (.*)$", played.stderr), [f"{played.folder}/main/{question}"])

    def test_a_question_that_fails_spares_nothing(self):
        for text in ("raise SystemExit(1)", "raise SystemExit(0)", "import nothing", "raise KeyError"):
            with self.subTest(text):
                played = PlayedJob(main={"scripts/proof_record.py": text}, records=[of_main()], of_main=False)
                self.assert_made(played, questions=0)

    def test_the_commit_has_no_token_in_reach_and_no_word_in_what_the_job_gives(self):
        with self.subTest("the proof"):
            self.assertNotIn("token in reach", PlayedJob().calls)
        # The stand-in finds one that the step was given and then took from the environment of the script.
        given = "        run: bash judged/scripts/ci_rattle.sh\n"
        self.assertEqual(WORKFLOW.count(given), 1)
        token = "        env:\n          GH_TOKEN: ${{ github.token }}\n"
        dropped = token + given.replace("bash", "env -u GH_TOKEN bash")
        with self.subTest("a token that is only unset"):
            self.assertIn("token in reach", PlayedJob(workflow=WORKFLOW.replace(given, dropped)).calls)
        with self.subTest("a script that names another commit, another attempt and a run"):
            lies = "".join(f"echo '{line}' >> \"$GITHUB_OUTPUT\"\n" for line in ("commit=b", "attempt=9", "run=7"))
            played = PlayedJob(main={"scripts/ci_rattle.sh": lies})
            self.assertEqual(played.outputs, {"commit": played.head, "attempt": "1", "proved": "true"})

    def test_no_file_of_the_repository_stands_for_a_module_of_python(self):
        # Beside `python3 -` and `python3 -c` the working directory comes first, beside a program its own folder.
        names = ("functools", "hashlib", "json", "os", "pathlib", "re", "runpy", "subprocess", "tempfile", "typing")
        planted = [f"{folder}{name}.py" for folder in ("", "scripts/") for name in names]
        # An import takes a folder before the file of the same name.
        planted += [f"scripts/{name}/__init__.py" for name in ("ci_decisions", "proof_inputs")]
        planted = dict.fromkeys(planted, "raise SystemExit('planted')")
        for records in ([], [of_main()]):
            played = PlayedJob(files=planted, records=records)
            self.assertNotIn("planted", played.stderr)
            self.assert_spared(played) if records else self.assert_made(played)


class QuestionTests(unittest.TestCase):
    """Which records the question keeps, asked alone: of one commit, of the files of main, with what gh says."""

    @classmethod
    def setUpClass(cls):
        folder = tempfile.TemporaryDirectory()
        cls.addClassCleanup(folder.cleanup)
        cls.folder = Path(folder.name)
        write_repository(cls.folder / "judged", {})
        git(cls.folder, "clone", "--quiet", "judged", "main")
        install_tools(cls.folder)
        cls.other = PlayedJob(files={"rattle/complexity/proofs/Other.antt": "-- another"}).record

    def ask(self, records, gh):
        """What the question prints. gh leaves out what is not of this kind, this signer and these bytes, unless it is
        lenient: the script believes none that it gets."""
        (self.folder / "bodies/records.json").write_text(json.dumps(records))
        command = [sys.executable, "-I", "main/scripts/proof_record.py", "ask", "judged"]
        done = start(self.folder, command, self.folder, {"GH_TOKEN": TOKEN, "GITHUB_REPOSITORY": REPOSITORY, "GH": gh})
        self.assertEqual(done.returncode, 0, done.stderr)
        return done.stdout

    def test_the_record_of_main_is_kept(self):
        for gh in ("", "lenient"):
            self.assertEqual(self.ask([of_main()], gh), f"run={RUN}\n")
            self.assertEqual(self.ask([changed((*PREDICATE, "run"), 8), of_main()], gh), f"run={RUN}\n")

    def assert_passed_over(self, cases):
        for name, record in cases.items():
            for gh in ("", "lenient"):
                with self.subTest(name, gh=gh):
                    self.assertEqual(self.ask([record], gh), "")

    def test_no_other_signer_counts(self):
        name, invocation = (*SIGNER, "subjectAlternativeName"), (*SIGNER, "runInvocationURI")
        workflows = f"{HOME}/.github/workflows"
        fields = of_main()["verificationResult"]["signature"]["certificate"]
        self.assert_passed_over(
            {
                "a branch": changed(name, f"{workflows}/rattle-record.yml@refs/heads/a"),
                "another workflow of main": changed(name, f"{workflows}/pipeline.yml@refs/heads/main"),
                "a machine of somebody": changed((*SIGNER, "runnerEnvironment"), "self-hosted"),
                "another run": changed(invocation, f"{HOME}/actions/runs/8/attempts/1"),
                "a run of another repository": changed(
                    invocation, f"https://github.com/a/b/actions/runs/{RUN}/attempts/1"
                ),
                "no certificate": changed(SIGNER, None),
                **{f"a certificate without its {field}": changed((*SIGNER, field), None) for field in fields},
            }
        )

    def test_nothing_else_that_is_signed_counts(self):
        files = self.other["verificationResult"]["statement"]["predicate"]["manifest"]
        fields = ("manifest", "commit", "judge", "run", "attempt", "job")
        self.assertEqual({*of_main()["verificationResult"]["statement"]["predicate"]}, {*fields})
        self.assert_passed_over(
            {
                "another kind": changed((*STATEMENT, "predicateType"), "https://slsa.dev/provenance/v1"),
                "a record about other files": self.other,
                # gh finds it by the bytes that it is about, and it says something else.
                "one that says other files": changed((*PREDICATE, "manifest"), files),
                "another run": changed((*PREDICATE, "run"), RUN + 1),
                "an attempt after the one that signed": changed((*PREDICATE, "attempt"), 2),
                "an attempt before the first": changed((*PREDICATE, "attempt"), 0),
                "an attempt that is no number": changed((*PREDICATE, "attempt"), True),
                "another job": changed((*PREDICATE, "job"), "unit"),
                "another commit": changed((*PREDICATE, "commit"), "f" * 40),
                "another judge": changed((*PREDICATE, "judge"), "f" * 40),
                "a commit that is no digest": changed(
                    (*PREDICATE, "commit"), "main", changed((*SIGNER, "sourceRepositoryDigest"), "main")
                ),
                "nothing": changed(PREDICATE, None),
                "no statement": changed(STATEMENT, None),
                **{f"no {field}": changed((*PREDICATE, field), None) for field in fields},
            }
        )

    def test_an_answer_that_is_none_spares_nothing(self):
        self.assertEqual((self.ask([], ""), self.ask([], "lenient")), ("", ""))
        self.assertEqual((self.ask([of_main()], "text"), self.ask([of_main()], "failed")), ("", ""))
        for records in (of_main(), [None], ["text"], [[]], [{"verificationResult": "text"}]):
            with self.subTest(records):
                self.assertEqual(self.ask(records, "lenient"), "")


class ManifestTests(unittest.TestCase):
    """What a record is about: the files, as git holds them."""

    def test_each_input_changes_the_manifest_and_nothing_else_does(self):
        texts = {path: (ROOT / path).read_text() for path in proof_inputs.FILES if path != proof_inputs.PINS}
        inputs = {
            "a source": {"rattle/complexity/proofs/Lib.antt": f"{proof_inputs.PROOFS}-- another"},
            "its name": {"rattle/complexity/proofs/Other.antt": "-- another"},
            "a table of the server": {SERVER_TABLE: "another"},
            "a table of the CI": {CI_TABLE: TABLES[CI_TABLE] + "more"},
            "a weakened set": {"rattle/weakened/rule.patch": f"Also {WEAKENING}"},
            **{path: {path: text + "\n"} for path, text in texts.items()},
        }
        others = {"the server": CODE, "its loop": {SUMS_COPY: "another"}, "a page": {"docs/a.md": "a"}}
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            write_repository(root, {})
            pins = json.loads((root / proof_inputs.PINS).read_text())
            inputs["the pins"] = {proof_inputs.PINS: json.dumps(pins | {"more": 1})}
            first, digests = git(root, "rev-parse", "HEAD").strip(), {}
            before = digest_of(root)
            for name, files in (inputs | others).items():
                write(root, files)
                git(root, "add", "--all")
                git(root, "commit", "--quiet", "--message", name)
                digests[name] = digest_of(root)
                git(root, "reset", "--quiet", "--hard", first)
            (root / SERVER_TABLE).chmod(0o755)
            git(root, "commit", "--quiet", "--all", "--message", "A mode")
            digests["a mode"] = digest_of(root)
        self.assertEqual([digests.pop(name) for name in others], [before] * len(others))
        self.assertEqual(len({before, *digests.values()}), len(inputs) + 2)

    def test_the_files_of_this_repository_are_inputs(self):
        for path in proof_inputs.FILES:
            self.assertTrue((ROOT / path).is_file(), path)
        tables = [*ROOT.glob("src/decisions/*.tsv"), *ROOT.glob("scripts/decisions/*.tsv")]
        self.assertTrue(tables)
        self.assertTrue(all(proof_inputs.is_input(path.relative_to(ROOT).as_posix()) for path in tables))
        # What the script starts or reads from its own folder.
        script = (ROOT / "scripts/ci_rattle.sh").read_text()
        started = set(re.findall(r"\$here/([\w./-]+)", script))
        self.assertEqual(started, {"lib/pinned-fetch.sh", "proof_inputs.py", "ci_start.py", "ci_silence.py"})
        started |= set(re.findall(r"\$pinned_scripts/([\w.-]+)", (ROOT / "scripts/lib/pinned-fetch.sh").read_text()))
        # And what the program that asks for it loads (scripts/ci_silence.py).
        for name in ("ci_silence.py", "ci_github.py", "ci_no_answer.py"):
            loaded = re.findall(r"^from (ci_\w+) import", (ROOT / "scripts" / name).read_text(), re.MULTILINE)
            self.assertTrue(loaded, name)
            started |= {f"{it}.py" for it in loaded}
        self.assertLessEqual({f"scripts/{name}" for name in started}, set(proof_inputs.FILES))
        # What judges is all that these and the question read.
        for name in ("proof_record.py", "proof_inputs.py"):
            found = re.findall(r'"((?:ci|gh|proof)_\w+\.py)"', (ROOT / "scripts" / name).read_text())
            self.assertTrue(found)
            self.assertLessEqual({f"scripts/{it}" for it in (*found, name)}, set(proof_inputs.FILES))
        # The workflow that signs, the ones that it calls, and the table and the pins that the scripts read.
        signer = proof_record.SIGNER.partition("@")[0]
        called = set(re.findall(r"uses: \./(\S+)", (ROOT / signer).read_text()))
        self.assertEqual(called, {proof_inputs.WORKFLOW})
        self.assertLessEqual({signer, *called, CI_TABLE, proof_inputs.PINS}, set(proof_inputs.FILES))


if __name__ == "__main__":
    unittest.main()
