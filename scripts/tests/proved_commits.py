"""What GitHub says of the commits that a merge is about, for the tests of the resolver (ADR-0062)."""

import hashlib
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from ci_github import PostMergeError  # noqa: E402
from played_proof import lists_of  # noqa: E402
from proof_inputs import WORKFLOW  # noqa: E402

RULE, OTHER_RULE, TABLE = "rattle/first/src/main.rt", "rattle/second/src/main.rt", "scripts/decisions/first.tsv"
SERVER_TABLE, PINS, CODE = "src/decisions/second.tsv", "scripts/rattle-tools.json", "src/lib.rs"
FILES = (WORKFLOW, RULE, OTHER_RULE, TABLE, SERVER_TABLE, PINS, CODE)
BASE, TESTED = "0" * 39 + "b", "0" * 39 + "e"


def digest(text):
    return hashlib.sha1(text.encode()).hexdigest()


def rows_of(files):
    """The rows that GitHub gives for these files: their folders as well."""
    rows = [{"path": path, "mode": "100644", "type": "blob", "sha": digest(text)} for path, text in files.items()]
    for folder in sorted({str(it) for path in files for it in Path(path).parents if str(it) != "."}):
        below = sorted((path, text) for path, text in files.items() if path.startswith(f"{folder}/"))
        rows.append({"path": folder, "mode": "040000", "type": "tree", "sha": digest(repr(below))})
    return rows


class Commits:
    """The base of a proof, the commit that it proved, and main as each reading finds it.

    `brings` names the files that the pull request changes, and each of `main` those that main has changed since then.
    The last of them is where main stays. `deep` and `wide` cut the lists as `lists_of` does. An answer in `instead`
    takes the place of the one to a path that begins so: an error is raised.
    """

    def __init__(self, repository, head, brings=(), main=((),), deep=(), wide=()):
        self.prefix, self.asked, self.instead = f"/repos/{repository}/", [], {}
        first = dict.fromkeys(FILES, "first")
        self.moves = [f"{number:040x}" if changed else BASE for number, changed in enumerate(main, start=1)]
        held = {BASE: first, TESTED: first | dict.fromkeys(brings, "of the pull request")}
        held |= {tip: first | dict.fromkeys(changed, "of main") for tip, changed in zip(self.moves, main) if changed}
        self.said = {f"git/commits/{TESTED}": {"parents": [{"sha": BASE}, {"sha": head}]}}
        for tip in self.moves:
            self.said[f"compare/{BASE}...{tip}?per_page=1&page=2"] = {"behind_by": 0}
        for commit, files in held.items():
            self.said |= lists_of(rows_of(files), commit, deep, wide)
        self.kept = [{"path": f"{repository}/{WORKFLOW}@{TESTED}", "sha": TESTED, "ref": "refs/pull/7/merge"}]

    def request(self, method, path):
        """The answer of GitHub, or its refusal of what it does not have."""
        asked = path.removeprefix(self.prefix)
        self.asked.append(asked)
        other = next((answer for start, answer in self.instead.items() if asked.startswith(start)), None)
        if isinstance(other, Exception):
            raise other
        if other is not None:
            return other
        if asked == "git/ref/heads/main":
            return {"object": {"sha": self.moves.pop(0) if len(self.moves) > 1 else self.moves[0]}}
        if asked not in self.said:
            raise PostMergeError(f"GitHub {method} {path}: HTTP 404")
        return self.said[asked]
