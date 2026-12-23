"""scripts/ci_rattle.sh and the job that starts it, with Bazel, Rattle, curl and GitHub replaced, for their tests.

The real proof takes minutes and is a job of its own. Here a stand-in for Bazel plays each answer the script must act
on, and files play GitHub's. The repository is one of git, since the script proves what a commit holds. The steps of the
job are those of .github/workflows/rattle-proof.yml, with their conditions. Nothing is fetched.
"""

import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[2]
SCRIPTS = ROOT / "scripts"
sys.path.insert(0, str(SCRIPTS))
import proof_inputs  # noqa: E402
import proof_record  # noqa: E402

COMMIT = "a" * 40
TOKEN = "the-token-of-the-played-job"
WORKFLOW = (ROOT / proof_record.WORKFLOW).read_text()
# Two programs: the server reads the table of one, and the job that of the other, when it looks for an earlier proof.
PROGRAMS = ("complexity", "proof_record")
SERVER_TABLE, CI_TABLE = "src/decisions/complexity.tsv", "scripts/decisions/proof_record.tsv"
TABLES = {SERVER_TABLE: "the table", CI_TABLE: (SCRIPTS / "decisions/proof_record.tsv").read_text()}
# The files of scripts/proved_sources.py: what is proved, and the copy that the server compiles.
LOOP, LOOP_COPY = "rattle/row_rules/src/lib.rt", "src/decisions/rows.rs"
SUMS, SUMS_COPY = "rattle/complexity/src/measures.rt", "src/decisions/complexity/measures.rs"
LIBRARIES = ("decision_table", "row_rules")
# What the script holds by its digest is that of this repository.
PRINTING = "rattle/decision_table/specs/Lib.antt"
CLAIMS = {f"rattle/{name}/proofs/Guarantee.antt" for name in PROGRAMS}

# Bazel's three answers: the build of the workspace, the build of the weakened
# one, and the shutdown. PROOF and WEAKENED choose how each build ends. A line of
# the log says that the token of the job is in the environment of a program above.
BAZEL = (
    f"""#!/usr/bin/env bash
printf 'bazel %s\\n' "$*" >> "$TOOL_LOG"
above=$$
while [ "${{above:-0}}" -gt 1 ] && [ -r "/proc/$above/environ" ]; do
  if grep -q {TOKEN} "/proc/$above/environ"; then echo "token in reach" >> "$TOOL_LOG"; fi
  above="$(sed -n 's/^PPid:[[:space:]]*//p' "/proc/$above/status")"
done
"""
    + """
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
    refused) refuse complexity proof_record ;;
    partly) refuse complexity ;;
    accepted) exit 0 ;;
    crashes) echo "error: no space left on device" >&2; exit 1 ;;
  esac
fi
if [ "${PROOF:-holds}" = fails ]; then refuse complexity; fi
for name in complexity proof_record; do
  mkdir -p "bazel-bin/$name"
  cp "$BODIES/$name.tsv" "bazel-bin/$name.tsv"
  if [ "$name" = complexity ] && [ -n "${PRINTS:-}" ]; then echo "$PRINTS" > "bazel-bin/$name.tsv"; fi
  # A program that finds an environment prints it before its table.
  printf '#!/bin/sh\\nprintf %%s "$TOOL_LOG"\\ncat bazel-bin/%s.tsv\\n' "$name" > "bazel-bin/$name/$name"
  chmod +x "bazel-bin/$name/$name"
done
"""
)

WEAKENING = """Every program is wrong.

Refused: complexity/src/main.rt
Refused: proof_record/src/main.rt

--- a/complexity/src/main.rt
+++ b/complexity/src/main.rt
@@ -1 +1 @@
-right
+wrong
--- a/proof_record/src/main.rt
+++ b/proof_record/src/main.rt
@@ -1 +1 @@
-right
+wrong
"""

# The sources of Rattle are not fetched; every other question goes to git.
GIT = f"""#!/usr/bin/env bash
case "$*" in *rattle-upstream*) ;; *) exec {shutil.which("git")} "$@" ;; esac
printf 'git %s\\n' "$*" >> "$TOOL_LOG"
if [ "$1" = init ]; then mkdir -p "${{@: -1}}"; fi
"""

CURL = """#!/usr/bin/env bash
for last; do :; done
while [ "$#" -gt 0 ]; do [ "$1" = --output ] && out="$2"; shift; done
if [ -n "${BODY:-}" ]; then echo "$BODY" > "$out"; else cp "$BODIES/${last##*/}" "$out"; fi
"""

