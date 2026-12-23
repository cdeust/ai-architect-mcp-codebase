#!/usr/bin/env python3
"""Write what a Claude review reads of a pull request, as data, without checking anything of it out (ADR-0064).

Runs from the checkout of the default branch's commit, in the job `input` of claude-review.yml and of
claude-security-review.yml, before any model, with the job's read token and no other secret. The reviewer has no
shell and works in the default branch's checkout: the pull request reaches it only through the files this script
writes under `review-input/`.

  pull.md      the title and the description of the pull request
  pr.diff      the diff of the pull request as GitHub presents it, whole
  files.txt    the paths it changes, one per line
  since.diff   on a later review: what was pushed since the commit the last one read, whole
  parts/       what each session answers for: its diff, its files, its earlier Blockers (ci_review_parts.py)
  head/        with HEAD_FILES=1: the pull request's version of each file it adds or changes

A pull request of any size is given whole, and the work is divided: one session answers for each part. A first review
is divided over the whole diff. A later one is divided over what was pushed since the last review (ADR-1119), and
answers for the Blockers it left open, which it is given as data (ci_review_earlier.py). When that cannot be known (no
result of the last review, a commit git no longer holds, the same head asked again), it is the whole diff again, and
the job says why. The diff since the last review holds the files the pull request changes, or changed at that commit:
a merge of the default branch brings nothing to it but in those.

The diff is held against the list of the files GitHub gives for the pull request. A file that only one of the two has
is a cut, said to the job in `complete` and `cut` in fixed words and numbers: no path, no byte a pull request chose.
The job that publishes renders `block` for a cut, whatever the reviewers answered, so an author obtains no approval of
what was not read. That list stops at 3,000 files: past them it is held to be in the diff, which has no such end.

A file of the head is never written under its own name. Claude Code loads some files by their name (CLAUDE.md, a
.claude directory, .mcp.json), wherever in its working directory they sit. So the names are made here, `head/0001`,
`head/0002`, …, and `head/index.json` says which path each holds. A binary is given as its bytes. A file the pull
request removes has no version at the head, and a submodule is a commit of another repository: the index says so.

The head is the commit GitHub gave in the event (HEAD_SHA). It is read again after the diff is written: a pull request
whose head moved meanwhile fails this step, and its new head has its own run.

A pull request that carries a terminal control character (ESC, or a C1 control such as CSI U+009B) in its diff, in a
file name, in its description or in a text file of its head is refused: nothing of it is given and `refused=true` tells
the job to run no model. The publisher renders `block`.

A failure of `gh` or of `git` exits non-zero with one named line, `CI_REVIEW_GH_FAILED` or `CI_REVIEW_GIT_FAILED`, its
exit code and no byte of its output. Taken from cdeust/architect-os scripts/ci_review_input.py. What differs: the
later review, and no copy of a policy, since the bar of this repository is in the files of the default branch the
session works in. Only the standard library.

Sources: https://docs.github.com/en/rest/pulls/pulls#get-a-pull-request
https://docs.github.com/en/rest/pulls/pulls#list-pull-requests-files
https://docs.github.com/en/rest/commits/commits#compare-two-commits
"""

from __future__ import annotations

import importlib.util
import json
import os
import subprocess
import sys
import tempfile
from collections.abc import Callable
from pathlib import Path
from typing import Any, NamedTuple


def _beside(name: str) -> Any:
    """Python runs this file with -I, which keeps its directory off the import path: a file beside it is loaded by
    its path."""
    spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(f"{name}.py"))
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module  # a dataclass or a NamedTuple looks its module up by name
    spec.loader.exec_module(module)
    return module


decisions = _beside("ci_review_decisions")
runs_module = _beside("ci_review_runs")
git_module = _beside("ci_review_git")
parts_module = _beside("ci_review_parts")
earlier_module = _beside("ci_review_earlier")

Change, Failed, Git = git_module.Change, git_module.Failed, git_module.Git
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
# Why a later review reads the whole pull request again, by the fact of `decisions.scope` that does not hold.
WHOLE_AGAIN = {
    "result_whole": "the last review kept no result of a review of the whole pull request",
    "pushed_known": "git does not give what was pushed since the last review",
    "head_moved": "this head is the one the last review read",
}
# The characters that start a terminal control: ESC, and the C1 controls U+0080 to U+009F, the one-character forms
# of ESC Fe (CSI U+009B, OSC U+009D, DCS U+0090, ...), which a terminal may act on too.
# source: ECMA-48 (5th edition, 1991), 5.3 "Control functions" and 8.3, the C1 set; Unicode, General Category Cc.
# They are looked for as characters of the text, never as bytes: the byte 0x9B occurs inside ordinary UTF-8
# characters (ě, ś, ⚛, much CJK), which are no control.
CONTROL = frozenset(["\x1b", *(chr(code) for code in range(0x80, 0xA0))])
# source: operational bound on one `gh api` call, far above its usual second. A fetch has the limit of its job.
GH_TIMEOUT_SECONDS = 120


