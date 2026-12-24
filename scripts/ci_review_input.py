#!/usr/bin/env python3
"""Write what a Claude review reads of a pull request, as data, without checking anything of it out (ADR-0065).

Runs from the checkout of the default branch's commit, in the job `input` of claude-review.yml and of
claude-security-review.yml, before any model, with the job's read token and no other secret. The reviewer has no
shell and works in the default branch's checkout: the pull request reaches it only through the files this script
writes under `review-input/`.

  pull.md      the title and the description of the pull request
  pr.diff      the diff of the pull request from the commit GitHub starts it at, whole
  files.txt    the paths it changes, one per line
  binary.txt   the files with bytes that are no text, and what the diff has of each (ci_review_shown.py)
  pins.txt     every pin of an action that the diff adds, and which commit GitHub names for its version (ADR-0063)
  since.diff   on a later review: what the last one has not read, whole
  parts/       what each session answers for: its diff, its files, its earlier Blockers (ci_review_parts.py)
  head/        with HEAD_FILES=1: the pull request's version of each file it adds or changes

A pull request of any size is given whole, and the work is divided: one session answers for each part. A first review
is divided over the whole diff. A later one is divided over what the last one has not read (ADR-1119), and answers for
the Blockers it left open, which it is given as data (ci_review_later.py). When that cannot be known (no result of the
last review, a commit git no longer holds, the same head asked again), it is the whole diff again, and the job says why.

The diff is held against the list of the files GitHub gives for the pull request. A file that only one of the two has
is a cut, said to the job in `complete` and `cut` in fixed words and numbers: no path, no byte a pull request chose.
So is a file nobody can be shown. The job that publishes renders `block` for a cut, whatever the reviewers answered, so
an author obtains no approval of what was not read. GitHub's list stops at 3,000 files: past them it is held to be in
the diff, which has no such end.

A file of the head is never written under its own name. Claude Code loads some files by their name (CLAUDE.md, a
.claude directory, .mcp.json), wherever in its working directory they sit. So the names are made here, `head/0001`,
`head/0002`, …, and `head/index.json` says which path each holds. A binary is given as its bytes. A file the pull
request removes has no version at the head, and a submodule is a commit of another repository: the index says so.

The head is the commit GitHub gave in the event (HEAD_SHA). It is read again after the diff is written: a pull request
whose head moved meanwhile fails this step, and its new head has its own run.

A pull request that leaves a terminal control character (ESC, or a C1 control such as CSI U+009B) in a line of its diff,
in a file name, in its description or in a text file of its head is refused: nothing of it is given and `refused=true`
tells the job to run no model. The publisher renders `block`. One that takes such a character out is given
(ci_review_shown.py).

A failure of `gh` or of `git` exits non-zero with one named line, `CI_REVIEW_GH_FAILED` or `CI_REVIEW_GIT_FAILED`, its
exit code and no byte of its output. Taken from cdeust/architect-os scripts/ci_review_input.py. What differs: the
later review, and no copy of a policy, since the bar of this repository is in the files of the default branch the
session works in. Only the standard library.

Sources: https://docs.github.com/en/rest/pulls/pulls#get-a-pull-request
https://docs.github.com/en/rest/pulls/pulls#list-pull-requests-files
https://docs.github.com/en/rest/commits/commits#compare-two-commits
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from collections.abc import Callable
from pathlib import Path
from typing import Any, NamedTuple

import ci_action_pins as pins_module
import ci_review_decisions as decisions
import ci_review_git as git_module
import ci_review_later as later_module
import ci_review_parts as parts_module
import ci_review_runs as runs_module
import ci_review_shown as shown_module
from ci_github import SILENCE, silent

Failed, Git = git_module.Failed, git_module.Git
controls, on_a_line = shown_module.controls, shown_module.on_a_line
Gh = Callable[[list[str]], bytes]

SHA = runs_module.SHA
PER_PAGE = runs_module.PER_PAGE
# source: "Responses include a maximum of 3000 files"
# (https://docs.github.com/en/rest/pulls/pulls#list-pull-requests-files): a list that long may not be the whole one.
MAX_LISTED_FILES = 3000
REMOVED = "removed by the pull request: no version at the head"
SUBMODULE = "a submodule: a commit of another repository, named in the diff"
STATUS = {"A": "added", "D": "removed", "M": "modified", "R": "renamed", "T": "changed"}
# The cut said for a pull request that carries terminal control bytes, in the publisher's alphabet; and the one line
# given in place of its diff.
ESCAPES = "the pull request carries terminal control bytes; strip them; no review was made"
REFUSED_DIFF = b"# REFUSED: the pull request carries terminal control bytes; nothing of it is given.\n"
# source: operational bound on one `gh api` call, far above its usual second. A fetch has the limit of its job.
GH_TIMEOUT_SECONDS = 120


class Refused(Exception):
    """The pull request carries terminal control bytes: nothing of it is given."""


class Written(NamedTuple):
    """The input that was written: the commit its diff starts at, how many parts it has, what was cut, nothing when it
    is the whole pull request, what the reviews before left, and what the sessions are shown of each file, for the
    next review."""

    base: str
    parts: int
    cuts: dict[str, str]
    last: Any
    files: list[dict[str, Any]]


def binary(data: bytes) -> bool:
    try:
        data.decode("utf-8")
    except UnicodeDecodeError:
        return True
    return False


def gh_api(args: list[str]) -> bytes:
    try:
        done = subprocess.run(["gh", "api", *args], capture_output=True, timeout=GH_TIMEOUT_SECONDS)
    except (OSError, subprocess.TimeoutExpired) as failed:
        raise Failed("gh", -1, answered=isinstance(failed, OSError)) from None
    if done.returncode != 0:
        raise Failed("gh", done.returncode, answered=not silent(done.stderr.decode("utf-8", errors="replace")))
    return done.stdout


def base_of(gh: Gh, repo: str, pr: int, head: str) -> str:
    """The commit of the default branch GitHub compares the pull request with. Its head and the branch it goes to can
    change at any time, and a review of another change would be read as one of this: then nothing is written."""
    now, branch, base = gh([f"repos/{repo}/pulls/{pr}", "--jq", ".head.sha, .base.ref, .base.sha"]).decode().split()
    if now != head:
        raise SystemExit("the head of the pull request is not, or no longer, the commit this review was asked for")
    if branch != runs_module.MAIN:
        raise SystemExit("the pull request does not go, or no longer goes, to the default branch")
    return base


def described(gh: Gh, repo: str, pr: int) -> str:
    """The title and the description of the pull request: the review holds their statements against the files."""
    text = gh([f"repos/{repo}/pulls/{pr}", "--jq", '"# \\(.title)\\n\\n\\(.body // "")"']).decode("utf-8")
    return text.rstrip("\n") + "\n"


def merge_base(gh: Gh, repo: str, base: str, head: str) -> str:
    """Where the head left its base, as GitHub finds it: the diff of a pull request starts there."""
    found = gh([f"repos/{repo}/compare/{base}...{head}?per_page=1", "--jq", ".merge_base_commit.sha"]).decode().strip()
    if not SHA.fullmatch(found):
        raise SystemExit("the comparison of the pull request does not have the documented shape")
    return found


def listed_files(gh: Gh, repo: str, pr: int) -> list[dict]:
    text = gh(
        [
            f"repos/{repo}/pulls/{pr}/files?per_page={PER_PAGE}",
            "--paginate",
            "--jq",
            ".[] | {filename, previous_filename}",
        ]
    ).decode()
    # A path can hold U+2028. jq writes it as it is, and splitlines() would end a line there.
    files = [json.loads(line) for line in text.split("\n") if line.strip()]
    if any(not isinstance(file, dict) or not isinstance(file.get("filename"), str) for file in files):
        raise SystemExit("the files of the pull request do not have the documented shape")
    return files


def differing(listed: list[dict], changes: list[Any]) -> int:
    """How many paths only one of the two has: the list of GitHub, or the diff."""
    said = {name for file in listed for name in (file["filename"], file.get("previous_filename")) if name}
    held = shown_module.paths(changes)
    return len(said - held if len(listed) >= MAX_LISTED_FILES else said ^ held)


def write_head(git: Any, changes: list[Any], out: Path) -> None:
    """The head version of each file the pull request leaves in the tree, under a name made here; the index."""
    out.mkdir()
    index = []
    kept = [change for change in changes if change.status != "D" and change.mode != git_module.SUBMODULE_MODE]
    contents = git.blobs([change.blob for change in kept])
    names = {change: f"{number:04d}" for number, change in enumerate(kept, start=1)}
    for change in changes:
        entry = {"path": change.path, "status": STATUS[change.status]}
        if change not in names:
            index.append({**entry, "file": None, "why": REMOVED if change.status == "D" else SUBMODULE})
            continue
        content = contents[change.blob]
        if not binary(content) and controls(content.decode("utf-8")):
            raise Refused()
        (out / names[change]).write_bytes(content)
        index.append({**entry, "file": f"review-input/head/{names[change]}", "why": None})
    (out / "index.json").write_text(json.dumps(index, indent=1) + "\n", encoding="utf-8")


def asked_with(gh: Gh) -> Callable[[str], tuple[str | None, str]]:
    """How the job asks GitHub for the commit of a version: no answer is said, and stops nothing here."""

    def ask(path: str) -> tuple[str | None, str]:
        try:
            commit = gh([path, "--jq", ".sha"]).decode().strip()
        except Failed as failed:
            return None, f"gh exited {failed.code}"
        return (commit, "") if SHA.fullmatch(commit) else (None, "the answer is no commit")

    return ask


def pinned(gh: Gh, whole: Any) -> str:
    """What GitHub says of each pin that the diff adds to a workflow or an action, one line for each. The reviewer has
    no network, and a pin says what version it is of without anything that shows it."""
    commits, told = pins_module.Commits(asked_with(gh)), []
    for change, section in zip(whole.changes, whole.sections):
        if not change.path.startswith(".github/"):
            continue
        for line in (line[1:].decode("utf-8", errors="replace") for line in section.split(b"\n") if line[:1] == b"+"):
            pin, unread = pins_module.pin_of(line), pins_module.unread(line)
            if pin:
                told.append(f"{commits.says(pin)}: {on_a_line(change.path)}: {pin.action}: {commits.words(pin)}\n")
            elif unread:
                told.append(f"unknown: {on_a_line(change.path)}: {on_a_line(unread)}: names no version to ask for\n")
    return "".join(dict.fromkeys(told))


def write_diff(whole: Any, last: Any, out: Path) -> int:
    """The whole diff, the list of its files and what is no text among them, what is left to read, then the parts."""
    given = last.left or whole
    names = {change.path: on_a_line(change.path) for change in (*whole.changes, *given.changes)}
    (out / "files.txt").write_text("".join(names[c.path] + "\n" for c in whole.changes), encoding="utf-8")
    (out / "binary.txt").write_text(shown_module.listed(whole), encoding="utf-8")
    (out / "pr.diff").write_bytes(parts_module.told(parts_module.readable(b"".join(whole.sections))))
    if last.left is not None:
        (out / "since.diff").write_bytes(parts_module.told(parts_module.readable(b"".join(last.left.sections))))
    files = [(change.path, section) for change, section in zip(given.changes, given.sections)]
    return parts_module.write(files, names, last, out)


def refuse(out: Path, base: str, last: Any) -> Written:
    """Nothing of the pull request stays in the input: the fixed line, no file of the head; the cut that says why."""
    for name in ("head", "parts"):
        for file in (out / name).glob("*"):
            file.unlink()
        if (out / name).is_dir():
            (out / name).rmdir()
    for name in ("pull.md", "pins.txt", "binary.txt", "since.diff"):
        (out / name).unlink(missing_ok=True)
    (out / "pr.diff").write_bytes(REFUSED_DIFF)
    (out / "files.txt").write_text("", encoding="utf-8")
    print(f"::error title=Claude review input::CI_REVIEW_DIFF_HAS_TERMINAL_ESCAPES: {ESCAPES}")
    return Written(base, 0, {"controls_found": ESCAPES}, last, [])


class Read(NamedTuple):
    """What was read of a pull request, before anything of it is written."""

    git: Any
    base: str
    whole: Any
    last: Any


def read_pull(gh: Gh, git: Any, env, tip: str) -> Read:
    """Reads the pull request into this commit of the default branch, and what the last review left of it."""
    repo, head = env["GH_REPO"], env["HEAD_SHA"]
    base = merge_base(gh, repo, tip, head)
    git.fetch(env["GITHUB_SERVER_URL"], repo, env["GH_TOKEN"], [base, head])
    whole = shown_module.compared(git, base, head)
    return Read(git, base, whole, later_module.later(gh, git, env, whole))


def write_pull(gh: Gh, env, read: Read, out: Path) -> Written:
    """Writes the pull request that was read, in parts; nothing of it when it carries a terminal control."""
    repo, pr = env["GH_REPO"], int(env["PR"])
    git, base, whole, last = read
    if last.why:
        print(f"::notice title=Claude review input::{last.why}")
    listed, description = listed_files(gh, repo, pr), described(gh, repo, pr)
    if not shown_module.clean(whole.changes, whole.sections) or controls(description):
        return refuse(out, base, last)
    (out / "pull.md").write_bytes(parts_module.readable(description.encode()))
    (out / "pins.txt").write_bytes(parts_module.readable(pinned(gh, whole).encode()))
    parts = write_diff(whole, last, out)
    if env.get("HEAD_FILES") == "1":
        try:
            write_head(git, whole.changes, out / "head")
        except Refused:
            return refuse(out, base, last)
    cuts = {"files_shown": shown_module.unread(whole)}
    count = differing(listed, whole.changes)
    if count:
        cuts["lists_agree"] = f"the diff and the list of github differ in {count} file{'s' if count > 1 else ''}"
    said_cuts = {fact: cut for fact, cut in cuts.items() if cut}
    return Written(base, parts, said_cuts, last, later_module.recorded(whole, last.left))


def write_input(gh: Gh, env, out: Path) -> Written:
    """Writes the input; says how many parts it has and what was cut of the pull request."""
    repo, head = env["GH_REPO"], env["HEAD_SHA"]
    if not env["PR"].isdigit() or not SHA.fullmatch(head):
        raise SystemExit("PR is not a number or HEAD_SHA is not a commit")
    out.mkdir()
    tip = base_of(gh, repo, int(env["PR"]), head)
    with tempfile.TemporaryDirectory() as scratch:
        written = write_pull(gh, env, read_pull(gh, Git(Path(scratch)), env, tip), out)
    base_of(gh, repo, int(env["PR"]), head)
    return written


def said(written: Written) -> dict[str, str]:
    """What the job is told of the input: the commit its diff starts at, whether it is whole, what was cut, its
    parts."""
    refused = "controls_found" in written.cuts
    whole = decisions.complete(
        lists_agree="lists_agree" not in written.cuts,
        files_shown="files_shown" not in written.cuts,
        controls_found=refused,
    )
    return {
        "base": written.base,
        "complete": "true" if whole else "false",
        "cut": "; ".join(written.cuts.values()),
        "refused": "true" if refused else "false",
        "parts": json.dumps(list(range(1, written.parts + 1))),
    }


def main() -> int:
    """Writes the input, then says to the job whether it is the whole pull request; a cut is no failure of this step."""
    output = runs_module.output_file(os.environ)
    try:
        written = write_input(gh_api, os.environ, Path("review-input"))
    except Failed as failed:
        name = f"CI_REVIEW_{failed.program.upper()}_FAILED"
        print(f"::error title=Claude review input::{name}: {failed.program} exited {failed.code}")
        if not failed.answered:
            print(SILENCE)
        return 1
    # The publisher answers for every earlier Blocker, says which reviews this one answers for and which are lost, and
    # hands on what the sessions are shown of each file. It is given all of it, apart from what they read.
    Path("review-earlier").mkdir()
    before = written.last.before
    for name, value in (("earlier", before.blockers), ("reviews", before.named()), ("files", written.files)):
        Path(f"review-earlier/{name}.json").write_text(json.dumps(value) + "\n", encoding="utf-8")
    told = said(written)
    with open(output, "a", encoding="utf-8") as handle:
        handle.writelines(f"{key}={value}\n" for key, value in told.items())
    if told["cut"]:
        note = f"review input incomplete: {told['cut']}"
        print(f"::notice title=Claude review input::{note}")
        summary = os.environ.get("GITHUB_STEP_SUMMARY")
        if summary:
            with open(summary, "a", encoding="utf-8") as handle:
                handle.write(note + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
