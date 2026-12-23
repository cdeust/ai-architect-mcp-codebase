"""scripts/ci_rattle.sh with Bazel, Rattle, git, curl and GitHub replaced (ADR-0059, ADR-0062).

The real proof takes minutes and runs in the `regression` stage. Here a stand-in
for Bazel plays each answer the script must act on, so that a script which
ignores a failed proof, a table that differs, a checker that accepts a weakened
program or a record that a pull request left fails a test. Nothing is fetched.
"""

import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest

import yaml

ROOT = Path(__file__).resolve().parents[2]
SCRIPTS = ROOT / "scripts"
COMMIT = "a" * 40
# Two programs: the server reads the table of one, and the script that of the other, when it looks for an earlier proof.
PROGRAMS = ("alpha", "main_evidence")
SERVER_TABLE, CI_TABLE = "src/decisions/alpha.tsv", "scripts/decisions/main_evidence.tsv"
TABLES = {SERVER_TABLE: "the table", CI_TABLE: (SCRIPTS / "decisions/main_evidence.tsv").read_text()}
# The files of scripts/proved_sources.py: what is proved, and the copy that the server compiles.
LOOP, LOOP_COPY = "rattle/row_rules/src/lib.rt", "src/decisions/rows.rs"
SUMS, SUMS_COPY = "rattle/complexity/src/measures.rt", "src/decisions/complexity/measures.rs"

# Bazel's three answers: the build of the workspace, the build of the weakened
# one, and the shutdown. PROOF and WEAKENED choose how each build ends.
BAZEL = """#!/usr/bin/env bash
printf 'bazel %s\\n' "$*" >> "$TOOL_LOG"
case " $* " in *" shutdown "*) exit 0 ;; esac
if [ ! -x ../build/rattle-upstream/rattle/build/rattle ]; then echo "no compiler" >&2; exit 7; fi
refuse() {
  for name; do
    echo "Checking the theorem of //$name:$name failed: (Exit 1)"
    echo "  --> $name/${AT:-src/main.rt}:1:1"
  done >&2
  exit 1
}
if grep -q wrong */src/main.rt; then
  case "${WEAKENED:-refused}" in
    refused) refuse alpha main_evidence ;;
    partly) refuse alpha ;;
    accepted) exit 0 ;;
    crashes) echo "error: no space left on device" >&2; exit 1 ;;
  esac
fi
if [ "${PROOF:-holds}" = fails ]; then refuse alpha; fi
for name in alpha main_evidence; do
  mkdir -p "bazel-bin/$name"
  cp "$BODIES/$name.tsv" "bazel-bin/$name.tsv"
  if [ "$name" = alpha ] && [ -n "${PRINTS:-}" ]; then echo "$PRINTS" > "bazel-bin/$name.tsv"; fi
  printf '#!/bin/sh\\ncat bazel-bin/%s.tsv\\n' "$name" > "bazel-bin/$name/$name"
  chmod +x "bazel-bin/$name/$name"
done
"""

WEAKENING = """Every program is wrong.

Refused: alpha/src/main.rt
Refused: main_evidence/src/main.rt

--- a/alpha/src/main.rt
+++ b/alpha/src/main.rt
@@ -1 +1 @@
-right
+wrong
--- a/main_evidence/src/main.rt
+++ b/main_evidence/src/main.rt
@@ -1 +1 @@
-right
+wrong
"""

GIT = """#!/usr/bin/env bash
printf 'git %s\\n' "$*" >> "$TOOL_LOG"
if [ "$1" = init ]; then mkdir -p "${@: -1}"; fi
"""

CURL = """#!/usr/bin/env bash
for last; do :; done
while [ "$#" -gt 0 ]; do [ "$1" = --output ] && out="$2"; shift; done
if [ -n "${BODY:-}" ]; then echo "$BODY" > "$out"; else cp "$BODIES/${last##*/}" "$out"; fi
"""

UNAME = """#!/usr/bin/env bash
case "$1" in -s) echo "${SYSTEM:-Linux}" ;; -m) echo "${MACHINE:-x86_64}" ;; esac
"""

# GitHub's answers are files, a page of the list for each.
GH = """#!/usr/bin/env bash
printf 'gh %s\\n' "$*" >> "$TOOL_LOG"
[ "$1 $#" = "api 2" ] || exit 9
case "$2" in
  repos/owner/server/actions/artifacts\\?name=*) body="artifacts-${2##*=}" ;;
  repos/owner/server/actions/runs/*) body="run-${2##*/}" ;;
esac
exec cat "$BODIES/$body.json"
"""

ZSTD = """#!/usr/bin/env bash
while [ "$#" -gt 0 ]; do [ "$1" = -o ] && out="$2"; shift; done
echo compiler > "$out"
"""


def sha(body):
    return hashlib.sha256(body.encode()).hexdigest()