class Refused(Exception):
    """The pull request carries terminal control bytes: nothing of it is given."""


class Compared(NamedTuple):
    """Two commits compared: the files that differ, and their diff."""

    changes: list[Any]
    diff: bytes


class Later(NamedTuple):
    """What the last review left: the Blockers still open, and what was pushed since; None for the whole again."""

    blockers: list[dict[str, Any]]
    pushed: Compared | None
    why: str


class Written(NamedTuple):
    """How many parts the input has, and what was cut of the pull request, nothing when it is whole."""

    parts: int
    cuts: list[str]
    earlier: list[dict[str, Any]]


def controls(text: str) -> bool:
    """True when a text holds a character that starts a terminal control."""
    return not CONTROL.isdisjoint(text)


def binary(data: bytes) -> bool:
    try:
        data.decode("utf-8")
    except UnicodeDecodeError:
        return True
    return False


def gh_api(args: list[str]) -> bytes:
    try:
        done = subprocess.run(["gh", "api", *args], capture_output=True, timeout=GH_TIMEOUT_SECONDS)
    except (OSError, subprocess.TimeoutExpired):
        raise Failed("gh", -1) from None
    if done.returncode != 0:
        raise Failed("gh", done.returncode)
    return done.stdout


def pull_of(gh: Gh, repo: str, pr: int) -> tuple[str, str]:
    """The head of the pull request, and the commit of its base GitHub compares it with."""
    return tuple(gh([f"repos/{repo}/pulls/{pr}", "--jq", ".head.sha, .base.sha"]).decode().split())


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
    files = [json.loads(line) for line in text.splitlines() if line.strip()]
    if any(not isinstance(file, dict) or not isinstance(file.get("filename"), str) for file in files):
        raise SystemExit("the files of the pull request do not have the documented shape")
    return files


def paths(changes: list[Any]) -> set[str]:
    return {name for change in changes for name in (change.path, change.was)}


def differing(listed: list[dict], changes: list[Any]) -> int:
    """How many paths only one of the two has: the list of GitHub, or the diff."""
    said = {name for file in listed for name in (file["filename"], file.get("previous_filename")) if name}
    held = paths(changes)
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


def shown(path: str) -> str:
    """A path on one line; one that could be read as two lines, or as none, is given as JSON writes it."""
    return path if path.isprintable() else json.dumps(path)


def compared(git: Any, base: str, head: str) -> Compared:
    return Compared(git.changes(base, head), git.diff(base, head))


def clean(found: Compared) -> bool:
    """Whether no name and no line of it starts a terminal control. A name is looked at as it is: the diff shows a
    control byte of a name as an escape of printable characters."""
    names = paths(found.changes)
    return not any(map(controls, names)) and not controls(git_module.text_of(found.diff))


def pushed_since(gh: Gh, git: Any, env, whole: Compared, base: str) -> Compared | None:
    """What was pushed after the commit of the last review, of the files the pull request changes now or changed then;
    None when git or GitHub does not hold that commit any more, or when it cannot be shown."""
    repo, reviewed, head = env["GH_REPO"], env["REVIEWED_SHA"], env["HEAD_SHA"]
    try:
        then = merge_base(gh, repo, base, reviewed)
        git.fetch(env["GITHUB_SERVER_URL"], repo, env["GH_TOKEN"], [then, reviewed])
    except Failed:
        return None
    found = compared(git, reviewed, head)
    ours = paths(whole.changes) | paths(git.changes(then, reviewed))
    kept = [
        (change, section)
        for change, section in zip(found.changes, git_module.sections(found.diff, found.changes))
        if not ours.isdisjoint((change.path, change.was))
    ]
    pushed = Compared([change for change, _ in kept], b"".join(section for _, section in kept))
    return pushed if clean(pushed) else None


def later(gh: Gh, git: Any, env, whole: Compared, base: str) -> Later:
    """What this review takes from the one before it."""
    reviewed, run = env.get("REVIEWED_SHA", ""), env.get("REVIEWED_RUN", "")
    if not reviewed:
        return Later([], None, "")
    if not SHA.fullmatch(reviewed) or not run.isdigit():
        raise SystemExit("REVIEWED_SHA is not a commit or REVIEWED_RUN is not a run")
    result = earlier_module.read(gh, env["GH_REPO"], run, reviewed)
    moved = reviewed != env["HEAD_SHA"]
    pushed = pushed_since(gh, git, env, whole, base) if moved else None
    facts = {
        "result_whole": result is not None and result["complete"],
        "pushed_known": pushed is not None or not moved,  # nothing was pushed, and that is known
        "head_moved": moved,
    }
    blockers = [{"id": rank, **blocker} for rank, blocker in enumerate(result["blockers"], 1)] if result else []
    if decisions.scope(**facts) == decisions.SINCE:
        return Later(blockers, pushed, "")
    missing = "; ".join(WHOLE_AGAIN[name] for name, holds in facts.items() if not holds)
    return Later(blockers, None, f"the whole pull request is read again: {missing}")


