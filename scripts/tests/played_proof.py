"""scripts/ci_rattle.sh and the jobs around it, with Bazel, Rattle, curl and gh replaced, for their tests.

The real proof takes minutes and is a job of its own. Here a stand-in for Bazel plays each answer the script must act
on, and one for gh finds the records that a test gives it, as gh does once it has verified their signatures. The
repository is one of git, since the script proves what a commit holds. The steps are those of rattle-proof.yml and of
rattle-record.yml, with their conditions. Nothing is fetched.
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
TOKEN, REPOSITORY = "the-token-of-the-played-job", "owner/server"
RUN = 7
WORKFLOW = (ROOT / proof_inputs.WORKFLOW).read_text()
RECORD = (ROOT / ".github/workflows/rattle-record.yml").read_text()
# Two programs: the server reads the table of one, and the job that of the other, when it looks for an earlier proof.
PROGRAMS = ("complexity", "proof_record")
SERVER_TABLE, CI_TABLE = "src/decisions/complexity.tsv", "scripts/decisions/proof_record.tsv"
TABLES = {SERVER_TABLE: "the table", CI_TABLE: (SCRIPTS / "decisions/proof_record.tsv").read_text()}
# The files of scripts/proved_sources.py: what is proved, and the copy that the server compiles.
LOOP, LOOP_COPY = "rattle/row_rules/src/lib.rt", "src/decisions/rows.rs"
SUMS, SUMS_COPY = "rattle/complexity/src/measures.rt", "src/decisions/complexity/measures.rs"
LIBRARIES = ("decision_table", "row_rules")
# What decides there: the folders, and each file of the proof beside them.
FOLDERS = ("rattle", "scripts/decisions", "src/decisions")
LISTED = sorted({*FOLDERS, *(it for it in proof_inputs.FILES if not it.startswith(FOLDERS))})
# What the script holds by its digest is that of this repository.
PRINTING = "rattle/decision_table/specs/Lib.antt"
CLAIMS = {f"rattle/{name}/proofs/Guarantee.antt" for name in PROGRAMS}

# Bazel's four answers: the modules, the build of the workspace, the build of the
# weakened one, and the shutdown. PROOF and WEAKENED choose how each build ends, and
# REGISTRY_SAYS what the first writes when it fails. A line of the log says that
# the token of the job is in the environment of a program above.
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
case " $* " in *" --nobuild "*) [ -z "${REGISTRY_SAYS:-}" ] || { echo "$REGISTRY_SAYS" >&2; exit 32; }; exit 0 ;; esac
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

BAZEL_URL = "https://github.com/bazelbuild/bazel/releases/download/9.3.1/bazel-9.3.1-linux-x86_64"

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
if [ "$3" = fetch ] && [ -n "${{FETCH_SAYS:-}}" ]; then echo "$FETCH_SAYS" >&2; exit 128; fi
"""

CURL = """#!/usr/bin/env bash
for last; do :; done
if [ -n "${CURL_SAYS:-}" ]; then echo "$CURL_SAYS" >&2; exit 22; fi
while [ "$#" -gt 0 ]; do [ "$1" = --output ] && out="$2"; shift; done
if [ -n "${BODY:-}" ]; then echo "$BODY" > "$out"; else cp "$BODIES/${last##*/}" "$out"; fi
"""

UNAME = """#!/usr/bin/env bash
case "$1" in -s) echo "${SYSTEM:-Linux}" ;; -m) echo "${MACHINE:-x86_64}" ;; esac
"""