def write_repository(root):
    """The files of the repository that the script reads, with two programs."""
    reads = ("proof_record.py", "tested_binary.py", "ci_decisions.py")
    for script in (*reads, "ci_rattle.sh", "lib/pinned-fetch.sh", "proved_sources.py"):
        (root / "scripts" / script).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy(SCRIPTS / script, root / "scripts" / script)
    pins = {
        "bazel": {"url": "https://example.test/bazel", "sha256": sha(BAZEL)},
        "rattle": {
            "source": "https://example.test/rattle.git",
            "commit": COMMIT,
            "url": "https://example.test/rattle.zst",
            "sha256": sha("packed"),
        },
    }
    files = {"scripts/rattle-tools.json": json.dumps(pins), "rattle/weakened/rule.patch": WEAKENING}
    files |= dict.fromkeys((LOOP, LOOP_COPY, SUMS, SUMS_COPY), "a loop\n")
    files |= TABLES
    for name in PROGRAMS:
        files[f"rattle/{name}/src/main.rt"] = "right\n"
    for name, body in files.items():
        (root / name).parent.mkdir(parents=True, exist_ok=True)
        (root / name).write_text(body)


class Played:
    """What one run of the script did."""

    def __init__(self, files=None, artifacts=None, runs=None, **environment):
        """`files` changes the repository, a None there removes a file."""
        with tempfile.TemporaryDirectory() as directory:
            folder = Path(directory)
            root = folder / "repository"
            write_repository(root)
            for name, body in (files or {}).items():
                (root / name).unlink(missing_ok=True)
                if body is not None:
                    (root / name).parent.mkdir(parents=True, exist_ok=True)
                    (root / name).write_text(body)
            sources = {path: path.read_text() for path in root.rglob("*") if path.is_file()}
            for name in ("bin", "bodies", "scratch", "runner"):
                (folder / name).mkdir()
            self.write_answers(folder / "bodies", artifacts, runs or {})
            tools = {"git": GIT, "curl": CURL, "gh": GH, "zstd": ZSTD, "uname": UNAME}
            for name, body in tools.items():
                (folder / "bin" / name).write_text(body)
                (folder / "bin" / name).chmod(0o755)
            self.run(folder, environment)
            self.left = list((folder / "scratch").iterdir())
            self.is_unchanged = sources == {path: path.read_text() for path in sources}

    @staticmethod
    def write_answers(bodies, artifacts, runs):
        (bodies / "bazel").write_text(BAZEL)
        (bodies / "rattle.zst").write_text("packed")
        for name, printed in TABLES.items():
            (bodies / Path(name).name).write_text(printed)
        # As GitHub gives them, a page of a hundred at a time.
        for start in range(0, len(artifacts or ()) + 1, 100) if artifacts is not None else ():
            page = json.dumps({"artifacts": artifacts[start : start + 100]})
            (bodies / f"artifacts-{start // 100 + 1}.json").write_text(page)
        for number, event in runs.items():
            (bodies / f"run-{number}.json").write_text(json.dumps({"event": event}))

    def run(self, folder, environment):
        # This test runs in the stage that it is about: nothing of that run's reaches the script.
        inherited = {key: it for key, it in os.environ.items() if not key.startswith("GITHUB_")}
        log, output = folder / "tools.log", folder / "output"
        self.result = subprocess.run(
            ["bash", str(folder / "repository/scripts/ci_rattle.sh")],
            capture_output=True,
            text=True,
            # As the stage starts it.
            cwd=folder / "repository",
            env={
                **inherited,
                "PATH": f"{folder / 'bin'}:{os.environ['PATH']}",
                "TMPDIR": str(folder / "scratch"),
                "BODIES": str(folder / "bodies"),
                "TOOL_LOG": str(log),
                "RUNNER_TEMP": str(folder / "runner"),
                "GITHUB_OUTPUT": str(output),
                **environment,
            },
        )
        self.calls = log.read_text().splitlines() if log.exists() else []
        self.output = output.read_text() if output.exists() else ""
        self.kept = {path.name: path.read_text() for path in (folder / "runner").iterdir()}


def digest_of(files):
    """What `digest_inputs` says of the repository with these files."""
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        write_repository(root)
        for name, body in files.items():
            (root / name).parent.mkdir(parents=True, exist_ok=True)
            (root / name).write_text(body)
        command = 'source scripts/ci_rattle.sh; root="$PWD"; digest_inputs'
        return subprocess.run(["bash", "-c", command], cwd=root, capture_output=True, text=True, check=True).stdout