def write_diff(whole: Compared, last: Later, env, out: Path) -> int:
    """The whole diff and the list of its files, what was pushed since the last review, then the parts."""
    names = {change.path: shown(change.path) for found in (whole, last.pushed) if found for change in found.changes}
    (out / "files.txt").write_text("".join(names[c.path] + "\n" for c in whole.changes), encoding="utf-8")
    (out / "pr.diff").write_bytes(whole.diff)
    if last.pushed is not None:
        (out / "since.diff").write_bytes(last.pushed.diff)
    given = last.pushed or whole
    files = [(c.path, section) for c, section in zip(given.changes, git_module.sections(given.diff, given.changes))]
    since = env["REVIEWED_SHA"] if last.pushed is not None else ""
    return parts_module.write(files, names, out, since, last.blockers)


def refuse(out: Path, blockers: list[dict[str, Any]]) -> Written:
    """Nothing of the pull request stays in the input: the fixed line, no file of the head; the cut that says why."""
    (out / "pull.md").unlink(missing_ok=True)
    for name in ("head", "parts"):
        for file in (out / name).glob("*"):
            file.unlink()
        if (out / name).is_dir():
            (out / name).rmdir()
    (out / "since.diff").unlink(missing_ok=True)
    (out / "pr.diff").write_bytes(REFUSED_DIFF)
    (out / "files.txt").write_text("", encoding="utf-8")
    print(f"::error title=Claude review input::CI_REVIEW_DIFF_HAS_TERMINAL_ESCAPES: {ESCAPES}")
    return Written(0, [ESCAPES], blockers)


def write_pull(gh: Gh, git: Any, env, out: Path) -> Written:
    """Writes the pull request, in parts; nothing of it when it carries a terminal control."""
    repo, head, pr = env["GH_REPO"], env["HEAD_SHA"], int(env["PR"])
    listed = listed_files(gh, repo, pr)
    target = pull_of(gh, repo, pr)[1]
    base = merge_base(gh, repo, target, head)
    git.fetch(env["GITHUB_SERVER_URL"], repo, env["GH_TOKEN"], [base, head])
    whole = compared(git, base, head)
    last = later(gh, git, env, whole, target)
    if last.why:
        print(f"::notice title=Claude review input::{last.why}")
    description = described(gh, repo, pr)
    if not clean(whole) or controls(description):
        return refuse(out, last.blockers)
    (out / "pull.md").write_text(description, encoding="utf-8")
    parts = write_diff(whole, last, env, out)
    if env.get("HEAD_FILES") == "1":
        try:
            write_head(git, whole.changes, out / "head")
        except Refused:
            return refuse(out, last.blockers)
    count = differing(listed, whole.changes)
    files = f"{count} file{'s' if count > 1 else ''}"
    return Written(parts, [f"the diff and the list of github differ in {files}"] if count else [], last.blockers)


def write_input(gh: Gh, env, out: Path) -> Written:
    """Writes the input; says how many parts it has and what was cut of the pull request."""
    repo, head = env["GH_REPO"], env["HEAD_SHA"]
    if not env["PR"].isdigit() or not SHA.fullmatch(head):
        raise SystemExit("PR is not a number or HEAD_SHA is not a commit")
    out.mkdir()
    if pull_of(gh, repo, int(env["PR"]))[0] != head:
        raise SystemExit("the head of the pull request is no longer the commit this review was asked for")
    with tempfile.TemporaryDirectory() as scratch:
        written = write_pull(gh, Git(Path(scratch)), env, out)
    if pull_of(gh, repo, int(env["PR"]))[0] != head:
        raise SystemExit("the head of the pull request moved while its diff was written")
    return written


def said(written: Written) -> dict[str, str]:
    """What the job is told of the input: whether it is whole, what was cut, and its parts."""
    refused = written.cuts == [ESCAPES]
    whole = decisions.complete(lists_agree=refused or not written.cuts, controls_found=refused)
    return {
        "complete": "true" if whole else "false",
        "cut": "; ".join(written.cuts),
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
        return 1
    # The publisher answers for every earlier Blocker: it is given all of them, apart from what the sessions read.
    Path("review-earlier").mkdir()
    Path("review-earlier/earlier.json").write_text(json.dumps(written.earlier) + "\n", encoding="utf-8")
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