UNAME = """#!/usr/bin/env bash
case "$1" in -s) echo "${SYSTEM:-Linux}" ;; -m) echo "${MACHINE:-x86_64}" ;; esac
"""

# GitHub's answers are files, named by their path without the owner, the repository and the digest of the record.
GH = """#!/usr/bin/env bash
printf 'gh %s\\n' "$*" >> "$TOOL_LOG"
[ "$1 $# $GH_TOKEN" = "api 2 the-token-of-the-played-job" ] || exit 9
path="${2#repos/owner/server/}"
exec cat "$BODIES/$(printf '%s' "$path" | sed -E 's/rattle-proof-[0-9a-f]{64}/RECORD/' | tr '/?=&' '____')"
"""

ZSTD = """#!/usr/bin/env bash
while [ "$#" -gt 0 ]; do [ "$1" = -o ] && out="$2"; shift; done
echo compiler > "$out"
"""


def sha(body):
    return hashlib.sha256(body.encode()).hexdigest()


def git(root, *arguments):
    identity = ("-c", "user.name=a", "-c", "user.email=a@example.test", "-c", "commit.gpgsign=false")
    return subprocess.run(["git", *identity, *arguments], cwd=root, capture_output=True, text=True, check=True).stdout


def commit(root, message):
    git(root, "add", "--all")
    git(root, "commit", "--quiet", "--allow-empty", "--message", message)


def write(root, files):
    """Writes these files below root; a None removes one, and a pair is a link to its second half."""
    for name, body in files.items():
        (root / name).unlink(missing_ok=True)
        if body is not None:
            (root / name).parent.mkdir(parents=True, exist_ok=True)
            (root / name).symlink_to(body[1]) if isinstance(body, tuple) else (root / name).write_text(body)


def built(name, line=None):
    """The build file of a crate, with one line more among its arguments."""
    text = proof_inputs.build_file(name, LIBRARIES)
    return text if line is None else text.replace(f'    name = "{name}",\n', f'    name = "{name}",\n    {line},\n')


def write_main(root):
    """The files that the script reads, with two programs and a library."""
    pins = {
        "bazel": {"url": "https://example.test/bazel", "sha256": sha(BAZEL)},
        "rattle": {
            "source": "https://example.test/rattle.git",
            "commit": COMMIT,
            "url": "https://example.test/rattle.zst",
            "sha256": sha("packed"),
        },
    }
    given = (*proof_inputs.FILES, ".gitignore", "rattle/MODULE.bazel.lock", PRINTING, *CLAIMS)
    write(root, {name: (ROOT / name).read_text() for name in given if name != "scripts/rattle-tools.json"})
    write(root, {f"rattle/{name}/BUILD.bazel": built(name) for name in (*PROGRAMS, *LIBRARIES)})
    write(root, {"scripts/rattle-tools.json": json.dumps(pins), "rattle/weakened/rule.patch": WEAKENING})
    write(root, {"rattle/MODULE.bazel": proof_inputs.MODULE})
    write(root, dict.fromkeys((LOOP, LOOP_COPY, SUMS, SUMS_COPY), "a loop\n"))
    write(root, {f"rattle/{name}/src/main.rt": "right\n" for name in PROGRAMS} | TABLES)
    write(root, {f"rattle/{name}/proofs/Lib.antt": proof_inputs.PROOFS for name in PROGRAMS})
    write(root, {"rattle/decision_table/src/lib.rt": "a printer\n"})


def write_repository(root, files, main=()):
    """A commit of main with those files and the changes `main`, then the commit under judgement with `files`."""
    root.mkdir(exist_ok=True)
    git(root, "init", "--quiet")
    write_main(root)
    write(root, dict(main))
    commit(root, "Main")
    write(root, files)
    commit(root, "The one to judge")


def record_of(root):
    """The name that the script gives to what the commit holds."""
    with tempfile.TemporaryDirectory() as folder:
        command = [sys.executable, "-I", "scripts/proof_inputs.py", ".", folder]
        return subprocess.run(command, cwd=root, capture_output=True, text=True, check=True).stdout.strip()


def tree_of(root):
    """The commit as GitHub gives its tree: folders as well, and only what it says of each path."""
    rows = [row.split("\t") for row in git(root, "ls-tree", "-r", "-t", "HEAD").splitlines()]
    return [dict(zip(("mode", "type", "sha"), said.split(" ")), path=path) for said, path in rows]


