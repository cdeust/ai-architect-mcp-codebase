"""What the tests of the steps that ask a service share: the program that tells a silence from a refusal
(scripts/ci_silence.py), what each tool wrote of the two, and stand-ins for the tools."""

import os
from pathlib import Path
import shlex
import shutil
import subprocess
import sys
import tempfile
import unittest

import yaml

ROOT = Path(__file__).resolve().parents[2]
SILENCE = "::notice title=No answer::GITHUB"
# How a step starts a command that asks, and the files that this needs.
ASKS = "python3 -I scripts/ci_start.py scripts/ci_silence.py"
PROGRAM = (
    *("ci_start.py", "ci_silence.py", "ci_github.py", "ci_no_answer.py", "ci_decisions.py"),
    "decisions/no_answer.tsv",
)
BASH = shutil.which("bash")
# The two workflows that have the same stages, a commit, and what stands before a call that only asks (Plays.holds).
PIPELINES = ("pipeline", "pipeline-post-merge")
COMMIT = "a" * 40
ASK = "asks: "

# What each tool wrote when nobody answered it and when it was refused, in that order.
# source: the measures that scripts/ci_github.py names
SAID = {
    "apt": (
        "E: Failed to fetch http://127.0.0.1:1/dists/x/InRelease  Could not connect to 127.0.0.1:1 (127.0.0.1)."
        " - connect (111: Connection refused)",
        "E: Unable to locate package libzstd-dev",
    ),
    "bazel": (
        "ERROR: Error computing the main repository mapping: Error accessing registry https://bcr.bazel.build: Failed"
        " to fetch registry file https://bcr.bazel.build/modules/a/1.0/MODULE.bazel: GET returned 503 Service"
        " Unavailable",
        "ERROR: Error computing the main repository mapping: in module dependency chain <root> -> a@1.0: module a@1.0"
        " not found in registries:\n* https://bcr.bazel.build/modules/a/1.0/MODULE.bazel: not found",
    ),
    "cargo": (
        "error: failed to download from `https://static.crates.io/crates/a/1.0.0/download`\n\nCaused by:\n"
        "  [6] Could not resolve hostname (Could not resolve host: static.crates.io)",
        "error: cannot update the lock file Cargo.lock because --locked was passed to prevent this",
    ),
    "curl": (
        "curl: (52) Empty reply from server",
        "curl: (22) The requested URL returned error: 404",
    ),
    "gh": (
        "gh: HTTP 502",
        "gh: Resource not accessible by integration (HTTP 403)",
    ),
    "git": (
        "fatal: unable to access 'https://github.com/o/r/': Failed to connect to github.com port 443",
        "remote: Repository not found.\nfatal: repository 'https://github.com/o/r/' not found",
    ),
    "npm": (
        "npm error code ECONNRESET\nnpm error network read ECONNRESET",
        "npm error code EINTEGRITY\nnpm error sha512-a integrity checksum failed when using sha512",
    ),
    "pip": (
        "ERROR: No matching distribution found for PyYAML==6.0.3\n2026-12-24T18:38:05,445 Could not fetch URL"
        " https://pypi.org/simple/pyyaml/: connection error: Max retries exceeded (Caused by ProtocolError('Connection"
        " aborted.', RemoteDisconnected('Remote end closed connection without response'))) - skipping",
        "WARNING: Retrying (Retry(total=0)) after connection broken by 'NewConnectionError(\"Connection refused\")'\n"
        "ERROR: No matching distribution found for PyYAML==6.0.3",
    ),
    "rustup": (
        "error: could not download file\n  tcp connect error: Connection refused (os error 111)",
        "error: toolchain '1.95.0' does not contain component 'llvm-tools-preview'",
    ),
}
# apt is started by sudo, and pip by sh. What another command writes is no silence, whatever it says.
SAID["sudo"] = SAID["apt"]
SAID["sh"] = SAID["pip"]


def put_beside(scripts):
    """The program, in the folder of a copied script."""
    for name in PROGRAM:
        (scripts / name).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy(ROOT / "scripts" / name, scripts / name)


