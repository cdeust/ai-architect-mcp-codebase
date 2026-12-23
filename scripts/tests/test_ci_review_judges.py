"""A pull request that changes what judges pull requests is merged by the owner, by hand (ADR-0065).

The reviews run from the default branch, so no pull request changes its own verdict. What is held here is the merge by
the resolver of a change of the judge, which every later verdict would come from.
"""

from itertools import product
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import textwrap
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import review_files  # noqa: E402
from review_input_fixture import REPO, Origin  # noqa: E402

ENGINE = Path(__file__).resolve().parents[2] / ".github/workflows/pipeline-post-merge.yml"
JUDGE = "scripts/ci_review_decisions.py"
HELD = "merge held: the PR changes what judges pull requests, and the owner merges it by hand: "


def resolver():
    source = ENGINE.read_text().split("          python3 -I - <<'PY'\n", 1)[1].split("\n          PY", 1)[0]
    namespace = {"__name__": "resolver_test"}
    exec(compile(textwrap.dedent(source), "trusted_resolver", "exec"), namespace)
    return namespace


class GitHub:
    """The REST API of git's commits and trees, over a real repository. Every other endpoint fails the test."""

    def __init__(self, origin):
        self.origin, self.asked, self.merges = origin, [], []

    def request(self, method, path, body=None):
        if method == "PUT":
            self.merges.append(body["sha"])
            return {"merged": True, "sha": "c" * 40}
        self.asked.append(path)
        kind, sha = path.removeprefix(f"/repos/{REPO}/git/").split("/")
        if kind == "commits":
            _, *parents = self.origin.git("rev-list", "--parents", "-n1", sha).split()
            return {"sha": sha, "parents": [{"sha": parent} for parent in parents]}
        assert kind == "trees", path
        rows = [row.split("\t") for row in self.origin.git("ls-tree", sha).splitlines()]
        keys = ("mode", "type", "sha", "path")
        return {"tree": [dict(zip(keys, (*about.split(), name))) for about, name in rows], "truncated": False}


class JudgesAreHeldTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.origin = Origin(folder.name)
        self.git = self.origin.git
        self.origin.commit({JUDGE: "v1\n", ".github/claude-review/publish.py": "p\n"})
        self.origin.commit({"src/a.rs": "a\n", "scripts/x.py": "x\n"})
        self.git("checkout", "--quiet", "-b", "pr")

    def merged_by_github(self):
        """The commit GitHub makes to test the pull request: the merge of its head in main, none on a conflict."""
        self.git("checkout", "--quiet", "--detach", "main")
        try:
            self.git("merge", "--quiet", "--no-ff", "--no-edit", "pr")
        except subprocess.CalledProcessError:
            self.git("merge", "--abort")
            return None
        return self.git("rev-parse", "HEAD")

    def merge(self, **changes):
        """What the resolver says of an approved pull request: the reason that holds it, or None once merged."""
        ns = resolver()
        ns.update(_is_low_risk=lambda *_: False, _review_approves=lambda *_: None)
        head = self.git("rev-parse", "pr")
        pr = {"number": 7, "state": "open", "draft": False, "title": "t", "labels": []}
        pr = {**pr, "merge_commit_sha": self.merged_by_github(), **changes}
        self.github = GitHub(self.origin)
        try:
            ns["_merge_open_pr"](pr, "/merge", head, self.github, REPO)
        except ns["PostMergeError"] as held:
            self.assertEqual(self.github.merges, [])
            return str(held)
        self.assertEqual(self.github.merges, [head])
        return None

    def change(self, files, removed=()):
        self.git("checkout", "--quiet", "pr")
        return self.origin.commit(files, removed)

    def on_main(self, files):
        self.git("checkout", "--quiet", "main")
        return self.origin.commit(files)

    def test_a_pull_request_that_changes_no_judge_merges(self):
        self.change({"src/a.rs": "b\n", "scripts/x.py": "y\n", "docs/adr/one.md": "d\n"})
        self.change({".github/workflows/pipeline.yml": "t\n", ".github/claude-cli/package.json": "{}\n"})
        self.assertIsNone(self.merge())

    def test_every_way_to_change_a_judge_is_held(self):
        def moved(old, new):
            self.git("checkout", "--quiet", "pr")
            (self.origin.tree / new).parent.mkdir(parents=True, exist_ok=True)
            self.git("mv", old, new)
            self.origin.commit({})

        def executable():
            self.git("checkout", "--quiet", "pr")
            (self.origin.tree / JUDGE).chmod(0o755)
            self.origin.commit({})

        def linked():
            self.change({}, [".github/claude-review/publish.py"])
            shutil.rmtree(self.origin.tree / ".github", ignore_errors=True)
            (self.origin.tree / ".github").mkdir()
            (self.origin.tree / ".github/claude-review").symlink_to("../src")
            self.origin.commit({})

        ways = {
            "a changed script": (lambda: self.change({JUDGE: "v2\n"}), JUDGE),
            "a new script": (lambda: self.change({"scripts/ci_review_new.py": "n\n"}), "scripts/ci_review_new.py"),
            "a removed one": (lambda: self.change({}, [JUDGE]), JUDGE),
            "one moved away": (lambda: moved(JUDGE, "src/d.py"), JUDGE),
            "a file moved in": (lambda: moved("scripts/x.py", "scripts/ci_review_x.py"), "scripts/ci_review_x.py"),
            "its mode alone": (executable, JUDGE),
            "a file deep in a folder": (
                lambda: self.change({".github/claude/a/b.txt": "b\n"}),
                ".github/claude/",
            ),
            "a folder made a link": (linked, ".github/claude-review/"),
            "this workflow": (
                lambda: self.change({".github/workflows/pipeline-post-merge.yml": "w\n"}),
                ".github/workflows/pipeline-post-merge.yml",
            ),
            "the rules a session is told to read": (lambda: self.change({"CLAUDE.md": "c\n"}), "CLAUDE.md"),
        }
        for way, (make, name) in ways.items():
            with self.subTest(way=way):
                self.git("checkout", "--quiet", "-B", "pr", "main")
                make()
                self.assertEqual(self.merge(), HELD + name)

    def test_a_judge_that_moved_on_main_does_not_hold_an_older_branch(self):
        self.change({"src/a.rs": "b\n"})
        self.on_main({JUDGE: "v2\n"})
        self.assertIsNone(self.merge())

    def test_a_branch_that_takes_back_a_change_of_main_is_held_where_one_of_its_merge_bases_does_not_show_it(self):
        first = self.change({"src/a.rs": "b\n"})
        fix = self.on_main({JUDGE: "v2\n"})
        self.git("merge", "--quiet", "--no-ff", "--no-edit", first)
        self.git("checkout", "--quiet", "pr")
        self.git("merge", "--quiet", "-s", "ours", "--no-edit", fix)
        self.assertNotIn(JUDGE, self.git("diff", "--name-only", first, "pr"))
        self.assertEqual(self.merge(), HELD + JUDGE)

    def test_a_judge_is_found_among_any_number_of_files_with_as_many_requests(self):
        self.change({JUDGE: "v2\n"})
        self.assertEqual(self.merge(), HELD + JUDGE)
        few = len(self.github.asked)
        # source: "Responses include a maximum of 3000 files", the list this does not read.
        self.change({f"src/{index % 60}/{index}.rs": "s\n" for index in range(3001)})
        self.assertEqual(self.merge(), HELD + JUDGE)
        self.assertEqual(len(self.github.asked), few)

    def test_the_decision_is_a_table_of_two_facts_that_allows_one_row(self):
        hold = resolver()["_judge_hold"]
        rows = {facts: hold(*facts) for facts in product((False, True), repeat=2)}
        unread = "merge held: GitHub has no merge of this head to read"
        self.assertEqual(rows, {(False, False): unread, (False, True): unread, (True, False): "", (True, True): HELD})

    def test_a_head_without_its_merge_is_held(self):
        self.change({"src/a.rs": "b\n"})
        older = self.merged_by_github()
        self.change({"src/a.rs": "c\n"})
        reason = "merge held: GitHub has no merge of this head to read"
        self.assertEqual(self.merge(merge_commit_sha=older), reason)
        self.assertEqual(self.merge(merge_commit_sha=None), reason)
        self.assertEqual(self.merge(merge_commit_sha=self.git("rev-parse", "main")), reason)
        self.on_main({"src/a.rs": "d\n"})
        self.assertEqual(self.merge(), reason)


