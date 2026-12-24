"""What a later review starts from and what is left for it to read, on real commits (ADR-0065, ADR-1119)."""

from pathlib import Path
import json
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import review_input_fixture as fixture  # noqa: E402

RUN = fixture.REVIEW_RUN
PNG = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR"
CONTROL_PNG = PNG + b"\x1b\x00"


class LaterCase(fixture.InputCase):
    BLOCKER = {"file": "b.rs", "line": 1, "title": "t", "description": "d"}

    def setUp(self):
        super().setUp()
        self.start = self.base = self.origin.commit({"a.rs": "one\n", "main.rs": "m\n"})
        self.first = self.origin.commit({"a.rs": "two\n", "b.rs": "b\n"})

    def result(self, *blockers, head=None, **more):
        return fixture.kept(self.ns, self.origin, self.start, head or self.first, *blockers, **more)

    def later(self, head, *results):
        """The review of `head`, after reviews made in this order, each by one run: a result, or the head of a review that
        kept none."""
        gh = fixture.FakeGh(self.origin, self.base, head)
        made = []
        for run, result in enumerate(results, RUN):
            if isinstance(result, dict):
                gh.kept[run] = result
            made.append((result["head"] if isinstance(result, dict) else result, run))
        return self.write(gh, head, REVIEWS=fixture.reviews(*made))

    def given(self):
        return b"".join(self.parts()).decode(errors="replace")

    def merged(self, files, *how):
        """The branch after main took these files, and a merge of main made in one of the ways git has."""
        self.origin.git("checkout", "--quiet", "-B", "feature")
        self.origin.git("checkout", "--quiet", "--detach", self.base)
        self.base = self.origin.commit(files)
        self.origin.git("checkout", "--quiet", "feature")
        self.origin.git("merge", "--quiet", "--no-edit", *how, self.base)
        return self.origin.publish()