class ProofScriptTests(unittest.TestCase):
    def test_proved_programs_that_print_their_tables_pass(self):
        played = Played()
        self.assertEqual(played.result.returncode, 0, played.result.stderr)
        self.assertIn("every table compared, every weakened set refused", played.result.stdout)
        self.assertTrue(any(COMMIT in call and "fetch" in call for call in played.calls))
        self.assertEqual(
            [call.split()[2] for call in played.calls if call.startswith("bazel")],
            ["build", "build", "shutdown"],
        )
        builds = [call for call in played.calls if " build " in call]
        self.assertTrue(all("--lockfile_mode=error" in call for call in builds))
        self.assertEqual(played.left, [])
        self.assertTrue(played.is_unchanged)

    def test_every_other_answer_stops_the_stage(self):
        patch, source = "rattle/weakened/rule.patch", "rattle/main_evidence/src/main.rt"
        unnamed = WEAKENING.replace("Refused", "Changed")
        cases = {
            "a proof fails": ({"PROOF": "fails"}, "Checking the theorem"),
            "a table differs": ({"PRINTS": "another table"}, "commit its output"),
            "a table has no program": ({"files": {"src/decisions/gamma.tsv": ""}}, "gamma"),
            "a program has no table": ({"files": {CI_TABLE: None}}, "main_evidence"),
            "a program has two": ({"files": {"src/decisions/main_evidence.tsv": TABLES[CI_TABLE]}}, "main_evidence"),
            "a table of the CI differs": ({"files": {CI_TABLE: TABLES[CI_TABLE] + "more"}}, f"{CI_TABLE} is not what"),
            "a loop differs": ({"files": {LOOP_COPY: "another"}}, f"is not the text of {LOOP}"),
            "a weakened set is accepted": ({"WEAKENED": "accepted"}, "did not refuse"),
            "one of its programs is accepted": ({"WEAKENED": "partly"}, "did not refuse main_evidence"),
            "it is refused at another place": ({"AT": "BUILD.bazel"}, "did not refuse alpha"),
            "its build fails elsewhere": ({"WEAKENED": "crashes"}, "did not refuse"),
            "a patch no longer applies": ({"files": {source: "other\n"}}, ""),
            "a patch names no file": ({"files": {patch: unnamed}}, "are to be refused"),
            "the compiler is not the pinned one": ({"BODY": "other"}, "pinned body changed"),
            "the system is not Linux": ({"SYSTEM": "Darwin"}, "not Darwin x86_64"),
            "the machine is not x86-64": ({"MACHINE": "aarch64"}, "not Linux aarch64"),
        }
        for name, (change, message) in cases.items():
            with self.subTest(name):
                played = Played(**change)
                self.assertEqual(played.result.returncode, 1, played.result.stderr)
                self.assertIn(message, played.result.stderr)
                self.assertNotIn("every table compared", played.result.stdout)
                self.assertEqual((played.left, played.output, played.kept), ([], "", {}))


def artifact(run, branch="main", repository=1, expired=False):
    origin = {"id": run, "head_branch": branch, "repository_id": 1}
    origin["head_repository_id"] = repository
    return {"expired": expired, "workflow_run": origin}


