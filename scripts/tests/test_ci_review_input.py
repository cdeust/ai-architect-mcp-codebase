"""What a review reads of a pull request of any size, written from real commits (ADR-0065)."""

from pathlib import Path
import json
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import review_input_fixture as fixture  # noqa: E402


class FirstReviewTests(fixture.InputCase):
    def test_a_pull_request_past_every_bound_of_github_is_given_whole(self):
        # GitHub presents no diff over 300 files or 20,000 lines; this one has 1,000 files and 61,000 lines.
        base = self.origin.commit({"README.md": "one\n"})
        files = {f"src/m{number:04d}.rs": f"fn f{number}() {{}}\n" for number in range(1000)}
        files["big.sql"] = "".join(f"insert {number:06d};\n" for number in range(60_000))
        head = self.origin.commit(files)
        written = self.write(fixture.FakeGh(self.origin, base, head), head)
        self.assertEqual(self.ns.said(written), {
            "base": base, "complete": "true", "cut": "", "refused": "false",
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
        written = self.write(fixture.FakeGh(self.origin, moved, head), head)
        self.assertEqual(self.text("files.txt"), "b.rs\n")
        self.assertEqual(self.ns.said(written)["base"], start)

    def test_no_file_of_the_head_has_its_own_name(self):
        base = self.origin.commit({"a.rs": "one\n"})
        loaded = {"CLAUDE.md": "x\n", ".claude/settings.json": "{}\n", ".mcp.json": "{}\n", "bin.dat": b"\xff\x00\x01"}
        head = self.origin.commit(loaded, removed=["a.rs"])
        self.write(fixture.FakeGh(self.origin, base, head), head)
        names = {str(file.relative_to(self.out)) for file in self.out.rglob("*") if file.is_file()}
        self.assertEqual(names, {
            "pull.md", "pr.diff", "files.txt", "binary.txt", "pins.txt", "head/index.json",
            "head/0001", "head/0002", "head/0003", "head/0004", "parts/1.diff", "parts/1.txt", "parts/1.json",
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

    def test_the_reviewer_is_told_what_github_says_of_each_pin_that_is_added(self):
        old, new, moved = "1" * 40, "2" * 40, "3" * 40
        file = ".github/workflows/ci.yml"
        before = f"a: 1\n      - uses: a/kept@{old} # v1\n      - uses: a/one@{old} # v1.0.0\n"
        base = self.origin.commit({file: before})
        added = "".join(f"      - uses: {pin}\n" for pin in (
            f"a/kept@{old} # v1", f"a/one@{new} # v1.1.0", f"a/one/sub@{moved} # v1.1.0", f"a/gone@{new} # v2",
            f"a/bare@{new}", "a/branch@main", f"a/said@{new} # main of today", "./.github/actions/mine",
        ))
        files = {file: "a: 1\n" + added, ".github/actions/x/action.yml": f"      - uses: a/one@{new} # v1.1.0\n"}
        head = self.origin.commit({**files, "docs/how.md": f"      - uses: a/two@{new} # v3\n"})
        gh = fixture.FakeGh(self.origin, base, head)
        gh.tags = {"a/one v1.1.0": new, "a/two v3": new}
        self.write(gh, head)
        self.assertEqual(self.text("pins.txt").splitlines(), [
            f"same: .github/actions/x/action.yml: a/one: {new} is the commit of v1.1.0",
            f"same: {file}: a/one: {new} is the commit of v1.1.0",
            f"different: {file}: a/one/sub: v1.1.0 is the commit {new}, and the pin runs {moved}",
            f"unknown: {file}: a/gone: GitHub names no commit for v2 (gh exited 1)",
            f"unknown: {file}: a/bare@{new}: names no version to ask for",
            f"unknown: {file}: a/branch@main: names no version to ask for",
            f"unknown: {file}: a/said@{new}: names no version to ask for",
        ])
        self.assertEqual(sum("/commits/refs/tags/" in args[0] for args in gh.calls), 2)

    def test_a_path_holds_what_python_takes_for_the_end_of_a_line(self):
        base = self.origin.commit({"a.rs": "one\n"})
        head = self.origin.commit({"a\u2028b.rs": "two\n", "c.rs": "new\n"})
        said = self.ns.said(self.write(fixture.FakeGh(self.origin, base, head), head))
        self.assertEqual((said["complete"], said["refused"], said["cut"]), ("true", "false", ""))

    def test_a_file_only_one_of_the_two_has_is_a_cut(self):
        base = self.origin.commit({"a.rs": "one\n"})
        head = self.origin.commit({"a.rs": "two\n", "b.rs": "new\n"})
        gh = fixture.FakeGh(self.origin, base, head)
        gh.only = {"a.rs"}
        said = self.ns.said(self.write(gh, head))
        self.assertEqual((said["complete"], said["refused"]), ("false", "false"))
        self.assertEqual(said["cut"], "the diff and the list of github differ in 1 file")

    def test_past_the_end_of_the_list_of_github_the_diff_may_hold_more(self):
        change = self.ns.git_module.Change
        listed = [{"filename": f"f{number}"} for number in range(3000)]
        held = [change(f"f{number}", f"f{number}", "M", "100644", "1", "100644", "0") for number in range(3500)]
        self.assertEqual(self.ns.differing(listed, held), 0)
        self.assertEqual(self.ns.differing(listed, held[1:]), 1)
        self.assertEqual(self.ns.differing(listed[:2999], held), 501)

    def test_a_head_that_moved_ends_the_step(self):
        base = self.origin.commit({"a.rs": "one\n"})
        head = self.origin.commit({"a.rs": "two\n"})
        other = self.origin.commit({"a.rs": "three\n"})
        # It is read three times: before, for its description, and after.
        for heads in ((other,), (head, head, other)):
            with self.subTest(heads=len(heads)), self.assertRaisesRegex(SystemExit, "head of the pull request"):
                self.write(fixture.FakeGh(self.origin, base, *heads), head)

    def test_a_pull_request_that_goes_elsewhere_ends_the_step(self):
        # Its head, but for one line, is already in the branch it was sent to for the time of the review.
        base = self.origin.commit({"a.rs": "one\n"})
        most = self.origin.commit({"a.rs": "a defect\n", "b.rs": "new\n"})
        head = self.origin.commit({"c.rs": "fine\n"})
        away, main = ("other", most), ("main", base)
        for branches in ([away], [away, main], [main, main, away]):
            gh = fixture.FakeGh(self.origin, base, head)
            gh.branches = list(branches)
            with self.subTest(branches=branches), self.assertRaisesRegex(SystemExit, "to the default branch"):
                self.write(gh, head)
        # Sent there and back between two readings, while its files were listed: the diff is the one into main, and the
        # list of GitHub differs from it.
        gh = fixture.FakeGh(self.origin, base, head)
        gh.only = {"c.rs"}
        said = self.ns.said(self.write(gh, head))
        self.assertEqual((said["base"], said["complete"]), (base, "false"))


class ControlTests(fixture.InputCase):
    def refused(self, base, files, heads="1", **pull):
        self.origin.git("checkout", "--quiet", "--detach", base)
        head = self.origin.commit(files)
        written = self.write(fixture.FakeGh(self.origin, base, head, **pull), head, HEAD_FILES=heads)
        self.assertEqual(self.ns.said(written), {
            "base": base, "complete": "false", "cut": self.ns.ESCAPES, "refused": "true", "parts": "[]",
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

    def test_a_line_that_is_kept_beside_a_change_refuses_without_the_files_of_the_head(self):
        """The security review is given none (claude-security-review.yml)."""
        base = self.origin.commit({"old.txt": "x\x1b[2Jy\none\n"})
        self.refused(base, {"old.txt": "x\x1b[2Jy\ntwo\n"}, heads="")

    def test_a_control_that_the_pull_request_takes_out_is_written_by_its_number(self):
        """Its author can do nothing more: refused, no pull request could ever clean the default branch."""
        clean = " k\n" * 9
        base = self.origin.commit({
            "a.txt": f"x\x1b[2Jy\u009bz\n{clean}one\n", "gone.txt": "\x1b7\n", "n\x1bame.txt": f"{clean}two\n",
            "tool.sh": "\0\x1b[0m\nrun\n",
        })
        files = {"a.txt": f"xyz\n{clean}two\n", "name.txt": f"{clean}two\n", "tool.sh": "run\n"}
        head = self.origin.commit(files, removed=["gone.txt", "n\x1bame.txt"])
        said = self.ns.said(self.write(fixture.FakeGh(self.origin, base, head), head))
        self.assertEqual((said["complete"], said["refused"]), ("true", "false"))
        for name in ("pr.diff", "parts/1.diff"):
            text = self.text(name)
            self.assertIn("\n-x<U+001B>[2Jy<U+009B>z\n+xyz\n", text)
            self.assertIn("\n-<U+001B>7\n", text)
            self.assertIn("\n-␀<U+001B>[0m\n", text)
            self.assertIn("\nrename to name.txt\n", text)
            # Git ends the head of a hunk with a line of the version before.
            self.assertRegex(text, r"\n@@ -\d+,\d+ \+\d+,\d+ @@ x<U\+001B>\[2Jy<U\+009B>z\n")
            self.assertFalse(self.ns.shown_module.controls(text))
        removed = "each terminal control character it takes out written by its number, as <U+001B>"
        self.assertIn(f"a.txt: in the diff, {removed}\n", self.text("binary.txt"))
        self.assertIn(f"tool.sh: in the diff, each NUL byte written ␀; in the diff, {removed}\n", self.text("binary.txt"))
        # A NUL byte past the first 8,000, which leaves the file a text for git.
        base = self.origin.commit({"long.txt": "k\n" * 5000 + "\0\x1b7\n"})
        head = self.origin.commit({"long.txt": "k\n" * 5000 + "\0\n"})
        self.write(fixture.FakeGh(self.origin, base, head), head)
        self.assertIn(f"long.txt: in the diff, each NUL byte written ␀; in the diff, {removed}\n", self.text("binary.txt"))
        # A NUL byte away from the change: git takes the file for a binary, and none is in the lines that are shown.
        base = self.origin.commit({"far.sh": "\0\n" + "k\n" * 9 + "\x1b[0m\n", "plain.rs": "one\n"})
        head = self.origin.commit({"far.sh": "\0\n" + "k\n" * 9 + "run\n", "plain.rs": "two\n"})
        said = self.ns.said(self.write(fixture.FakeGh(self.origin, base, head), head))
        self.assertEqual((said["complete"], said["refused"]), ("true", "false"))
        self.assertIn("\n-<U+001B>[0m\n+run\n", self.text("pr.diff"))
        # Nothing is said of a file that is plain text.
        self.assertEqual(self.text("binary.txt"), f"far.sh: in the diff, its bytes shown as text; in the diff, {removed}\n")

    def test_a_file_whose_name_holds_a_control_can_be_renamed_and_removed(self):
        """Git writes ESC in a name as an escape, and a C1 control as it is."""
        kept = "k\n" * 9
        base = self.origin.commit({"n\u009bame.txt": kept, "o\u009bld.txt": "one\n", "a.txt": "a\n"})
        head = self.origin.commit({"name.txt": kept}, removed=["n\u009bame.txt", "o\u009bld.txt"])
        said = self.ns.said(self.write(fixture.FakeGh(self.origin, base, head), head))
        self.assertEqual((said["complete"], said["refused"]), ("true", "false"))
        text = self.text("pr.diff")
        self.assertIn("\nrename from n<U+009B>ame.txt\nrename to name.txt\n", text)
        self.assertIn("\n--- a/o<U+009B>ld.txt\n+++ /dev/null\n", text)
        for file in self.out.rglob("*"):
            self.assertFalse(file.is_file() and self.ns.shown_module.controls(file.read_text()), file.name)
        self.refused(base, {"a.txt": "b\n", "n\u009bew.txt": "new\n"})

    def test_a_file_that_nobody_can_read_is_a_cut_under_its_new_name_too(self):
        tool = b"\0\x1b\xff" + b"k\n" * 9
        base = self.origin.commit({"t\u009bool.bin": tool})
        head = self.origin.commit({"tool.bin": tool + b"\x1b\n"}, removed=["t\u009bool.bin"])
        said = self.ns.said(self.write(fixture.FakeGh(self.origin, base, head), head))
        self.assertEqual((said["complete"], said["cut"]), ("false", "1 file of no known type not displayed"))
        self.assertEqual(self.text("binary.txt"), f"tool.bin: {self.ns.shown_module.UNREAD}\n")

    def test_letters_that_hold_the_byte_of_a_control_are_text(self):
        base = self.origin.commit({"a.rs": "one\n"})
        head = self.origin.commit({"a.rs": "ě ś ⚛ 本\n", "b.dat": b"\xff\x9b\n"})
        self.assertEqual(self.ns.said(self.write(fixture.FakeGh(self.origin, base, head), head))["complete"], "true")


if __name__ == "__main__":
    unittest.main()
