"""rattle/surface.json lists every file that turns a fact into a decision (ADR-0062, point 17).

The resolver compares what a merge gives main by this list alone, so a file that decides and is not on it could change
under the decisions of another pull request, and nobody would have judged the two together. Each file of the commit is
read here, outside the documents and the tests, and one that has a place on the list and is not there is refused.
"""

import ast
from functools import cache, partial
import json
from pathlib import Path, PurePosixPath
import posixpath
import re
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(ROOT / "scripts/tests")]
import proof_inputs  # noqa: E402
from rust_facts import givers  # noqa: E402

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
INCLUDED = re.compile(r"\binclude(?:_str|_bytes)?!\s*\(\s*\"([^\"]+)\"\s*,?\s*\)")
STARTED = re.compile(r"(?<![\w./-])scripts/[\w./-]+\.(?:py|sh)\b")
# GitHub's own address of a workflow: `/repos/{repository}/actions/workflows/claude-review.yml/runs`.
ASKED = re.compile(r"/workflows/([\w.-]+\.yml)\b")
WORKFLOWS = ".github/workflows/"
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


# The names that one script writes for a file of its own, and that a file of the repository has too: for that script
# alone they are not the file of the repository. `proof_record.py` keeps a manifest in the record of a proof.
OWN_FILES = {"scripts/proof_record.py": {"manifest.json"}}


def written(node):
    """The end of a path that is made of its parts, as `ROOT / "scripts" / "new.py"`, or a whole text."""
    if isinstance(node, ast.Constant) and isinstance(node.value, str):
        return node.value
    if isinstance(node, ast.BinOp) and isinstance(node.op, ast.Div) and (last := written(node.right)):
        return f"{first}/{last}" if (first := written(node.left)) else last
    return ""


def says(code):
    """What a program in Python writes, as a whole text or as the parts of a path: the path of a file that it reads, or
    whose word it takes. A workflow has its name for one, alone or in the address that GitHub gives its runs."""
    said = {written(it) for it in ast.walk(ast.parse(code))} - {""}
    flows = {name for text in said for name in (text, *ASKED.findall(text)) if name.endswith(".yml")}
    return said | {WORKFLOWS + name for name in flows}


def needs(path, code):
    """What a file of the list takes from others. A script: those that it imports or sources, its data, and each file
    that it names, such as the policy that it reads or the workflow whose run it takes as evidence. A workflow: the
    scripts that it starts. A file of the server: the data that it is built with."""
    if path.endswith(".rs"):
        yield from (posixpath.normpath(PurePosixPath(path).parent / name) for name in INCLUDED.findall(code))
    if path.startswith(WORKFLOWS):
        yield from STARTED.findall(code)
    if path.endswith(".py"):
        yield from says(code) - OWN_FILES.get(path, set())
    if path.startswith("scripts/"):
        yield from (f"scripts/{one or other}.py" for one, other in IMPORT.findall(code))
        yield from (f"scripts/{name}" for name in SOURCED.findall(code))
        yield from DATA.findall(code)