def left_by(number, **changes):
    """A run that left a record, as the scheduled proof of main does, with these changes."""
    run = {
        "id": number,
        "branch": "main",
        "repository": 1,
        "event": "schedule",
        "path": ".github/workflows/rattle-proof.yml",
        # The name of a job, what became of it, and of its step that keeps the record.
        "jobs": [("proof", "success", "success")],
        "expired": False,
        "known": True,
        # The folders with too many files for one answer of GitHub (`lists_of`).
        "deep": (),
        "wide": (),
        # What its commit held beside or instead of the files of this one.
        "tree": {},
    }
    return {**run, **changes}


def lists_of(held, commit, deep=(), wide=()):
    """What GitHub says of the tree of a commit and of each folder: all that is below it, and its own rows alone.

    `deep` has the folders, "" for the commit, with too much below them for one answer, and `wide` those with too many
    rows of their own. GitHub then gives a part and says so.
    """
    said, folders = {}, {f"{row['path']}/": row["sha"] for row in held if row["type"] == "tree"}
    for above, digest in {"": commit, **folders}.items():
        below = [{**row, "path": row["path"].removeprefix(above)} for row in held if row["path"].startswith(above)]
        rows = [row for row in below if "/" not in row["path"]]
        for name, listed, cut in ((f"{digest}?recursive=1", below, above in deep), (digest, rows, above in wide)):
            said[f"git/trees/{name}"] = {"truncated": cut, "tree": listed[:1] if cut else listed}
    return said


def answers_of(runs, tree):
    """The answers of GitHub about these runs, by path. A list has a hundred rows on a page."""
    rows, said = [], {}
    for run in runs:
        commit = f"{run['id']:040d}"
        origin = {"id": run["id"], "head_branch": run["branch"], "head_sha": commit}
        origin |= {"repository_id": 1, "head_repository_id": run["repository"]}
        rows.append({"expired": run["expired"], "workflow_run": origin})
        if run["known"]:
            path = f"actions/runs/{run['id']}"
            said[path] = {"event": run["event"], "path": run["path"]}
            jobs = [
                {"name": name, "conclusion": conclusion, "steps": [{"name": "Keep the record", "conclusion": kept}]}
                for name, conclusion, kept in run["jobs"]
            ]
            said[f"{path}/jobs?filter=all&per_page=100&page=1"] = {"jobs": jobs}
        files = {row["path"]: row for row in tree} | run["tree"]
        held = [row for row in files.values() if row]
        said |= lists_of(held, commit, run["deep"], run["wide"])
    for start in range(0, len(rows) + 1, 100):
        path = f"actions/artifacts?name=RECORD&per_page=100&page={start // 100 + 1}"
        said[path] = {"artifacts": rows[start : start + 100]}
    return said


def install_tools(folder, runs, root):
    """The stand-ins, and what they answer: GitHub says nothing without `runs`."""
    for name in ("bin", "bodies", "scratch"):
        (folder / name).mkdir()
    for name, body in {"git": GIT, "curl": CURL, "gh": GH, "zstd": ZSTD, "uname": UNAME}.items():
        (folder / "bin" / name).write_text(body)
        (folder / "bin" / name).chmod(0o755)
    (folder / "bodies/bazel").write_text(BAZEL)
    (folder / "bodies/rattle.zst").write_text("packed")
    for name, printed in TABLES.items():
        (folder / "bodies" / Path(name).name).write_text(printed)
    for path, said in answers_of(runs, tree_of(root)).items() if runs is not None else ():
        (folder / "bodies" / re.sub("[/?=&]", "_", path)).write_text(json.dumps(said))


def start(folder, command, cwd, environment):
    # This test may run in a job of GitHub: nothing of that run's reaches the command.
    inherited = {key: it for key, it in os.environ.items() if not key.startswith(("GITHUB_", "GH_"))}
    tools = {
        "PATH": f"{folder / 'bin'}:{os.environ['PATH']}",
        "TMPDIR": str(folder / "scratch"),
        "BODIES": str(folder / "bodies"),
        "TOOL_LOG": str(folder / "tools.log"),
    }
    whole = {**inherited, **tools, **environment}
    return subprocess.run(command, capture_output=True, text=True, cwd=cwd, env=whole)


