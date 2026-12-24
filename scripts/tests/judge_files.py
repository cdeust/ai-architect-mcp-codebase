"""The files that a merge by the resolver depends on, found in the workflows and in the programs that they start.

Nothing here is a list to keep: a workflow says which it calls, listens to and starts, a program says which it loads.
"""

from pathlib import Path
import ast
import posixpath
import re
import subprocess

import yaml

ROOT = Path(__file__).resolve().parents[2]
WORKFLOWS = ".github/workflows/"
# The one workflow GitHub starts to merge a pull request; every other one is reached from it.
MERGES = WORKFLOWS + "pipeline-after-merge.yml"
# source: https://code.claude.com/docs/en/settings, the project settings, and .../memory, the project's CLAUDE.md:
# Claude Code reads both in its working directory, which is a checkout of the default branch, without being told.
# AGENTS.md is read in the place of an absent CLAUDE.md, or beside it by an option (its version 2.1.357).
READ_BY_CLAUDE_CODE = {"CLAUDE.md", "AGENTS.md", ".claude/settings.json"}
DOCUMENTS = (".md", ".txt")
LISTS = {"JUDGES", "MEMORY"}  # where the resolver keeps the names it holds
# Named by them, and holding no merge: why, for each.
HELD_BY_THE_PROOF = "scripts/proof_inputs.py, which is held, refuses any other text of it: a change of one changes both"
ASIDE = {
    "ci.json": "the tests of a pull request, which a pull request may change for itself; the two lists that the resolver "
    "reads in it are compared by their value",
    "manifest.json": "the name that the record of a proof has too: nothing here reads the one of the repository",
    "rattle/.bazelversion": HELD_BY_THE_PROOF,
    "rattle/MODULE.bazel": HELD_BY_THE_PROOF,
    "rattle/MODULE.bazel.lock": HELD_BY_THE_PROOF,
    "rattle/decision_table/specs/Lib.antt": HELD_BY_THE_PROOF,
}
# Of a workflow with one of these jobs, those that merge or say that the merge may be made. The others test, or write
# with a key of the repository, and those that write are read as well.
DECIDING = ("resolve", "proof", "merge")


def tracked():
    done = subprocess.run(["git", "ls-files", "-z"], cwd=ROOT, capture_output=True, check=True)
    return set(done.stdout.decode().split("\0")) - {""}


def strings(value):
    """Every string of a YAML document, its keys left out. A comment is none of them."""
    if isinstance(value, dict):
        value = value.values()
    if isinstance(value, str):
        yield value
    elif hasattr(value, "__iter__"):
        for one in value:
            yield from strings(one)


def workflow(path):
    document = yaml.safe_load((ROOT / path).read_text())
    return document, document.get("on", document.get(True))


def listens(path):
    """The names of the workflows whose completion starts this one."""
    wakes = workflow(path)[1]
    return set(wakes["workflow_run"]["workflows"]) if "workflow_run" in wakes else set()


def writes(job):
    """Whether a job has a permission to write of its own."""
    return "write" in strings(job.get("permissions", {}))


def runs_the_model(path):
    return any("anthropics/claude-code-action@" in text for text in strings(workflow(path)[0]))


def heard(files):
    """The workflows whose completion wakes the merge: the tests of a pull request, and its review. With them the
    security review, whose word is for whoever merges, and what asks for the reviews."""
    flows = {path for path in files if path.startswith(WORKFLOWS) and path.endswith((".yml", ".yaml"))}
    # Claude also answers a comment that names it (claude.yml). Nobody waits for that before a merge.
    found, names = {path for path in flows if runs_the_model(path) and listens(path)}, listens(MERGES)
    named = {path: workflow(path)[0].get("name") for path in flows}
    while more := {path for path in flows - found if named[path] in names.union(*map(listens, found))}:
        found |= more
    return found


def in_text(text, files):
    """The files of the repository that a command or a prompt names by their whole path, outside of a comment.

    A Python program written in the text is read as a program: what its docstrings speak of is not what it reads."""
    said, *programs = re.split(r"<<'PY'\n(.*?)\nPY\b", text, flags=re.DOTALL)
    said = "\n".join([said, *programs[1::2]])
    said = "\n".join(line for line in said.splitlines() if not line.lstrip().startswith("#"))
    found = {word.removeprefix("./").rstrip(".") for word in re.findall(r"[\w./-]+", said)} & files
    return found.union(*(in_program("", program, files) for program in programs[::2]))


def assigned(node):
    return {target.id for target in node.targets if isinstance(target, ast.Name)}


def in_program(path, text, files):
    """The files a Python program names: what it imports, and each string or joined path that ends as a file does."""
    folder = path.rpartition("/")[0]
    words = set()
    program = ast.parse(text)
    # What the search is held against: a name of the list is no proof that something reads the file.
    program.body = [node for node in program.body if not (isinstance(node, ast.Assign) and LISTS & assigned(node))]
    for node in ast.walk(program):
        if isinstance(node, ast.Import):
            words |= {alias.name for alias in node.names}
        elif isinstance(node, ast.ImportFrom) and node.module:
            words.add(node.module)
        elif isinstance(node, ast.Constant) and isinstance(node.value, str):
            words.add(node.value)
        elif isinstance(node, ast.BinOp) and isinstance(node.op, ast.Div):
            # `HERE / "a" / "b"` is read from its end: the last part is the nearest to the top of the expression.
            parts = [part.value for part in ast.walk(node) if isinstance(part, ast.Constant)]
            end = "/" + "/".join(str(part) for part in reversed(parts))
            words |= {file for file in files if f"/{file}".endswith(end)}
    beside = {f"{folder}/{word}{end}" for word in words for end in ("", ".py")}
    # A decision is asked for by the name of its program, and read from the table of that name.
    beside |= {f"{folder}/decisions/{word}.tsv" for word in words}
    return (words | beside) & files


def in_document(path, files):
    """The documents a document names, by their path from the top of the repository or from its own folder."""
    words = re.findall(r"[\w./-]+", (ROOT / path).read_text())
    folder = path.rpartition("/")[0]
    named_here = {posixpath.normpath(posixpath.join(at, word.rstrip("."))) for word in words for at in ("", folder)}
    return {file for file in named_here & files if file.endswith(DOCUMENTS)}


def judges(aside=ASIDE):
    """Every file a merge by the resolver, or the review it reads, depends on. The documents a session is given or told
    to read send it to others, which hold rules too: those are followed one step, since the ones they name in turn are
    all the documentation. What else a document names, a program or a page of settings, is what it speaks of."""
    files = tracked() - set(aside)
    found, left = set(), {MERGES} | heard(files) | (READ_BY_CLAUDE_CODE & files)
    while left:
        path = left.pop()
        found.add(path)
        if path.startswith(WORKFLOWS):
            jobs = workflow(path)[0]["jobs"]
            decide = jobs.keys() & set(DECIDING)
            read = [job for name, job in jobs.items() if not decide or name in decide or writes(job)]
            left |= {file for text in strings(read) for file in in_text(text, files)} - found
        elif path.endswith(".py"):
            left |= in_program(path, (ROOT / path).read_text(), files) - found
    return found.union(*(in_document(path, files) for path in found if path.endswith(DOCUMENTS)))