def step_of(file, job, name):
    """What the step of this name, or of this id, runs. `file` is of .github, and a composite action has no job."""
    held = yaml.safe_load((ROOT / ".github" / file).read_text(encoding="utf-8"))
    steps = (held["jobs"][job] if job else held["runs"])["steps"]
    [step] = [step for step in steps if name in (step.get("name"), step.get("id"))]
    return step["run"]


def failing(text):
    """What a stand-in does to fail with this text."""
    return f"printf '%s\\n' {shlex.quote(text)} >&2; exit 1"


class Played:
    """A folder in which a step is played. A tool that is called must be called as `known` says, to the last word, and
    does what stands there, a text for the shell. Any other call ends with 97. The folder is `<place>` in a call.

    Python is a tool too when `known` has a call of it: what starts the program under test is then the real one."""

    def __init__(self, place):
        self.place, self.temp, self.log = place, place / "temp", place / "calls"

    def stand_in(self, known):
        tools = self.place / "tools"
        shutil.rmtree(tools, ignore_errors=True)
        tools.mkdir()
        cases = "\n".join(f"  {shlex.quote(call)}) {does or ':'} ;;" for call, does in known.items())
        body = f"""#!{BASH}
call="${{0##*/}} $*" place={shlex.quote(str(self.place))}
call="${{call//"$place"/"<place>"}}"
case "$call" in "python3 -I "*ci_start.py" "*ci_silence.py" "*) exec {sys.executable} "$@" ;; esac
printf '%s\\n' "$call" >> {self.log}
case "$call" in
{cases}
  *) echo "nobody knows this call: $call" >&2; exit 97 ;;
esac
"""
        for tool in {call.split()[0] for call in known}:
            (tools / tool).write_text(body)
            (tools / tool).chmod(0o755)
        return f"{tools}:{os.environ['PATH']}"

    def run(self, command, known, cwd=None, **env):
        """How the command ends, whether it says that nobody answered, the calls that it made, and what it wrote of its
        errors. Each run has a new RUNNER_TEMP, `temp`, where the files are too that a step writes for the runner."""
        shutil.rmtree(self.temp, ignore_errors=True)
        self.temp.mkdir()
        self.log.write_text("")
        given = {key: value for key, value in os.environ.items() if not key.startswith(("GITHUB_", "GIT_"))}
        given |= {"PATH": self.stand_in(known), "RUNNER_TEMP": str(self.temp), "GH_TOKEN": "t"}
        given |= {f"GITHUB_{name}": str(self.temp / name) for name in ("OUTPUT", "ENV", "PATH", "STEP_SUMMARY")}
        done = subprocess.run(command, cwd=cwd or self.place, env=given | env, capture_output=True, text=True)
        said = SILENCE in [*done.stdout.splitlines(), *done.stderr.splitlines()]
        return done.returncode, said, self.log.read_text().splitlines(), done.stderr


def shell(text):
    """How GitHub starts a step of bash in these workflows.
    source: https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax#jobsjob_idstepsshell"""
    return [BASH, "--noprofile", "--norc", "-eo", "pipefail", "-c", text]


class Plays(unittest.TestCase):
    def setUp(self):
        self.place = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        self.played = Played(self.place)

    def holds(self, command, calls, does=None, **how):
        """`calls`: each call of the command in order, `asks: ` before the ones that only ask. `does`: what a call does
        that is not nothing. One that ends with a code of its own is a question, and no is an answer to it."""
        does, plain = does or {}, [call.removeprefix(ASK) for call in calls]
        good = {call: does.get(call, "") for call in plain}
        code, said, made, why = self.played.run(command, good, **how)
        self.assertEqual((code, said, made), (0, False, plain), why)
        for index, call in enumerate(plain):
            asks, words = calls[index] != call, SAID.get(call.split()[0], SAID["git"])
            if good[call].startswith("exit "):
                continue
            for text, silent in zip(words, (asks, False)):
                with self.subTest(call, says=text):
                    code, said, made, why = self.played.run(command, good | {call: failing(text)}, **how)
                    self.assertEqual((code != 0, said, made), (True, silent, plain[: index + 1]), why)
                    if asks:
                        self.assertIn(text, why)
