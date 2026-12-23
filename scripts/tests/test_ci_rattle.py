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
PROGRAMS = ("alpha", "beta")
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
    refused) refuse alpha beta ;;
    partly) refuse alpha ;;
    accepted) exit 0 ;;
    crashes) echo "error: no space left on device" >&2; exit 1 ;;
  esac
fi
if [ "${PROOF:-holds}" = fails ]; then refuse alpha; fi
for name in alpha beta; do
  mkdir -p "bazel-bin/$name"
  printf '#!/bin/sh\\nprintf "%s"\\n' "${PRINTS:-the table}" > "bazel-bin/$name/$name"
  chmod +x "bazel-bin/$name/$name"
done
"""

WEAKENING = """Every program is wrong.

Refused: alpha/src/main.rt
Refused: beta/src/main.rt

--- a/alpha/src/main.rt
+++ b/alpha/src/main.rt
@@ -1 +1 @@
-right
+wrong
--- a/beta/src/main.rt
+++ b/beta/src/main.rt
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

# GitHub's answers are files, so that the script's own filter reads them.
GH = """#!/usr/bin/env bash
printf 'gh %s %s\\n' "$1" "$2" >> "$TOOL_LOG"
[ "$1 $3" = "api --jq" ] || exit 9
case "$2" in
  repos/owner/server/actions/artifacts\\?name=*) body=artifacts ;;
  repos/owner/server/actions/runs/*) body="run-${2##*/}" ;;
esac
exec jq -r "$4" "$BODIES/$body.json"
"""

ZSTD = """#!/usr/bin/env bash
while [ "$#" -gt 0 ]; do [ "$1" = -o ] && out="$2"; shift; done
echo compiler > "$out"
"""


def sha(body):
    return hashlib.sha256(body.encode()).hexdigest()


def write_repository(root):
    """The files of the repository that the script reads, with two programs."""
    for script in ("ci_rattle.sh", "lib/pinned-fetch.sh", "proved_sources.py"):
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
    for name in PROGRAMS:
        files[f"rattle/{name}/src/main.rt"] = "right\n"
        files[f"src/decisions/{name}.tsv"] = "the table"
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
        if artifacts is not None:
            (bodies / "artifacts.json").write_text(json.dumps({"artifacts": artifacts}))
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
        patch, source = "rattle/weakened/rule.patch", "rattle/beta/src/main.rt"
        unnamed = WEAKENING.replace("Refused", "Changed")
        cases = {
            "a proof fails": ({"PROOF": "fails"}, "Checking the theorem"),
            "a table differs": ({"PRINTS": "another table"}, "commit its output"),
            "a table has no program": ({"files": {"src/decisions/gamma.tsv": ""}}, "gamma"),
            "a program has no table": ({"files": {"src/decisions/beta.tsv": None}}, "beta"),
            "a loop differs": ({"files": {LOOP_COPY: "another"}}, f"is not the text of {LOOP}"),
            "a weakened set is accepted": ({"WEAKENED": "accepted"}, "did not refuse"),
            "one of its programs is accepted": ({"WEAKENED": "partly"}, "did not refuse beta"),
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
        self.assertEqual(asked, [f"gh api repos/owner/server/actions/artifacts?name={record}"])

    def test_what_a_run_on_main_proved_is_not_proved_again(self):
        for event in ("push", "workflow_run"):
            with self.subTest(event):
                found = [artifact(6, branch="a-branch"), artifact(7)]
                played = Played(artifacts=found, runs={7: event}, **self.ON_GITHUB)
                self.assertEqual(played.result.returncode, 0, played.result.stderr)
                self.assertIn("a run on main has proved these very files", played.result.stdout)
                self.assertTrue(all(call.startswith("gh") for call in played.calls))
                self.assertEqual(played.output, "")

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
            "a weakened set": {"rattle/weakened/rule.patch": f"Also {WEAKENING}"},
            "a table": {"src/decisions/alpha.tsv": "another", "src/decisions/beta.tsv": "another"},
            "the script": {"scripts/ci_rattle.sh": script},
            "what it fetches with": {"scripts/lib/pinned-fetch.sh": fetch},
        }
        records = {}
        for name, files in changes.items():
            prints = {"PRINTS": "another"} if name == "a table" else {}
            played = Played(files=files, **prints)
            self.assertEqual(played.result.returncode, 0, played.result.stderr)
            records[name] = played.output
        self.assertEqual(records.pop("a file of the server"), records["nothing"])
        self.assertEqual(len(set(records.values())), len(changes) - 1)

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