# What gh does with the records about a file, once their signatures are verified: it gives those of this kind, signed by
# this identity on a runner of GitHub, and fails when it has none. GH=lenient gives them all, and GH=failed says what it
# has and fails.
GH = f"""#!{sys.executable} -I
import hashlib, json, os, sys
said = sys.argv[1:]
with open(os.environ["TOOL_LOG"], "a") as log:
    print("gh", *said, file=log)
file, asked = said[2], dict(zip(said[4::2], said[5::2]))
wanted = ["--repo", "--cert-identity", "--predicate-type", "--format"]
if said[:2] + said[3:4] != ["attestation", "verify", "--deny-self-hosted-runners"] or [*asked] != wanted:
    sys.exit("unknown command")
if os.environ.get("GH_TOKEN") != "{TOKEN}" or asked["--format"] != "json" or asked["--repo"] != "{REPOSITORY}":
    sys.exit("not found")
if os.environ.get("GH") == "text":
    sys.exit(print("some text"))
known = json.load(open(os.environ["BODIES"] + "/records.json"))
if os.environ.get("GH") == "lenient" and known:
    sys.exit(print(json.dumps(known)))
found = []
for record in known:
    of = lambda *names, at=record["verificationResult"]: [at := at.get(name) or {{}} for name in names][-1]
    about = of("statement", "subject")
    keeps = about == hashlib.sha256(open(file, "rb").read()).hexdigest()
    keeps &= of("statement", "predicateType") == asked["--predicate-type"]
    keeps &= of("signature", "certificate", "subjectAlternativeName") == asked["--cert-identity"]
    keeps &= of("signature", "certificate", "runnerEnvironment") == "github-hosted"
    found += [record] if keeps else []
if not found:
    sys.exit("no attestation that matches")
print(json.dumps(found))
sys.exit(os.environ.get("GH") == "failed")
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
        "bazel": {"url": BAZEL_URL, "sha256": sha(BAZEL)},
        "rattle": {
            "source": "https://example.test/rattle.git",
            "commit": COMMIT,
            "url": "https://example.test/rattle.zst",
            "sha256": sha("packed"),
        },
    }
    given = (*proof_inputs.FILES, ".gitignore", "rattle/.bazelversion", "rattle/MODULE.bazel.lock", PRINTING, *CLAIMS)
    write(root, {name: (ROOT / name).read_text() for name in given if name != proof_inputs.PINS})
    write(root, {proof_inputs.LIST: json.dumps(LISTED)})
    write(root, {f"rattle/{name}/BUILD.bazel": built(name) for name in (*PROGRAMS, *LIBRARIES)})
    write(root, {proof_inputs.PINS: json.dumps(pins), "rattle/weakened/rule.patch": WEAKENING})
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


def digest_of(root):
    """What the script says of the manifest of the commit."""
    with tempfile.TemporaryDirectory() as folder:
        command = [sys.executable, "-I", "scripts/proof_inputs.py", ".", folder]
        return subprocess.run(command, cwd=root, capture_output=True, text=True, check=True).stdout.strip()


def signed(manifest, predicate, kind=proof_record.KIND, commit=None, run=RUN, attempt=1, **certificate):
    """A record with the fields of gh's answer that the script reads: the statement about these bytes, and the
    certificate of the job that signed it.
    source: pkg/cmd/attestation/verification of cli/cli v2.89.0 for the names, and for what they hold the certificate
    of the SBOM of release 0.16.0 of this repository, read from GitHub's API on 23 December 2026."""
    home = f"https://github.com/{REPOSITORY}"
    whole = {
        "subjectAlternativeName": f"{home}/{proof_record.SIGNER}",
        "buildSignerDigest": commit or predicate["judge"],
        "runnerEnvironment": "github-hosted",
        "sourceRepositoryDigest": commit or predicate["commit"],
        "runInvocationURI": f"{home}/actions/runs/{run}/attempts/{attempt}",
    }
    statement = {"subject": sha(manifest), "predicateType": kind, "predicate": predicate}
    signature = {"certificate": {**whole, **certificate}}
    return {"verificationResult": {"statement": statement, "signature": signature}}


def install_tools(folder, records=()):
    """The stand-ins, and what they answer."""
    for name in ("bin", "bodies", "scratch"):
        (folder / name).mkdir()
    for name, body in {"git": GIT, "curl": CURL, "gh": GH, "zstd": ZSTD, "uname": UNAME}.items():
        (folder / "bin" / name).write_text(body)
        (folder / "bin" / name).chmod(0o755)
    (folder / "bodies" / Path(BAZEL_URL).name).write_text(BAZEL)
    (folder / "bodies/rattle.zst").write_text("packed")
    for name, printed in TABLES.items():
        (folder / "bodies" / Path(name).name).write_text(printed)
    (folder / "bodies/records.json").write_text(json.dumps(records))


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
            install_tools(folder)
            script = root / "scripts/ci_rattle.sh"
            self.result = start(folder, ["bash", str(script)], root, environment)
            self.calls = calls_of(folder)
            self.left = list((folder / "scratch").iterdir())
            self.is_unchanged = before == git(root, "status", "--porcelain", "--untracked-files=all")


