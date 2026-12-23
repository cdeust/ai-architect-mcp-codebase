"""rattle/surface.json lists every file that turns a fact into a decision (ADR-0062, point 17).

The resolver compares what a merge gives main by this list alone, so a file that decides and is not on it could change
under the decisions of another pull request, and nobody would have judged the two together. Each file of the commit is
read here, outside the documents and the tests, and one that has a place on the list and is not there is refused.
"""

from functools import cache
import json
from pathlib import Path, PurePosixPath
import re
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import proof_inputs  # noqa: E402

# The programs, their tables, and beside those the readers of the server.
FOLDERS = ("rattle", "scripts/decisions", "src/decisions")
# Whoever names the programs, a folder of tables, a reader of them, or the pins of what proves them.
NAMES = re.compile(
    r"\brattle/|\b(?:src|scripts)/decisions\b|\bdecisions::|\bmod decisions\b|\bci_decisions\b|\brattle-tools\.json\b"
)
COMMENT = re.compile(r"\s*(?:#|//)")
IMPORT = re.compile(r"^\s*(?:from|import) +(\w+)|run_path\(str\(HERE / \"(\w+)\.py\"\)\)", re.M)
SOURCED = re.compile(r"^\s*(?:source|\.) +\"?\$\{?here\}?/([\w./-]+)", re.M)
DATA = re.compile(r"\bscripts/[\w./-]+\.json\b")
USES = re.compile(r"\buses: +\./(\S+)")


def is_aside(path):
    """The documents and the tests: none decides what the server or the CI does."""
    inside = path.startswith(("docs/", "tests/", "scripts/tests/", *(f"{folder}/" for folder in FOLDERS)))
    return inside or path.endswith((".md", "_tests.rs"))


@cache
def names_one(text):
    return NAMES.search(text) is not None


@cache
def code_of(text):
    """The lines that are not a comment: a program that is only spoken of is not started."""
    return "\n".join(line for line in text.splitlines() if not COMMENT.match(line))


@cache
def starts(path, code):
    """Whether a file starts this program: it writes its path, or its import."""
    name = PurePosixPath(path).stem
    module = rf"|^\s*(?:from|import) +{name}\b" if path.endswith(".py") else ""
    return name in code and re.search(rf"(?<![\w/-]){re.escape(path)}(?![\w-]){module}", code, re.M) is not None


def needs(path, code):
    """What a script reads of the others: those that it imports or sources, and its data."""
    if path.startswith("scripts/"):
        yield from (f"scripts/{one or other}.py" for one, other in IMPORT.findall(code))
        yield from (f"scripts/{name}" for name in SOURCED.findall(code))
        yield from DATA.findall(code)


def deciding(files):
    """What the list has to have, of these files with their texts.

    A file that names the programs, a table or a reader; one that starts a program or a script which does; a workflow
    that calls a workflow or an action of the list; and what a script of the list reads.
    """
    read = {path: text for path, text in files.items() if not is_aside(path)}
    code = {path: code_of(text) for path, text in read.items()}
    asks = {path for path, text in read.items() if names_one(text)}
    programs = [path for path in asks if path.endswith((".py", ".sh"))]
    found, more = asks, {path for path, text in code.items() if any(starts(program, text) for program in programs)}
    while more - found:
        found = found | more
        more = {it for path in found for it in needs(path, code[path]) if it in code}
        actions = {path.removesuffix("/action.yml") for path in found}
        more |= {path for path, text in code.items() if actions & {*USES.findall(text)}}
    return sorted({*found, *FOLDERS})


def committed():
    """The text files of the working tree that git has or would add."""
    command = ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"]
    names = subprocess.run(command, cwd=ROOT, capture_output=True, check=True).stdout.decode().split("\0")
    files = {}
    for name in filter(None, names):
        path = ROOT / name
        if path.is_file() and not path.is_symlink():
            content = path.read_bytes()
            files.update({} if b"\0" in content else {name: content.decode("utf-8", "replace")})
    return files


class SurfaceTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.files = committed()
        cls.listed = json.loads(cls.files[proof_inputs.LIST])

    def test_the_list_has_every_file_that_decides_and_no_other(self):
        # The difference is what to add to the list, or to take out of it.
        self.assertEqual(self.listed, deciding(self.files))

    def test_the_list_has_what_the_proof_reads(self):
        self.assertEqual([path for path in self.listed if not (ROOT / path).exists()], [])
        for path in (*proof_inputs.FILES, *FOLDERS):
            with self.subTest(path):
                self.assertTrue({path, str(PurePosixPath(path).parent)} & {*self.listed})

    def test_a_file_that_decides_and_is_not_on_the_list_is_found(self):
        workflow = ".github/workflows/pipeline-post-merge.yml"
        cases = {
            "a reader of the server": {"src/new.rs": "use crate::decisions::verify_verdict;\n"},
            "a reader of the CI": {"scripts/new.py": "from ci_decisions import decide\n"},
            "one that takes a table by its path": {"scripts/new.sh": "cut -f 3 scripts/decisions/merge_gate.tsv\n"},
            "one that starts a program": {"scripts/new.sh": "cd rattle/merge_gate\n"},
            "one that reads the pins": {"Makefile": "jq .rattle scripts/rattle-tools.json\n"},
            "one that only names them in a comment": {"scripts/new.py": "# See rattle/README.md\n"},
            "one that asks a reader": {"scripts/new.py": "    import ci_resolver\n"},
            "one that starts a reader": {"ci/new": "python3 -I scripts/ci_resolver.py\n"},
            "a workflow that starts one": {".github/workflows/new.yml": "  - run: python3 scripts/ci_resolver.py\n"},
            "a workflow that calls one that merges": {".github/workflows/new.yml": f"    uses: ./{workflow}\n"},
            "a workflow that uses an action": {
                ".github/actions/new/action.yml": "  - run: bash scripts/ci_rattle.sh\n",
                ".github/workflows/new.yml": "      - uses: ./.github/actions/new\n",
            },
            "what a reader imports, and what that imports": {
                "scripts/ci_resolver.py": f"import first\n{self.files['scripts/ci_resolver.py']}",
                "scripts/first.py": "from second import it\n",
                "scripts/second.py": "it = 1\n",
            },
            "what a reader sources": {
                "scripts/ci_rattle.sh": f'source "$here/lib/new.sh"\n{self.files["scripts/ci_rattle.sh"]}',
                "scripts/lib/new.sh": "",
            },
        }
        for name, files in cases.items():
            with self.subTest(name):
                self.assertEqual({*deciding(self.files | files)} - {*self.listed}, {*files} - {*self.listed})

    def test_a_document_a_test_and_a_file_that_asks_nothing_are_not(self):
        naming = "from ci_decisions import decide  # rattle/ scripts/decisions/merge_gate.tsv\n"
        aside = ("docs/new.md", "NEW.md", "tests/new.rs", "scripts/tests/new.py", "src/new_tests.rs")
        files = dict.fromkeys(aside, naming)
        files["scripts/new.py"] = "# It is started by scripts/ci_resolver.py.\nimport json\n"
        files[".github/workflows/new.yml"] = "  - run: echo pipeline-post-merge.yml\n"
        self.assertEqual(deciding(self.files | files), self.listed)


if __name__ == "__main__":
    unittest.main()