class TheListIsWholeTests(unittest.TestCase):
    """The judges are found in the workflows and in what their programs load, then looked for in the list."""

    def test_every_file_a_verdict_depends_on_is_held(self):
        held = resolver()["JUDGES"]
        found = review_files.judges()
        self.assertEqual([path for path in sorted(found) if not path.startswith(held)], [])
        # Each name of the list holds a file that is there: a renamed script leaves none behind.
        self.assertEqual([name for name in held if not any(path.startswith(name) for path in found)], [])

    def test_what_is_left_aside_is_named_by_the_reviews_or_the_merge(self):
        # A reason that no longer applies would hide the file on the day it judges.
        self.assertEqual(set(review_files.ASIDE) - review_files.judges(aside=()), set())

    def test_the_search_reaches_what_is_known_to_judge(self):
        found = review_files.judges()
        for path in (
            JUDGE,
            "scripts/ci_review_git.py",
            ".github/claude/answer.py",
            ".github/claude-review/managed-settings.json",
            ".github/claude-security-review/findings.schema.json",
            ".github/claude-security-review/scan-instructions.txt",
            ".github/workflows/claude-review-request.yml",
            ".github/workflows/claude-security-review.yml",
            ".github/workflows/pipeline-post-merge.yml",
            ".claude/commands/review-pr.md",
        ):
            self.assertIn(path, found)

    def test_a_new_file_is_found_however_a_program_loads_it(self):
        beside, away = "scripts/verdicts.py", ".github/claude-review/rules/table.tsv"
        files = {beside, away, "scripts/other.py"}
        for text, file in (
            ("import verdicts", beside),
            ("from verdicts import verdict", beside),
            ("def f():\n    import verdicts", beside),
            ('runpy.run_path(str(HERE / "verdicts.py"))', beside),
            ('_load("verdicts")', beside),
            ('spec_from_file_location("v", Path(__file__).with_name("verdicts.py"))', beside),
            ('(ROOT / "scripts" / "verdicts.py").read_text()', beside),
            ('(ROOT / ".github/claude-review" / "rules" / "table.tsv").read_text()', away),
        ):
            with self.subTest(text=text):
                self.assertEqual(review_files.in_program("scripts/ci_review_input.py", text, files), {file})
        for text in ("python3 -I scripts/verdicts.py post", "Read ./scripts/verdicts.py.", "$(cat scripts/verdicts.py)"):
            with self.subTest(text=text):
                self.assertEqual(review_files.in_text(text, files), {beside})
        self.assertEqual(review_files.in_text("  # scripts/verdicts.py", files), set())


if __name__ == "__main__":
    unittest.main()