def deciding(files):
    """What the list has to have, of these files with their texts.

    A file that names the programs, a table or a reader; one of the server that gives a fact to a table
    (`rust_facts.py`); one that starts a program or a script which asks; a workflow that calls a workflow or an action
    of the list; and what a file of the list takes from others.
    """
    read = {path: text for path, text in files.items() if not is_aside(path)}
    code = {path: code_of(text) for path, text in read.items()}
    asks = {path for path, text in read.items() if names_one(text)} | givers(files)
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
            "a reader of the server": {"src/new.rs": "use crate::decisions::complexity;\n"},
            "a reader of the CI": {"scripts/new.py": "from ci_decisions import decide\n"},
            "one that takes a table by its path": {"scripts/new.sh": "cut -f 3 scripts/decisions/merge_gate.tsv\n"},
            "one that starts a program": {"scripts/new.sh": "cd rattle/merge_gate\n"},
            "one that reads the pins": {"Makefile": "jq .rattle scripts/rattle-tools.json\n"},
            "one that only names them in a comment": {"scripts/new.py": "# See rattle/README.md\n"},
            "one that asks a reader": {"scripts/new.py": "def f():\n    import ci_resolver\n"},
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
            "a policy that a reader names": {
                "scripts/ci_resolver.py": f'{self.files["scripts/ci_resolver.py"]}\nREAD = "policy.json"\n',
                "policy.json": "{}\n",
            },
            "a policy whose path a reader makes of its parts": {
                "scripts/ci_resolver.py": f"{self.files['scripts/ci_resolver.py']}\n"
                'READ = ROOT.parent / "policies" / "new.json"\n',
                "policies/new.json": "{}\n",
            },
            "a workflow whose word a reader takes, and what that starts": {
                "scripts/ci_resolver.py": f"{self.files['scripts/ci_resolver.py']}\n"
                'WORD = ".github/workflows/new.yml"\n',
                ".github/workflows/new.yml": "  - run: python3 -I scripts/new.py\n",
                "scripts/new.py": "it = 1\n",
            },
            "a workflow whose runs a reader asks GitHub for, and one that it knows by its name": {
                "scripts/ci_resolver.py": f"{self.files['scripts/ci_resolver.py']}\n"
                'ASKED = f"{prefix}/workflows/new.yml/runs?head_sha={head}"\nKNOWN = {"other.yml": 3}\n',
                ".github/workflows/new.yml": "  - run: python3 -I scripts/new.py\n",
                ".github/workflows/other.yml": "  - run: echo\n",
                "scripts/new.py": "it = 1\n",
            },
            "what a reader sources": {
                "scripts/ci_rattle.sh": f'source "$here/lib/new.sh"\n{self.files["scripts/ci_rattle.sh"]}',
                "scripts/lib/new.sh": "",
            },
            "the data that a reader of the server is built with": {
                "src/graph_store/held.rs": f"{self.files['src/graph_store/held.rs']}\n"
                'const MORE: &str = include_str!("../more.tsv");\n',
                "src/more.tsv": "",
            },
            "what a split takes out of a file that gives a fact": {
                "src/git_diff/coverage.rs": f"{self.files['src/git_diff/coverage.rs']}\nmod new;\n"
                "pub(super) use new::unread;\n",
                "src/git_diff.rs": self.files["src/git_diff.rs"].replace(
                    "unread_text(diff_text, hunks.is_empty())", "coverage::unread(diff_text)"
                ),
                "src/git_diff/coverage/new.rs": "pub(crate) fn unread(text: &str) -> Vec<String> {\n    vec![]\n}\n",
            },
        }
        for name, files in cases.items():
            with self.subTest(name):
                self.assertEqual({*deciding(self.files | files)} - {*self.listed}, {*files} - {*self.listed})

    def test_each_file_that_gives_a_fact_to_a_table_is_on_the_list(self):
        """None of these asks one. What `coverage.rs` can't read of a diff makes the answer a lower bound
        (`graph_boundary`), `merge.rs` makes the hunks of what `command.rs` reads, and the function that asks calls
        `risk.rs`."""
        for name in ("command", "coverage", "merge", "risk"):
            with self.subTest(name):
                path = f"src/git_diff/{name}.rs"
                self.assertFalse(names_one(self.files[path]))
                self.assertIn(path, deciding(self.files))
                self.assertIn(path, self.listed)

    def test_a_change_of_what_gives_a_fact_alone_is_another_surface(self):
        paths = ("src/git_diff.rs", "src/git_diff/coverage.rs", "src/git_diff/merge.rs")
        with tempfile.TemporaryDirectory() as folder:
            ask = partial(proof_inputs.git, Path(folder))
            ask("init", "--quiet")

            def surface(files):
                """That of a tree with these files, by the list of the repository."""
                for path, text in files.items():
                    (Path(folder) / path).parent.mkdir(parents=True, exist_ok=True)
                    (Path(folder) / path).write_text(text, encoding="utf-8")
                ask("add", "--all")
                return proof_inputs.surface_of(ask, ask("write-tree").decode().strip())

            before = surface({path: self.files[path] for path in (*paths, proof_inputs.LIST)})
            for path in paths:
                with self.subTest(path):
                    after = surface({path: f"{self.files[path]}\n"})
                    self.assertEqual({it for it in after if after[it] != before[it]}, {path})
                    surface({path: self.files[path]})

    def test_the_policy_and_the_evidence_of_a_merge_are_on_the_list(self):
        flows = (".github/workflows/claude-review.yml", ".github/workflows/claude-review-request.yml")
        programs = (f"scripts/ci_{name}.py" for name in ("judges", "review_answer", "review_budget"))
        self.assertLessEqual({"ci.json", *flows, *programs}, {*self.listed})

    def test_what_the_gate_of_the_marketplace_pins_reads_is_on_the_list(self):
        self.assertLessEqual({".claude-plugin/marketplace.json", "manifest.json", "server.json"}, {*self.listed})

    def test_a_name_that_is_left_out_is_still_the_name_of_two_files(self):
        for path, names in OWN_FILES.items():
            with self.subTest(path):
                self.assertLessEqual(names, says(self.files[path]) & {*self.files})

    def test_a_document_a_test_and_a_file_that_asks_nothing_are_not(self):
        naming = "from ci_decisions import decide  # rattle/ scripts/decisions/merge_gate.tsv\n"
        aside = ("docs/new.md", "NEW.md", "tests/new.rs", "scripts/tests/new.py", "src/new_tests.rs")
        files = dict.fromkeys(aside, naming)
        files["scripts/new.py"] = "# It is started by scripts/ci_resolver.py.\nimport json\n"
        files[".github/workflows/new.yml"] = "  - run: echo pipeline-post-merge.yml\n"
        self.assertEqual(deciding(self.files | files), self.listed)


if __name__ == "__main__":
    unittest.main()