class RecordTests(unittest.TestCase):
    """What lets a run take the proof of an earlier one."""

    ON_GITHUB = {"GITHUB_REPOSITORY": "owner/server", "GITHUB_SHA": COMMIT}

    def test_a_run_names_the_record_of_what_it_proved(self):
        played = Played(artifacts=[], **self.ON_GITHUB)
        self.assertEqual(played.result.returncode, 0, played.result.stderr)
        self.assertRegex(played.output, r"^record=rattle-proof-[0-9a-f]{64}\n$")
        record = played.output.strip().removeprefix("record=")
        self.assertEqual(played.kept, {"record.txt": f"{record}: proved at {COMMIT}\n"})
        asked = [call for call in played.calls if call.startswith("gh")]
        self.assertEqual(asked, [f"gh api repos/owner/server/actions/artifacts?name={record}&per_page=100&page=1"])

    def test_what_a_run_on_main_proved_is_not_proved_again(self):
        for event in ("push", "workflow_run"):
            with self.subTest(event):
                found = [artifact(6, branch="a-branch"), artifact(7)]
                played = Played(artifacts=found, runs={7: event}, **self.ON_GITHUB)
                self.assertEqual(played.result.returncode, 0, played.result.stderr)
                self.assertIn("a run on main has proved these very files", played.result.stdout)
                self.assertTrue(all(call.startswith("gh") for call in played.calls))
                self.assertEqual(played.output, "")

    def test_the_record_of_main_is_found_behind_those_of_any_number_of_branches(self):
        found = [*(artifact(number, branch="a-branch") for number in range(250)), artifact(700)]
        played = Played(artifacts=found, runs={700: "push"}, **self.ON_GITHUB)
        self.assertIn("a run on main has proved these very files", played.result.stdout)
        # Three pages of the list, and the one run that may count.
        self.assertEqual(len(played.calls), 4)

    def test_no_other_record_counts(self):
        cases = {
            "there is none": {"artifacts": []},
            "a branch left it": {"artifacts": [artifact(7, branch="a-branch")]},
            "the main of a fork left it": {"artifacts": [artifact(7, repository=2)]},
            "a pull request from main left it": {
                "artifacts": [artifact(7)],
                "runs": {7: "pull_request"},
            },
            "it has expired": {"artifacts": [artifact(7, expired=True)], "runs": {7: "push"}},
            "GitHub doesn't know the run": {"artifacts": [artifact(7)]},
            "GitHub doesn't answer": {},
        }
        for name, answers in cases.items():
            with self.subTest(name):
                played = Played(**answers, **self.ON_GITHUB)
                self.assertEqual(played.result.returncode, 0, played.result.stderr)
                self.assertIn("every program proved", played.result.stdout)

    def test_no_record_speaks_for_a_loop_that_differs(self):
        answers = {"artifacts": [artifact(7)], "runs": {7: "push"}}
        played = Played(files={SUMS_COPY: "another"}, **answers, **self.ON_GITHUB)
        self.assertEqual(played.result.returncode, 1, played.result.stderr)
        self.assertIn(f"{SUMS_COPY} is not the text of {SUMS}", played.result.stderr)

    def test_each_file_that_can_change_the_answer_changes_the_record(self):
        script = (SCRIPTS / "ci_rattle.sh").read_text() + "# another\n"
        fetch = (SCRIPTS / "lib/pinned-fetch.sh").read_text() + "# another\n"
        changes = {
            "nothing": {},
            "a file of the server": {"src/lib.rs": "mod decisions;"},
            "a source": {"rattle/alpha/proofs/Lib.antt": "-- another"},
            "a name": {"rattle/alpha/proofs/Other.antt": "-- another"},
            "a table of the CI": {CI_TABLE: TABLES[CI_TABLE] + "more"},
            "a weakened set": {"rattle/weakened/rule.patch": f"Also {WEAKENING}"},
            "a table": {SERVER_TABLE: "another"},
            "the script": {"scripts/ci_rattle.sh": script},
            "what it fetches with": {"scripts/lib/pinned-fetch.sh": fetch},
        }
        records = {}
        for name, files in changes.items():
            records[name] = digest_of(files)
        self.assertEqual(records.pop("a file of the server"), records["nothing"])
        self.assertEqual(len(set(records.values())), len(changes) - 1)

    def test_no_file_of_the_repository_stands_for_a_module_of_python(self):
        # Beside `python3 -` and `python3 -c` the working directory comes first, beside a program its own folder.
        names = ("hashlib", "json", "pathlib", "re", "subprocess", "zipfile")
        planted = {f"{folder}{name}.py": "raise SystemExit('planted')" for folder in ("", "scripts/") for name in names}
        self.assertEqual(digest_of(planted), digest_of({}))
        for name, answers, said in (
            ("everything is proved", {"artifacts": []}, "every program proved"),
            ("main proved it", {"artifacts": [artifact(7)], "runs": {7: "push"}}, "has proved these very files"),
        ):
            with self.subTest(name):
                played = Played(files=planted, **answers, **self.ON_GITHUB)
                self.assertEqual(played.result.returncode, 0, played.result.stderr)
                self.assertIn(said, played.result.stdout)
                self.assertNotIn("planted", played.result.stderr)

    def test_only_a_run_on_main_uploads_the_record(self):
        for name in ("pipeline", "pipeline-post-merge"):
            with self.subTest(name):
                text = (ROOT / f".github/workflows/{name}.yml").read_text()
                self.assertEqual(text.count("steps.regression.outputs.record }}"), 1)
                job = yaml.safe_load(text)["jobs"]["regression"]
                self.assertEqual(job["permissions"], {"contents": "read", "actions": "read"})
                command = next(it for it in job["steps"] if it.get("id") == "regression")
                upload = next(it for it in job["steps"] if it.get("name") == "Keep the record of a long check")
                self.assertEqual(command["env"]["GH_TOKEN"], "${{ github.token }}")
                self.assertEqual(
                    upload["if"],
                    "github.ref == 'refs/heads/main' && steps.regression.outputs.record != ''",
                )
                self.assertEqual(upload["with"]["path"], "${{ runner.temp }}/record.txt")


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
        # The sums over a tree are a loop of a program.
        self.assertIn("complexity/src/measures.rt", self.refused("rule"))
        self.assertIn("complexity/proofs/Trees.antt", self.refused("meaning"))

    def test_no_proof_leaves_a_goal_or_takes_an_axiom(self):
        for path in self.RATTLE.rglob("*"):
            if path.suffix in (".antt", ".rt"):
                text = path.read_text()
                self.assertIsNone(re.search(r"\b(unproved|axiom|postulate)\b|\?\w", text), path)


if __name__ == "__main__":
    unittest.main()
