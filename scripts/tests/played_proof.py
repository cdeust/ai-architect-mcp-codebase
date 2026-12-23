"""scripts/ci_rattle.sh with Bazel, Rattle, curl and GitHub replaced, for the tests about it.

The real proof takes minutes and runs in the `regression` stage. Here a stand-in for Bazel plays each answer the script
must act on, and files play GitHub's. The repository is one of git, since the script proves what a commit holds. Nothing
is fetched.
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

ROOT = Path(__file__).resolve().parents[2]
SCRIPTS = ROOT / "scripts"
sys.path.insert(0, str(SCRIPTS))
import proof_record  # noqa: E402

COMMIT = "a" * 40
# Two programs: the server reads the table of one, and the script that of the other, when it looks for an earlier proof.
PROGRAMS = ("alpha", "proof_record")
SERVER_TABLE, CI_TABLE = "src/decisions/alpha.tsv", "scripts/decisions/proof_record.tsv"
TABLES = {SERVER_TABLE: "the table", CI_TABLE: (SCRIPTS / "decisions/proof_record.tsv").read_text()}
# The files of scripts/proved_sources.py: what is proved, and the copy that the server compiles.
LOOP, LOOP_COPY = "rattle/row_rules/src/lib.rt", "src/decisions/rows.rs"
SUMS, SUMS_COPY = "rattle/complexity/src/measures.rt", "src/decisions/complexity/measures.rs"
ON_GITHUB = {"GITHUB_REPOSITORY": "owner/server"}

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
    refused) refuse alpha proof_record ;;
    partly) refuse alpha ;;
    accepted) exit 0 ;;
    crashes) echo "error: no space left on device" >&2; exit 1 ;;
  esac
fi
if [ "${PROOF:-holds}" = fails ]; then refuse alpha; fi
for name in alpha proof_record; do
  mkdir -p "bazel-bin/$name"
  cp "$BODIES/$name.tsv" "bazel-bin/$name.tsv"
  if [ "$name" = alpha ] && [ -n "${PRINTS:-}" ]; then echo "$PRINTS" > "bazel-bin/$name.tsv"; fi
  printf '#!/bin/sh\\ncat bazel-bin/%s.tsv\\n' "$name" > "bazel-bin/$name/$name"
  chmod +x "bazel-bin/$name/$name"
done
"""

WEAKENING = """Every program is wrong.

Refused: alpha/src/main.rt
Refused: proof_record/src/main.rt

--- a/alpha/src/main.rt
+++ b/alpha/src/main.rt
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
[ "$1 $#" = "api 2" ] || exit 9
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


def write(root, files):
    """Writes these files below root; a None removes one, and a pair is a link to its second half."""
    for name, body in files.items():
        (root / name).unlink(missing_ok=True)
        if body is not None:
            (root / name).parent.mkdir(parents=True, exist_ok=True)
            (root / name).symlink_to(body[1]) if isinstance(body, tuple) else (root / name).write_text(body)


def write_repository(root, files):
    """A commit with the files that the script reads, two programs, and these changes."""
    pins = {
        "bazel": {"url": "https://example.test/bazel", "sha256": sha(BAZEL)},
        "rattle": {
            "source": "https://example.test/rattle.git",
            "commit": COMMIT,
            "url": "https://example.test/rattle.zst",
            "sha256": sha("packed"),
        },
    }
    given = (*proof_record.FILES, "scripts/proved_sources.py", ".gitignore")
    write(root, {name: (ROOT / name).read_text() for name in given if name != "scripts/rattle-tools.json"})
    write(root, {"scripts/rattle-tools.json": json.dumps(pins), "rattle/weakened/rule.patch": WEAKENING})
    write(root, dict.fromkeys((LOOP, LOOP_COPY, SUMS, SUMS_COPY), "a loop\n"))
    write(root, {f"rattle/{name}/src/main.rt": "right\n" for name in PROGRAMS} | TABLES | files)
    git(root, "init", "--quiet")
    git(root, "add", "--all")
    git(root, "commit", "--quiet", "--message", "All")


def record_of(root):
    """The name that the script gives to what the commit holds."""
    with tempfile.TemporaryDirectory() as folder:
        command = [sys.executable, "-I", "scripts/proof_record.py", "export", folder]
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
        "jobs": [("proof", "success")],
        "expired": False,
        "known": True,
        "truncated": False,
        # What its commit held beside or instead of the files of this one.
        "tree": {},
    }
    return {**run, **changes}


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
            jobs = [{"name": name, "conclusion": conclusion} for name, conclusion in run["jobs"]]
            said[f"{path}/jobs?filter=all&per_page=100&page=1"] = {"jobs": jobs}
        files = {row["path"]: row for row in tree} | run["tree"]
        held = [row for row in files.values() if row]
        said[f"git/trees/{commit}?recursive=1"] = {"truncated": run["truncated"], "tree": held}
    for start in range(0, len(rows) + 1, 100):
        path = f"actions/artifacts?name=RECORD&per_page=100&page={start // 100 + 1}"
        said[path] = {"artifacts": rows[start : start + 100]}
    return said


class Played:
    """What one run of the script did."""

    def __init__(self, files=None, beside=None, submodule=None, runs=None, **environment):
        """`files` changes the commit, `beside` what lies beside it; without `runs` GitHub says nothing."""
        with tempfile.TemporaryDirectory() as directory:
            folder = Path(directory)
            root = folder / "repository"
            root.mkdir()
            write_repository(root, files or {})
            if submodule:
                git(root, "update-index", "--add", "--cacheinfo", f"160000,{COMMIT},{submodule}")
                git(root, "commit", "--quiet", "--message", "Another repository")
            write(root, beside or {})
            before = git(root, "status", "--porcelain", "--untracked-files=all")
            self.head = git(root, "rev-parse", "HEAD").strip()
            for name in ("bin", "bodies", "scratch"):
                (folder / name).mkdir()
            self.write_answers(folder / "bodies", runs, root)
            for name, body in {"git": GIT, "curl": CURL, "gh": GH, "zstd": ZSTD, "uname": UNAME}.items():
                (folder / "bin" / name).write_text(body)
                (folder / "bin" / name).chmod(0o755)
            self.run(folder, environment)
            self.left = list((folder / "scratch").iterdir())
            self.is_unchanged = before == git(root, "status", "--porcelain", "--untracked-files=all")

    @staticmethod
    def write_answers(bodies, runs, root):
        (bodies / "bazel").write_text(BAZEL)
        (bodies / "rattle.zst").write_text("packed")
        for name, printed in TABLES.items():
            (bodies / Path(name).name).write_text(printed)
        for path, said in answers_of(runs, tree_of(root)).items() if runs is not None else ():
            (bodies / re.sub("[/?=&]", "_", path)).write_text(json.dumps(said))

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
                "GITHUB_OUTPUT": str(output),
                **environment,
            },
        )
        self.calls = log.read_text().splitlines() if log.exists() else []
        self.output = output.read_text() if output.exists() else ""
