"""Run a command that asks a service for something, and say so when it failed because none answered (ADR-0061, point 8).

    python3 -I scripts/ci_start.py scripts/ci_silence.py COMMAND [ARGUMENT...]

The command has the input, the output and the exit code of this program. What it writes of its errors is passed on as it
comes, and read when it failed: one that was refused fails for what it asked, and after one that got no answer comes the
line SILENCE, for which job-retry.yml runs the job again. ci_github.py has the texts and tells the two apart.

The command only asks. What a build or a test writes can hold any text, and its failure is that of the change, so none
is started here. One command does both, `cargo install` of a tool that the change does not name: it says by itself of a
crate that does not compile, and that is read before all else. What may be asked twice is for the caller to know: the
job does everything again.

The line goes where the errors go: a step can keep the output of its command for itself, and GitHub reads both.
source: https://github.com/actions/runner, src/Runner.Worker/Handlers/ScriptHandler.cs, an OutputManager for each
"""

from __future__ import annotations

from pathlib import Path
import shutil
import subprocess
import sys
from typing import IO

from ci_github import SILENCE, no_service, silent

# The exit code of a command that is not there, of one that cannot be started, and what is added to the number of the
# signal that ended one. Python gives that number negated, and the system keeps the last eight bits alone of a code.
# source: https://pubs.opengroup.org/onlinepubs/9799919799/utilities/V3_chap02.html, 2.8.2 Exit Status for Commands, for
# the first two; https://www.gnu.org/software/bash/manual/html_node/Exit-Status.html, for the three
NOT_THERE = 127
NOT_STARTED = 126
BY_SIGNAL = 128


def passed_on(errors: IO[bytes]) -> str:
    """What the command writes of its errors, once it is written here."""
    said = bytearray()
    while line := errors.readline():
        sys.stderr.buffer.write(line)
        sys.stderr.flush()
        said += line
    return said.decode("utf-8", errors="replace")


def run(*command: str) -> int:
    """The exit code of the command, as a shell gives it. Who speaks decides how it is read: `gh api` marks what GitHub
    said, so all else that it writes is a silence. The other commands of gh have errors of their own, as when a release
    is there. One that did not start asked nothing."""
    # source: https://docs.python.org/3/library/subprocess.html#subprocess.Popen. On Windows a name alone finds an .exe
    # and no .cmd, which npm is.
    program = shutil.which(command[0]) or command[0]
    try:
        started = subprocess.Popen([program, *command[1:]], stderr=subprocess.PIPE)
    except OSError as error:
        print(f"{command[0]}: {error.strerror}", file=sys.stderr)
        return NOT_THERE if isinstance(error, FileNotFoundError) else NOT_STARTED
    with started:
        said = passed_on(started.stderr)
    code = started.returncode
    unanswered = silent if (Path(program).stem, *command[1:2]) == ("gh", "api") else no_service
    if code and unanswered(said):
        # GitHub reads a command at the start of a line.
        print("" if said.endswith("\n") else "\n", SILENCE, sep="", file=sys.stderr, flush=True)
    return code if code >= 0 else BY_SIGNAL - code


def main(*command: str) -> int:
    if not command:
        print("usage: ci_silence.py COMMAND [ARGUMENT...]", file=sys.stderr)
        return 2
    return run(*command)