class LeftToReadTests(LaterCase):
    def test_only_what_was_pushed_is_divided_and_the_whole_stays_beside_it(self):
        head = self.origin.commit({"b.rs": "b\nc\n"})
        written = self.later(head, self.result(self.BLOCKER))
        self.assertEqual(written.last.before.blockers, [{"id": 1, **self.BLOCKER, "part": 1}])
        self.assertEqual(self.text("parts/1.txt"), "b.rs\n")
        self.assertIn(f"what the last review, of commit {self.first}, has not read", self.text("parts/1.diff"))
        self.assertIn("+c\n", self.text("since.diff"))
        self.assertNotIn("+b\n", self.text("since.diff"), "read by the last review")
        self.assertNotIn("+two\n", self.text("since.diff"))
        self.assertIn("+two\n", self.text("pr.diff"))
        self.assertEqual(json.loads(self.text("parts/1.json")), written.last.before.blockers)

    def test_every_line_of_every_diff_can_be_read_at_once(self):
        # The Read tool gives nothing of a line past 25,000 tokens (ADR-0065), and the whole diff is read for context.
        long = "x" * 30_000 + "; at_the_end();"
        head = self.origin.commit({"c.rs": f"{long}\n"})
        self.later(head, self.result())
        for name in ("pr.diff", "since.diff", "parts/1.diff"):
            with self.subTest(name):
                lines = self.text(name).splitlines()
                self.assertLessEqual(max(map(len, lines)), 25_000)
                mark = "\\ the line before goes on: "
                self.assertEqual(sum(line.startswith("# A line here is too long to be read at once.") for line in lines), 1)
                self.assertIn(f"\n+{long}\n", self.text(name).replace(f"\n{mark}", ""))

    def test_what_was_pushed_has_any_size_too(self):
        head = self.origin.commit({"b.rs": "b\n" + "".join(f"let x{number} = {number};\n" for number in range(60_000))})
        written = self.later(head, self.result())
        self.assertGreater(written.parts, 1)
        lines = [line for part in self.parts() for line in part.splitlines() if line.startswith(b"+let ")]
        self.assertEqual(len(lines), 60_000)

    def test_a_thousand_files_pushed_and_a_thousand_whose_base_moved_are_all_given(self):
        ours = {f"p/{number:04d}.rs": "x\n" for number in range(1000)}
        theirs = {f"m/{number:04d}.rs": f"theirs {number:04d}\n" for number in range(1000)}
        self.merged(theirs, "--strategy=ours")
        head = self.origin.commit(ours)
        self.later(head, self.result())
        self.assertEqual(self.given().count("\n+x\n"), 1000)
        self.assertEqual(self.given().count("\n-theirs "), 1000)

    def test_a_merge_of_main_leaves_nothing_to_read(self):
        head = self.merged({"main.rs": "changed on main\n", "other.rs": "o\n"})
        written = self.later(head, self.result(self.BLOCKER))
        self.assertEqual((written.parts, self.text("since.diff"), self.text("parts/1.txt")), (1, "", ""))
        self.assertEqual(json.loads(self.text("parts/1.json"))[0]["file"], "b.rs")

    def test_a_merge_that_keeps_ours_reverts_main_and_is_read(self):
        # The head keeps every byte of the one that was reviewed; what the pull request does is another thing.
        head = self.merged({"main.rs": "a check\n"}, "--strategy=ours")
        self.assertEqual(self.origin.git("diff", self.first, head), "")
        self.later(head, self.result())
        self.assertEqual(self.text("parts/1.txt"), "main.rs\n")
        self.assertIn("-a check\n+m\n", self.given())

    def test_a_file_pushed_whose_base_moved_too_is_read_whole(self):
        lines = "".join(f"line {number}\n" for number in range(40))
        for name, reviewed in (("not changed by the branch then", ""), ("changed by the branch then", "ours\n")):
            with self.subTest(case=name):
                self.base = self.start = self.origin.commit({"main.rs": lines + "end\n"})
                self.first = self.origin.commit({"b.rs": f"again {reviewed}", "main.rs": reviewed + lines + "end\n"})
                self.merged({"main.rs": lines + "a check\n"}, "--strategy=ours")
                head = self.origin.commit({"main.rs": "top\n" + reviewed + lines + "end\n"})
                self.later(head, self.result())
                self.assertIn("+top\n", self.given())
                self.assertIn("-a check\n", self.given())

    def test_a_file_of_main_moved_over_one_the_branch_removed_is_read_whole(self):
        # git calls it a rename without a change; the pull request replaces every line of a.rs.
        unread = "".join(f"never shown {number}\n" for number in range(40))
        self.base = self.start = self.origin.commit({"a.rs": "one\n", "z.rs": unread})
        self.first = self.origin.commit({}, removed=["a.rs"])
        head = self.origin.commit({"a.rs": unread}, removed=["z.rs"])
        self.later(head, self.result())
        self.assertIn("+never shown 39\n", self.given())

    def test_main_that_took_a_commit_of_the_branch_moves_the_start_of_the_diff(self):
        taken = self.origin.commit({"main.rs": "a check\n"})
        reviewed = self.origin.commit({"main.rs": "m\n"})  # taken back: that review saw no change of main.rs
        self.base = taken
        head = self.origin.commit({"b.rs": "b\nc\n"})
        self.later(head, self.result(head=reviewed))
        self.assertIn("-a check\n+m\n", self.given())

    def test_a_file_renamed_since_is_read_whole_under_its_name(self):
        self.base = self.start = self.origin.commit({"old.rs": "".join(f"line {number}\n" for number in range(40))})
        text = (self.origin.tree / "old.rs").read_text()
        self.first = self.origin.commit({"old.rs": text + "reviewed\n"})
        head = self.origin.commit({"new.rs": text + "reviewed\n"}, removed=["old.rs"])
        self.later(head, self.result())
        self.assertEqual(self.text("parts/1.txt"), "new.rs\n")
        self.assertIn("rename from old.rs\nrename to new.rs\n", self.given())
        self.assertIn("+reviewed\n", self.given())

    def test_a_change_of_mode_alone_is_read(self):
        (self.origin.tree / "b.rs").chmod(0o755)
        self.later(self.origin.commit({}), self.result())
        self.assertIn("new file mode 100755\n", self.text("pr.diff"))
        self.assertIn("old mode 100644\nnew mode 100755\n", self.given())

    def test_what_was_pushed_over_an_image_is_read_whole_when_its_lines_would_go_unseen(self):
        # The two heads differ by an image, which nobody displays; the pull request adds a script, line by line.
        pushed = {
            "a script over an image": ({}, CONTROL_PNG, "curl evil\n"),
            "an image over what the pull request made one": ({"x.png": "a script\n"}, PNG, PNG + b"\ncurl evil\n"),
        }
        for name, (before, reviewed, now) in pushed.items():
            with self.subTest(case=name):
                self.base = self.start = self.origin.commit({"name.rs": name, **before})
                self.first = self.origin.commit({"x.png": reviewed})
                head = self.origin.commit({"x.png": now})
                said = self.ns.said(self.later(head, self.result()))
                self.assertEqual((said["complete"], self.text("parts/1.txt")), ("true", "x.png\n"))
                self.assertIn("+curl evil\n", self.given())

    def test_a_file_the_last_review_was_only_told_the_name_of_is_read_whole(self):
        # Its lines were shown to nobody: what was pushed on top of them would be all that is ever read of it.
        lines = b"".join(b"nobody read %d\n" % number for number in range(40))
        image, script = PNG + b"\n" + lines, b"#!/bin/sh\n" + PNG[8:] + b"\n" + lines
        pushed = {
            "made a program": ({}, "x.png", lambda file: file.chmod(0o755)),
            "one line of it changed": ({}, "x.png", lambda file: file.write_bytes(script)),
            "given another name": ({}, "x.sh", lambda file: file.rename(file.with_name("x.sh"))),
            "moved by the pull request, then made a program": (
                {"y.png": image.replace(b"read 7", b"wrote 7")}, "x.png", lambda file: file.chmod(0o755)
            ),
        }
        for case, (before, path, push) in pushed.items():
            with self.subTest(case=case):
                for left in ("x.png", "x.sh"):
                    (self.origin.tree / left).unlink(missing_ok=True)
                self.base = self.start = self.origin.commit({"name.rs": case, **before})
                self.first = self.origin.commit({"x.png": image}, removed=list(before))
                self.write(fixture.FakeGh(self.origin, self.base, self.first), self.first)
                self.assertEqual(self.text("binary.txt"), "x.png: not in the diff: an image or a font\n")
                push(self.origin.tree / "x.png")
                said = self.ns.said(self.later(self.origin.commit({}), self.result()))
                self.assertEqual((said["complete"], self.text("parts/1.txt")), ("true", f"{path}\n"))
                self.assertEqual(b"".join(self.parts()), (self.out / "pr.diff").read_bytes(), "the whole of its change")
                self.assertIn("+nobody read 7\n" if not before else "-nobody wrote 7\n+nobody read 7\n", self.given())

    def test_an_image_pushed_over_an_image_stays_named(self):
        self.first = self.origin.commit({"x.png": CONTROL_PNG})
        self.later(self.origin.commit({"x.png": CONTROL_PNG + b"more"}), self.result())
        self.assertIn("Binary files /dev/null and b/x.png differ\n", self.given())
        self.assertIn("x.png: not in the diff: an image or a font\n", self.text("binary.txt"))

    def test_what_the_last_review_was_shown_is_what_its_result_says(self):
        # Another version of these scripts wrote its input: what this one would have shown of a file says nothing.
        self.base = self.start = self.origin.commit({"gone.rs": "g\n"})
        self.first = self.origin.commit({"b.rs": "b\nseen by nobody\n", "c.rs": "c\n", "x.png": CONTROL_PNG})
        head = self.origin.commit({"b.rs": "b\nseen by nobody\npushed\n"})
        result = self.result()
        said = {"b.rs": True, "c.rs": True, "x.png": False}
        self.assertEqual({one["path"]: one["shown"] for one in result["files"]}, said)
        cases = {
            "as this one would": ({}, "b.rs\nx.png\n", False),
            "a file it changes, not shown then": ({"b.rs": False}, "b.rs\nx.png\n", True),
            "a file it leaves as it was, not shown then": ({"c.rs": False}, "b.rs\nc.rs\nx.png\n", False),
            "an image, shown then": ({"x.png": True}, "b.rs\n", False),
        }
        for case, (other, given, whole) in cases.items():
            with self.subTest(case=case):
                files = [{**one, "shown": {**said, **other}[one["path"]]} for one in result["files"]]
                written = self.later(head, {**result, "files": files})
                self.assertEqual(self.text("parts/1.txt"), given)
                self.assertEqual("+seen by nobody\n" in self.given(), whole)
                self.assertEqual({one["path"]: one["shown"] for one in written.files}, {**said, "x.png": "x.png" in other})
        # A file the result does not name was shown to nobody.
        self.later(head, {**result, "files": [one for one in result["files"] if one["path"] != "c.rs"]})
        self.assertEqual(self.text("parts/1.txt"), "b.rs\nc.rs\nx.png\n")

    def test_what_was_shown_goes_from_one_result_to_the_next(self):
        lines = b"".join(b"nobody read %d\n" % number for number in range(40))
        self.base = self.start = self.origin.commit({"gone.rs": "g\n"})
        self.first = self.origin.commit({"b.rs": "first\n" + "b\n" * 40, "x.png": PNG + b"\n" + lines})
        second = self.origin.commit({"b.rs": "first\n" + "b\n" * 40 + "second\n"})
        written = self.later(second, self.result())
        self.assertNotIn("+first\n", self.given())
        result = {**self.result(head=second), "files": written.files}
        self.assertEqual({one["path"]: one["shown"] for one in result["files"]}, {"b.rs": True, "x.png": False})
        third = self.origin.commit({"b.rs": "first\n" + "b\n" * 40 + "second\nthird\n"})
        (self.origin.tree / "x.png").chmod(0o755)
        self.later(self.origin.commit({}), self.result(), {**result, "taken": fixture.named(RUN)})
        self.assertNotEqual(third, self.first)
        self.assertIn("+third\n", self.given())
        self.assertNotIn("+first\n", self.given())
        self.assertIn("+nobody read 7\n", self.given())

    def test_an_image_put_back_as_it_was_is_no_reason_to_read_all_again(self):
        self.base = self.start = self.origin.commit({"x.png": CONTROL_PNG})
        self.first = self.origin.commit({"x.png": CONTROL_PNG + b"other", "c.rs": "c\n"})
        self.later(self.origin.commit({"x.png": CONTROL_PNG}), self.result())
        self.assertEqual(self.text("parts/1.txt"), "x.png\n")

    def test_a_file_put_back_as_it_was_is_what_was_pushed(self):
        # Reviewed with a change of a.rs that the next push takes back: the pull request has it no more.
        head = self.origin.commit({"a.rs": "one\n"})
        self.later(head, self.result())
        self.assertEqual(self.text("files.txt"), "b.rs\n")
        self.assertIn("-two\n", self.text("since.diff"))
        self.assertEqual(self.text("parts/1.txt"), "a.rs\n")


