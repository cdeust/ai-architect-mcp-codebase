"""What a review reads of a pull request of any size, written from real commits (ADR-0064)."""

from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
import json
import shutil
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import review_input_fixture as fixture  # noqa: E402


class InputCase(unittest.TestCase):
    def setUp(self):
        if not shutil.which("jq"):
            self.skipTest("jq is not installed")
        self.ns = fixture.load()
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.tmp = Path(scratch.name)
        self.origin = fixture.Origin(self.tmp)
        self.out = self.tmp / "review-input"

    def write(self, gh, head, **more):
        env = {
            "GH_REPO": fixture.REPO,
            "PR": str(fixture.PR),
            "HEAD_SHA": head,
            "GH_TOKEN": "t",
            "GITHUB_SERVER_URL": self.origin.server,
            "HEAD_FILES": "1",
            **more,
        }
        shutil.rmtree(self.out, ignore_errors=True)
        self.printed = StringIO()
        # What it prints are commands of a runner: they would mark the run of the tests.
        with redirect_stdout(self.printed):
            return self.ns.write_input(gh, env, self.out)

    def text(self, name):
        return (self.out / name).read_text(encoding="utf-8")

    def parts(self):
        """The diffs of the parts, without their first line."""
        files = sorted((self.out / "parts").glob("*.diff"), key=lambda file: int(file.stem))
        return [file.read_bytes().split(b"\n", 1)[1] for file in files]


class FirstReviewTests(InputCase):
    def test_a_pull_request_past_every_bound_of_github_is_given_whole(self):
        # GitHub presents no diff over 300 files or 20,000 lines; this one has 1,000 files and 61,000 lines.
        base = self.origin.commit({"README.md": "one\n"})
        files = {f"src/m{number:04d}.rs": f"fn f{number}() {{}}\n" for number in range(1000)}
        files["big.sql"] = "".join(f"insert {number:06d};\n" for number in range(60_000))
        head = self.origin.commit(files)
        written = self.write(fixture.FakeGh(self.origin, base, head), head)
        self.assertEqual(self.ns.said(written), {
            "complete": "true", "cut": "", "refused": "false",
            "parts": json.dumps(list(range(1, written.parts + 1))),
        })
        self.assertGreater(written.parts, 1)
        whole = (self.out / "pr.diff").read_bytes()
        added = [line for line in whole.splitlines() if line[:1] == b"+" and line[:4] != b"+++ "]
        self.assertEqual(len(added), 61_000)
        given = [line for part in self.parts() for line in part.splitlines() if line[:1] == b"+" and line[:4] != b"+++ "]
        self.assertEqual(given, added)
        self.assertEqual(self.text("files.txt").split(), sorted(files))
        index = json.loads(self.text("head/index.json"))
        self.assertEqual({entry["path"] for entry in index}, set(files))
        for entry in index[:3]:
            self.assertEqual((self.tmp / entry["file"]).read_text(), files[entry["path"]])

    def test_the_attributes_of_the_pull_request_hide_nothing(self):
        base = self.origin.commit({"a.rs": "one\n"})
        head = self.origin.commit({"a.rs": "two\n", ".gitattributes": "*.rs -diff\n* binary\n"})
        self.write(fixture.FakeGh(self.origin, base, head), head)
        self.assertIn("+two\n", self.text("pr.diff"))
        self.assertNotIn("Binary files", self.text("pr.diff"))

    def test_the_diff_starts_where_the_head_left_its_base(self):
        start = self.origin.commit({"a.rs": "one\n"})
        head = self.origin.commit({"b.rs": "mine\n"})
        self.origin.git("checkout", "--quiet", "--detach", start)
        moved = self.origin.commit({"c.rs": "theirs\n"})
        self.write(fixture.FakeGh(self.origin, moved, head), head)
        self.assertEqual(self.text("files.txt"), "b.rs\n")

    def test_no_file_of_the_head_has_its_own_name(self):
        base = self.origin.commit({"a.rs": "one\n"})
        loaded = {"CLAUDE.md": "x\n", ".claude/settings.json": "{}\n", ".mcp.json": "{}\n", "bin.dat": b"\xff\x00\x01"}
        head = self.origin.commit(loaded, removed=["a.rs"])
        self.write(fixture.FakeGh(self.origin, base, head), head)
        names = {str(file.relative_to(self.out)) for file in self.out.rglob("*") if file.is_file()}
        self.assertEqual(names, {
            "pull.md", "pr.diff", "files.txt", "head/index.json", "head/0001", "head/0002", "head/0003", "head/0004",
            "parts/1.diff", "parts/1.txt", "parts/1.json",
        })
        index = {entry["path"]: entry for entry in json.loads(self.text("head/index.json"))}
        self.assertEqual((index["a.rs"]["file"], index["a.rs"]["status"]), (None, "removed"))
        self.assertEqual((self.tmp / index["bin.dat"]["file"]).read_bytes(), b"\xff\x00\x01")

    def test_the_description_is_given_as_data(self):
        base = self.origin.commit({"a.rs": "one\n"})
        head = self.origin.commit({"a.rs": "two\n"})
        self.write(fixture.FakeGh(self.origin, base, head, title="fix: x", body="It says\nso."), head)
        self.assertEqual(self.text("pull.md"), "# fix: x\n\nIt says\nso.\n")
        self.write(fixture.FakeGh(self.origin, base, head, title="fix: x", body=None), head)
        self.assertEqual(self.text("pull.md"), "# fix: x\n")

    def test_a_file_only_one_of_the_two_has_is_a_cut(self):
        base = self.origin.commit({"a.rs": "one\n"})
        head = self.origin.commit({"a.rs": "two\n", "b.rs": "new\n"})
        gh = fixture.FakeGh(self.origin, base, head)
        gh.only = {"a.rs"}
        said = self.ns.said(self.write(gh, head))
        self.assertEqual((said["complete"], said["refused"]), ("false", "false"))
        self.assertEqual(said["cut"], "the diff and the list of github differ in 1 file")

    def test_past_the_end_of_the_list_of_github_the_diff_may_hold_more(self):
        change = self.ns.Change
        listed = [{"filename": f"f{number}"} for number in range(3000)]
        held = [change(f"f{number}", f"f{number}", "M", "100644", "0") for number in range(3500)]
        self.assertEqual(self.ns.differing(listed, held), 0)
        self.assertEqual(self.ns.differing(listed, held[1:]), 1)
        self.assertEqual(self.ns.differing(listed[:2999], held), 501)

    def test_a_head_that_moved_ends_the_step(self):
        base = self.origin.commit({"a.rs": "one\n"})
        head = self.origin.commit({"a.rs": "two\n"})
        other = self.origin.commit({"a.rs": "three\n"})
        for heads in ((other,), (head, head, head, other)):
            with self.subTest(heads=len(heads)), self.assertRaisesRegex(SystemExit, "head of the pull request"):
                self.write(fixture.FakeGh(self.origin, base, *heads), head)