class PlayedJob:
    """What the job of the proof did for a commit, by the steps and the conditions of its workflow, and then the job of
    rattle-record.yml that signs, if this is a run of main."""

    def __init__(self, files=None, main=(), records=(), of_main=True, main_at=None, workflow=WORKFLOW, **environment):
        """`main` changes the commit of main, and `files` the one after it, which is judged: a change that a pull
        request brings, or the next commit of main itself. `main_at` is where main is when its files are checked out.
        `records` are those that GitHub has, or a function that makes them of the commit to judge."""
        self.environment, self.succeeded, self.stdout, self.stderr, self.record = environment, True, "", "", None
        job = yaml.safe_load(workflow)["jobs"]["proof"]
        with tempfile.TemporaryDirectory() as directory:
            self.folder = Path(directory)
            judged = self.folder / "judged"
            write_repository(judged, files or {}, main)
            self.head = git(judged, "rev-parse", "HEAD").strip()
            git(self.folder, "clone", "--quiet", "judged", "main")
            git(self.folder / "main", "checkout", "--quiet", main_at or ("HEAD" if of_main else "HEAD^"))
            install_tools(self.folder, records(judged) if callable(records) else records)
            self.context = {"github.token": TOKEN, "github.sha": self.head, "runner.temp": f"{self.folder}/temp"}
            (self.folder / "temp").mkdir()
            self.done = [step["name"] for step in job["steps"] if self.play(step, self.folder)]
            self.calls = calls_of(self.folder)
            self.left = list((self.folder / "scratch").iterdir())
            self.outputs = {name: self.filled(value) for name, value in job["outputs"].items()}
            if of_main and self.succeeded:
                self.sign()

    def sign(self):
        """The job that signs, on a machine of its own, with a checkout of the commit of the run."""
        job = yaml.safe_load(RECORD)["jobs"]["sign"]
        self.context |= {f"needs.proof.outputs.{name}": value for name, value in self.outputs.items()}
        if not self.holds(job["if"]):
            return
        attempt = self.environment.get("SIGNING_ATTEMPT", "1")
        self.environment = {**self.environment, "GITHUB_RUN_ATTEMPT": attempt}
        git(self.folder, "clone", "--quiet", "judged", "signing")
        for step in job["steps"]:
            self.play(step, self.folder / "signing")
        if self.succeeded:
            given = {name: self.filled(value) for name, value in job["steps"][-1]["with"].items()}
            manifest, predicate = (Path(given[f"{name}-path"]).read_text() for name in ("subject", "predicate"))
            self.record = signed(
                manifest,
                json.loads(predicate),
                kind=given["predicate-type"],
                commit=self.head,
                attempt=int(attempt),
            )

    def filled(self, text):
        """The text with what the expressions in it say: a name, or whether a condition holds."""

        def said(found):
            asked = found[1]
            return self.context.get(asked, "") if re.fullmatch(r"[\w.]+", asked) else str(self.holds(asked)).lower()

        return re.sub(r"\$\{\{ (.+?) \}\}", said, text)

    def holds(self, condition):
        """A name, `==` or `!=`, and a text."""
        name, equal, text = re.fullmatch(r"([\w.]+) ([!=]=) '([^']*)'", condition).groups()
        return (self.context.get(name, "") == text) == (equal == "==")

    def play(self, step, workspace):
        """Whether the step ran. The actions do nothing here: the checkouts are made, and what is signed is read."""
        # A step whose condition asks for no state of the job is skipped once one before it failed.
        if not (self.succeeded and self.holds(step["if"]) if "if" in step else self.succeeded):
            return False
        if "run" in step:
            name = re.sub(r"\W", "-", step["name"])
            output = self.folder / f"output-of-{name}"
            given = {"GITHUB_REPOSITORY": REPOSITORY, "GITHUB_RUN_ID": str(RUN), "GITHUB_RUN_ATTEMPT": "1"}
            given |= {"GITHUB_OUTPUT": str(output), "RUNNER_TEMP": self.context["runner.temp"], **self.environment}
            given |= {name: self.filled(value) for name, value in step.get("env", {}).items()}
            # As a runner does. source: docs.github.com, workflow syntax, `jobs.<job_id>.steps[*].shell`, "bash -e {0}".
            script = self.folder / f"{name}.sh"
            script.write_text(step["run"])
            result = start(self.folder, ["bash", "-e", str(script)], workspace, given)
            self.succeeded = result.returncode == 0
            self.stdout, self.stderr = self.stdout + result.stdout, self.stderr + result.stderr
            self.context[f"steps.{step.get('id')}.outcome"] = "success" if self.succeeded else "failure"
            for line in output.read_text().splitlines() if output.exists() else ():
                name, _, value = line.partition("=")
                self.context[f"steps.{step.get('id')}.outputs.{name}"] = value
        return True