def calls_of(folder):
    log = folder / "tools.log"
    return log.read_text().splitlines() if log.exists() else []


class Played:
    """What one run of the script did."""

    def __init__(self, files=None, beside=None, submodule=None, **environment):
        """`files` changes the commit, `beside` what lies beside it."""
        with tempfile.TemporaryDirectory() as directory:
            folder = Path(directory)
            root = folder / "repository"
            write_repository(root, files or {})
            if submodule:
                git(root, "update-index", "--add", "--cacheinfo", f"160000,{COMMIT},{submodule}")
                git(root, "commit", "--quiet", "--message", "Another repository")
            write(root, beside or {})
            before = git(root, "status", "--porcelain", "--untracked-files=all")
            install_tools(folder, None, root)
            script = root / "scripts/ci_rattle.sh"
            self.result = start(folder, ["bash", str(script)], root, environment)
            self.calls = calls_of(folder)
            self.left = list((folder / "scratch").iterdir())
            self.is_unchanged = before == git(root, "status", "--porcelain", "--untracked-files=all")


class PlayedJob:
    """What the job of the proof did for a commit, by the steps and the conditions of its workflow."""

    def __init__(
        self, files=None, main=(), runs=None, event="schedule", main_at=None, workflow=WORKFLOW, **environment
    ):
        """`main` changes the commit of main, and `files` the one after it, which is judged: a change that a pull
        request brings, or the next commit of main itself. `main_at` is where main is when its files are checked out."""
        self.context = {"github.event_name": event, "github.token": TOKEN}
        self.environment, self.succeeded, self.stdout, self.stderr = environment, True, "", ""
        job = yaml.safe_load(workflow)["jobs"]["proof"]
        with tempfile.TemporaryDirectory() as directory:
            self.folder = Path(directory)
            judged = self.folder / "judged"
            write_repository(judged, files or {}, main)
            self.head = git(judged, "rev-parse", "HEAD").strip()
            git(self.folder, "clone", "--quiet", "judged", "main")
            git(self.folder / "main", "checkout", "--quiet", main_at or ("HEAD" if event == "schedule" else "HEAD^"))
            install_tools(self.folder, runs, judged)
            self.done = [step["name"] for step in job["steps"] if self.play(step)]
            self.calls = calls_of(self.folder)
            self.left = list((self.folder / "scratch").iterdir())
        self.outputs = {name: self.filled(value) for name, value in job["outputs"].items()}
        keeps = next(step for step in job["steps"] if step["name"] == proof_record.KEEPS)
        self.kept = self.filled(keeps["with"]["name"]) if proof_record.KEEPS in self.done else None

    def filled(self, text):
        return re.sub(r"\$\{\{ ([\w.]+) \}\}", lambda found: self.context.get(found[1], ""), text)

    def holds(self, condition):
        """Terms joined by `&&`, each of a name, `==` or `!=`, and a text."""
        terms = [re.fullmatch(r"([\w.]+) ([!=]=) '([^']*)'", term) for term in condition.split(" && ")]
        return all((self.context.get(it[1], "") == it[3]) == (it[2] == "==") for it in terms)

    def play(self, step):
        """Whether the step ran. The actions do nothing here: the two checkouts are made, and an artifact is a name."""
        # A step whose condition asks for no state of the job is skipped once one before it failed.
        if not (self.succeeded and self.holds(step["if"]) if "if" in step else self.succeeded):
            return False
        if "run" in step:
            output = self.folder / f"output-of-{step['id']}"
            given = {name: self.filled(value) for name, value in step.get("env", {}).items()}
            given |= {"GITHUB_OUTPUT": str(output), "GITHUB_REPOSITORY": "owner/server", **self.environment}
            # As a runner does. source: docs.github.com, workflow syntax, `jobs.<job_id>.steps[*].shell`, "bash -e {0}".
            script = self.folder / f"{step['id']}.sh"
            script.write_text(step["run"])
            result = start(self.folder, ["bash", "-e", str(script)], self.folder, given)
            self.succeeded = result.returncode == 0
            self.stdout, self.stderr = self.stdout + result.stdout, self.stderr + result.stderr
            self.context[f"steps.{step['id']}.outcome"] = "success" if self.succeeded else "failure"
            for line in output.read_text().splitlines() if output.exists() else ():
                name, _, value = line.partition("=")
                self.context[f"steps.{step['id']}.outputs.{name}"] = value
        return True