class ControlTests(InputCase):
    def refused(self, base, files, **pull):
        self.origin.git("checkout", "--quiet", "--detach", base)
        head = self.origin.commit(files)
        written = self.write(fixture.FakeGh(self.origin, base, head, **pull), head)
        self.assertEqual(self.ns.said(written), {
            "complete": "false", "cut": self.ns.ESCAPES, "refused": "true", "parts": "[]",
        })
        self.assertEqual({file.name for file in self.out.rglob("*") if file.is_file()}, {"pr.diff", "files.txt"})
        self.assertEqual((self.out / "pr.diff").read_bytes(), self.ns.REFUSED_DIFF)

    def test_a_terminal_control_anywhere_refuses_the_whole(self):
        base = self.origin.commit({"a.rs": "one\n", "old.txt": "x\x1b[2Jy\n" + "k\n" * 40})
        self.refused(base, {"a.rs": "tw\x1b[31mo\n"})
        self.refused(base, {"a.rs": "tw\u009bo\n"})
        self.refused(base, {"n\x1bame.rs": "two\n"})
        self.refused(base, {"a.rs": "two\n"}, body="see \x1b]0;here")
        # In the file, away from the lines the pull request changes: the session would read it under head/.
        self.refused(base, {"old.txt": "x\x1b[2Jy\n" + "k\n" * 39 + "changed\n"})

    def test_letters_that_hold_the_byte_of_a_control_are_text(self):
        base = self.origin.commit({"a.rs": "one\n"})
        head = self.origin.commit({"a.rs": "ě ś ⚛ 本\n", "b.dat": b"\x00\xff\x1b\x9b"})
        self.assertEqual(self.ns.said(self.write(fixture.FakeGh(self.origin, base, head), head))["complete"], "true")