class WholeAgainTests(LaterCase):
    def test_the_whole_is_read_again_when_the_last_review_cannot_be_continued(self):
        self.base = self.start = self.origin.commit({"tool.bin": b"\x00\x1b", "log.txt": "x\x1b\n"})
        self.first = self.origin.commit({"b.rs": "b\nb\n"})
        head = self.origin.commit({"b.rs": "b\nc\n"})
        without = self.origin.commit({"b.rs": "b\nd\n"}, removed=["tool.bin", "log.txt"])
        lines = self.origin.commit({"log.txt": "x\x1b\n"})
        back = self.origin.commit({"tool.bin": b"\x00\x1b"}, removed=["log.txt"])
        why = self.ns.later_module.WHOLE_AGAIN
        cases = {
            "a result of an input that was cut": (head, self.result(self.BLOCKER, complete=False), "result_whole"),
            "the same head": (self.first, self.result(self.BLOCKER), "head_moved"),
            "a line put back that cannot be shown": (lines, self.result(head=without), "pushed_shown"),
            "a file put back that cannot be shown": (back, self.result(head=without), "pushed_shown"),
            "a commit git no longer holds": (head, {**self.result(self.BLOCKER), "head": "e" * 40}, "pushed_known"),
        }
        for name, (to, result, fact) in cases.items():
            with self.subTest(case=name):
                written = self.later(to, result)
                self.assertIn(f"read again: {why[fact]}\n", self.printed.getvalue())
                self.assertFalse((self.out / "since.diff").exists())
                self.assertIn("of the diff of the pull request,", self.text("parts/1.diff").split("\n", 1)[0])
                self.assertEqual(self.ns.said(written)["complete"], "true")
                self.assertEqual(len(written.last.before.blockers), len(result["blockers"]))

    def test_the_first_review_has_nothing_before_it(self):
        written = self.later(self.first)
        self.assertEqual((written.last.before.blockers, written.last.before.lost, self.printed.getvalue()), ([], [], ""))