COMPARE = """#!/usr/bin/env bash
printf 'gh %s\\n' "$*" >> "$TOOL_LOG"
case "$2" in
  */compare/*) [ "$STATE" = unknown ] && exit 1; echo "$STATE" ;;
  */git/matching-refs/tags/*) echo "$TAGS" ;;
esac
"""


class AdmissionTests(unittest.TestCase):
    """Which commit rattle-toolchain.yml builds, with GitHub replaced."""

    def admit(self, commit=COMMIT, state="ahead", tags="0"):
        with tempfile.TemporaryDirectory() as directory:
            tool = Path(directory) / "gh"
            tool.write_text(COMPARE)
            tool.chmod(0o755)
            log = Path(directory) / "tools.log"
            result = subprocess.run(
                ["bash", str(SCRIPTS / "admit_rattle_toolchain.sh"), commit],
                capture_output=True,
                text=True,
                env={
                    **os.environ,
                    "PATH": f"{directory}:{os.environ['PATH']}",
                    "GITHUB_REPOSITORY": "owner/server",
                    "TOOL_LOG": str(log),
                    "STATE": state,
                    "TAGS": tags,
                },
            )
            result.calls = log.read_text().splitlines() if log.exists() else []
            return result

    def test_a_commit_of_rattle_that_is_not_pinned_yet_is_admitted(self):
        for state in ("ahead", "identical"):
            result = self.admit(state=state)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, "tag=rattle-toolchain-aaaaaaaa\n")
            self.assertEqual(
                [call.split()[2] for call in result.calls],
                [
                    f"repos/anthropics/rattle/compare/{COMMIT}...main",
                    "repos/owner/server/git/matching-refs/tags/rattle-toolchain-aaaaaaaa",
                ],
            )

    def test_anything_else_stops_before_the_build(self):
        cases = {
            "a branch": ({"commit": "main"}, "a full commit"),
            "a short commit": ({"commit": COMMIT[:8]}, "a full commit"),
            "a commit of a fork": ({"state": "diverged"}, "not on the main branch"),
            "a commit ahead of the main branch": ({"state": "behind"}, "not on the main branch"),
            "a commit GitHub does not know": ({"state": "unknown"}, ""),
            "a tag that exists": ({"tags": "1"}, "exists already"),
        }
        for name, (change, message) in cases.items():
            with self.subTest(name):
                result = self.admit(**change)
                self.assertEqual(result.returncode, 1)
                self.assertEqual(result.stdout, "")
                self.assertIn(message, result.stderr)

    def test_the_workflow_builds_the_commit_it_admitted(self):
        workflow = (ROOT / ".github/workflows/rattle-toolchain.yml").read_text()
        self.assertEqual(workflow.count("COMMIT: ${{ inputs.commit }}"), 1)
        self.assertEqual(workflow.count("          commit: ${{ inputs.commit }}"), 2)
        leg = (ROOT / ".github/actions/rattle-leg/action.yml").read_text()
        self.assertNotIn("rattle commit", leg)


class BootstrapTests(unittest.TestCase):
    def test_another_bootstrap_than_the_copied_one_stops_at_once(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / "rattle"
            source.mkdir()
            (source / "bootstrap.sh").write_text("another\n")
            result = subprocess.run(
                ["bash", str(SCRIPTS / "rattle_bootstrap.sh"), directory],
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 1)
            self.assertIn("not the one copied here", result.stderr)
            self.assertEqual([path.name for path in source.iterdir()], ["bootstrap.sh"])


class PinTests(unittest.TestCase):
    def test_the_release_is_the_one_of_the_pinned_commit(self):
        pins = json.loads((SCRIPTS / "rattle-tools.json").read_text())
        rattle = pins["rattle"]
        self.assertRegex(rattle["commit"], r"^[0-9a-f]{40}$")
        self.assertEqual(rattle["source"], "https://github.com/anthropics/rattle.git")
        self.assertIn(f"/rattle-toolchain-{rattle['commit'][:8]}/", rattle["url"])
        for pin in pins.values():
            self.assertRegex(pin["sha256"], r"^[0-9a-f]{64}$")

    def test_bazel_is_the_version_the_workspace_names(self):
        version = (ROOT / "rattle" / ".bazelversion").read_text().strip()
        url = json.loads((SCRIPTS / "rattle-tools.json").read_text())["bazel"]["url"]
        self.assertTrue(re.search(rf"/{re.escape(version)}/bazel-{re.escape(version)}-", url))

    def test_a_release_restores_no_cache(self):
        self.assertNotIn("actions/cache", (ROOT / ".github/workflows/release.yml").read_text())


if __name__ == "__main__":
    unittest.main()