class LaterReviewTests(InputCase):
    BLOCKER = {"file": "b.rs", "line": 1, "title": "t", "description": "d"}

    def setUp(self):
        super().setUp()
        self.base = self.origin.commit({"a.rs": "one\n", "main.rs": "m\n"})
        self.first = self.origin.commit({"a.rs": "two\n", "b.rs": "b\n"})

    def later(self, head, result, reviewed=None):
        gh = fixture.FakeGh(self.origin, self.base, head)
        gh.result = result
        return self.write(gh, head, REVIEWED_SHA=reviewed or self.first, REVIEWED_RUN=str(fixture.REVIEW_RUN))

    def result(self, *blockers, complete=True, head=None):
        return {"head": head or self.first, "complete": complete, "blockers": list(blockers)}

    def test_only_what_was_pushed_is_divided_and_the_whole_stays_beside_it(self):
        head = self.origin.commit({"b.rs": "b\nc\n"})
        written = self.later(head, self.result(self.BLOCKER))
        self.assertEqual(written.earlier, [{"id": 1, **self.BLOCKER, "part": 1}])
        self.assertEqual(self.text("parts/1.txt"), "b.rs\n")
        self.assertIn(f"pushed after commit {self.first}", self.text("parts/1.diff"))
        self.assertIn("+c\n", self.text("since.diff"))
        self.assertNotIn("+two\n", self.text("since.diff"))
        self.assertIn("+two\n", self.text("pr.diff"))
        self.assertEqual(json.loads(self.text("parts/1.json")), written.earlier)

    def test_what_was_pushed_has_any_size_too(self):
        head = self.origin.commit({"b.rs": "".join(f"let x{number} = {number};\n" for number in range(60_000))})
        written = self.later(head, self.result())
        self.assertGreater(written.parts, 1)
        lines = [line for part in self.parts() for line in part.splitlines() if line.startswith(b"+let ")]
        self.assertEqual(len(lines), 60_000)

    def test_a_merge_of_main_brings_nothing_but_the_files_of_the_pull_request(self):
        self.origin.git("branch", "feature")
        self.origin.git("checkout", "--quiet", "--detach", self.base)
        moved = self.origin.commit({"main.rs": "changed on main\n", "other.rs": "o\n"})
        self.origin.git("checkout", "--quiet", "feature")
        self.origin.git("merge", "--quiet", "--no-edit", moved)
        self.base, head = moved, self.origin.publish()
        written = self.later(head, self.result(self.BLOCKER))
        self.assertEqual((written.parts, self.text("since.diff"), self.text("parts/1.txt")), (1, "", ""))
        self.assertEqual(json.loads(self.text("parts/1.json"))[0]["file"], "b.rs")

    def test_a_file_put_back_as_it_was_is_what_was_pushed(self):
        # Reviewed with a change of a.rs that the next push takes back: the pull request has it no more.
        head = self.origin.commit({"a.rs": "one\n"})
        self.later(head, self.result())
        self.assertEqual(self.text("files.txt"), "b.rs\n")
        self.assertIn("-two\n", self.text("since.diff"))
        self.assertEqual(self.text("parts/1.txt"), "a.rs\n")

    def test_the_whole_is_read_again_when_the_last_review_cannot_be_continued(self):
        head = self.origin.commit({"b.rs": "b\nc\n"})
        controls = self.origin.commit({"b.rs": "x\x1b\n"})
        cleaned = self.origin.commit({"b.rs": "b\nc\n"})
        no_result, no_diff, same = self.ns.WHOLE_AGAIN.values()
        cases = {
            "no result": (head, None, None, no_result),
            "a result of an input that was cut": (head, self.result(self.BLOCKER, complete=False), None, no_result),
            "a result of another commit": (head, self.result(head="f" * 40), None, no_result),
            "a result of another shape": (head, {**self.result(), "blockers": [{"file": 3}]}, None, no_result),
            "the same head": (self.first, self.result(self.BLOCKER), None, same),
            "a diff that cannot be shown": (cleaned, self.result(head=controls), controls, no_diff),
        }
        for name, (to, result, reviewed, why) in cases.items():
            with self.subTest(case=name):
                written = self.later(to, result, reviewed)
                self.assertIn(f"read again: {why}\n", self.printed.getvalue())
                self.assertFalse((self.out / "since.diff").exists())
                self.assertIn("of the diff of the pull request,", self.text("parts/1.diff").split("\n", 1)[0])
                self.assertEqual(self.ns.said(written)["complete"], "true")
                known = result is not None and result.get("head") == (reviewed or self.first) and result["blockers"] != [{"file": 3}]
                self.assertEqual(len(written.earlier), len(result["blockers"]) if known else 0)

    def test_a_commit_git_no_longer_holds_is_said(self):
        head = self.origin.commit({"b.rs": "b\nc\n"})
        gh = fixture.FakeGh(self.origin, self.base, head)
        gone = "e" * 40
        gh.result = self.result(head=gone)
        real = gh.document

        def document(path):
            if gone in path:
                raise self.ns.Failed("gh", 1)
            return real(path)

        gh.document = document
        self.write(gh, head, REVIEWED_SHA=gone, REVIEWED_RUN=str(fixture.REVIEW_RUN))
        self.assertFalse((self.out / "since.diff").exists())
        self.assertIn(self.ns.WHOLE_AGAIN["pushed_known"], self.printed.getvalue())

    def test_what_names_the_last_review_is_checked(self):
        for reviewed, run in (("HEAD", "41"), (self.first, "x"), (self.first, "")):
            gh = fixture.FakeGh(self.origin, self.base, self.first)
            with self.subTest(reviewed=reviewed, run=run), self.assertRaises(SystemExit):
                self.write(gh, self.first, REVIEWED_SHA=reviewed, REVIEWED_RUN=run)


if __name__ == "__main__":
    unittest.main()