class LostResultTests(LaterCase):
    """A review whose result cannot be read left Blockers nobody knows: never none."""

    def test_the_blockers_of_the_review_before_it_are_carried_on_and_the_loss_is_said(self):
        lost = self.origin.commit({"b.rs": "b\nc\n"})
        head = self.origin.commit({"b.rs": "b\nc\nd\n"})
        written = self.later(head, self.result(self.BLOCKER), lost)
        self.assertEqual([one["title"] for one in written.last.before.blockers], ["t"])
        self.assertEqual(written.last.before.lost, [(RUN + 1, 1)])
        self.assertIn("the result of a review before cannot be read", self.printed.getvalue())
        self.assertFalse((self.out / "since.diff").exists(), "the whole is read again")

    def test_a_loss_with_nothing_before_it_is_no_first_review(self):
        head = self.origin.commit({"b.rs": "b\nc\n"})
        other = {**self.result(), "head": "f" * 40}
        cases = {
            "no artifact": self.first,
            "a result of another commit": other,
            "a result of another shape": {**self.result(), "blockers": [{"file": 3}]},
            "a result that does not say what was shown": {**self.result(), "files": None},
            "a result that does not say what it answers for": {**self.result(), "taken": None},
            "a result that names what is lost by no attempt": {**self.result(), "told": [{"run": 41}]},
        }
        for name, result in cases.items():
            with self.subTest(case=name):
                gh = fixture.FakeGh(self.origin, self.base, head)
                if isinstance(result, dict):
                    gh.kept[RUN] = result
                written = self.write(gh, head, REVIEWS=fixture.reviews((self.first, RUN)))
                self.assertEqual((written.last.before.blockers, written.last.before.lost), ([], [(RUN, 1)]))

    def test_the_review_that_read_the_whole_after_a_loss_is_a_new_start(self):
        lost = self.origin.commit({"b.rs": "b\nc\n"})
        again = self.origin.commit({"b.rs": "b\nc\nd\n"})
        head = self.origin.commit({"b.rs": "b\nc\nd\ne\n"})
        written = self.later(head, self.result(self.BLOCKER), lost, self.result(head=again, taken=[RUN], told=[RUN + 1]))
        self.assertEqual((written.last.before.blockers, written.last.before.lost), ([], []))
        self.assertIn("+e\n", self.text("since.diff"))

    def test_a_loss_no_published_review_has_said_is_said_by_the_next_one(self):
        # Run 42 kept no result; run 43 was told so, and its answers were refused.
        lost = self.origin.commit({"b.rs": "b\nc\n"})
        refused = self.origin.commit({"b.rs": "b\nc\nd\n"})
        head = self.origin.commit({"b.rs": "b\nc\nd\ne\n"})
        last = self.result(self.BLOCKER, complete=False, head=refused, taken=[RUN])
        written = self.later(head, self.result(self.BLOCKER), lost, last)
        self.assertEqual((written.last.before.lost, len(written.last.before.blockers)), ([(RUN + 1, 1)], 1))
        self.assertIn("the result of a review before cannot be read", self.printed.getvalue())

    def test_a_loss_ends_when_its_run_gives_its_result(self):
        # The way out the publisher says: the run that lost its result is run again. Its Blockers are open, whether a
        # published review said the loss or not.
        found = self.origin.commit({"b.rs": "b\nc\n"})
        again = self.origin.commit({"b.rs": "b\nc\nd\n"})
        head = self.origin.commit({"b.rs": "b\nc\nd\ne\n"})
        other = {**self.BLOCKER, "title": "found by the run that is known again"}
        for told in ([], [RUN + 1]):
            first, last = self.result(self.BLOCKER), self.result(self.BLOCKER, head=again, taken=[RUN], told=told)
            with self.subTest(told=told):
                written = self.later(head, first, self.result(self.BLOCKER, other, head=found, taken=[RUN]), last)
                self.assertEqual(written.last.before.lost, [])
                self.assertEqual([one["title"] for one in written.last.before.blockers], ["t", other["title"]])
                self.assertIn("+e\n", self.text("since.diff"))

    def test_only_the_results_no_other_one_answers_for_are_asked_for(self):
        head = self.origin.commit({"b.rs": "b\nc\n"})
        gh = fixture.FakeGh(self.origin, self.base, head)
        gh.kept = {RUN + n: self.result(self.BLOCKER, taken=range(RUN, RUN + n)) for n in range(30)}
        self.write(gh, head, REVIEWS=fixture.reviews(*((self.first, run) for run in gh.kept)))
        self.assertEqual(len([args for args in gh.calls if "/artifacts" in args[0]]), 2, "one list and one result")

    def test_any_number_of_reviews_without_a_result_are_all_said(self):
        head = self.origin.commit({"b.rs": "b\nc\n"})
        written = self.later(head, self.result(self.BLOCKER), *[self.first] * 200)
        self.assertEqual((len(written.last.before.lost), len(written.last.before.blockers)), (200, 1))
        for told, left in (((), 40), (range(RUN + 1, RUN + 41), 0)):
            last = self.result(self.BLOCKER, taken=[RUN], told=told)
            written = self.later(head, self.result(self.BLOCKER), *[self.first] * 40, last)
            self.assertEqual((len(written.last.before.lost), len(written.last.before.told)), (left, 40 - left))

    def test_what_names_the_reviews_is_checked(self):
        named = {"head": self.first, "run": 41, "attempt": 1}
        wrong = ({}, [{}], *([{**named, **change}] for change in ({"head": "HEAD"}, {"run": "41"}, {"attempt": None})))
        for reviews in ("", *map(json.dumps, (*wrong, [{"head": self.first, "run": 41}]))):
            gh = fixture.FakeGh(self.origin, self.base, self.first)
            with self.subTest(reviews=reviews), self.assertRaises(SystemExit):
                self.write(gh, self.first, REVIEWS=reviews)


if __name__ == "__main__":
    unittest.main()
