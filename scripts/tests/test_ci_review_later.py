"""What a later review starts from and what is left for it to read, on real commits (ADR-0064, ADR-1119)."""

from pathlib import Path
import json
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import review_input_fixture as fixture  # noqa: E402

RUN = fixture.REVIEW_RUN


class LaterCase(fixture.InputCase):
    BLOCKER = {"file": "b.rs", "line": 1, "title": "t", "description": "d"}

    def setUp(self):
        super().setUp()
        self.start = self.base = self.origin.commit({"a.rs": "one\n", "main.rs": "m\n"})
        self.first = self.origin.commit({"a.rs": "two\n", "b.rs": "b\n"})

    def result(self, *blockers, complete=True, head=None, base=None):
        return {"head": head or self.first, "base": base or self.start, "complete": complete, "blockers": list(blockers)}

    def later(self, head, *results):
        """The review of `head`, after reviews made in this order: each a result, or the head of one that kept none."""
        gh = fixture.FakeGh(self.origin, self.base, head)
        made = []
        for run, result in enumerate(results, RUN):
            if isinstance(result, dict):
                gh.kept[run] = result
            made.append((result["head"] if isinstance(result, dict) else result, run))
        return self.write(gh, head, REVIEWS=fixture.reviews(*made))

    def given(self):
        return b"".join(self.parts()).decode()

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
        self.assertEqual(written.last.blockers, [{"id": 1, **self.BLOCKER, "part": 1}])
        self.assertEqual(self.text("parts/1.txt"), "b.rs\n")
        self.assertIn(f"what the last review, of commit {self.first}, has not read", self.text("parts/1.diff"))
        self.assertIn("+c\n", self.text("since.diff"))
        self.assertNotIn("+b\n", self.text("since.diff"), "read by the last review")
        self.assertNotIn("+two\n", self.text("since.diff"))
        self.assertIn("+two\n", self.text("pr.diff"))
        self.assertEqual(json.loads(self.text("parts/1.json")), written.last.blockers)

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

    def test_a_file_put_back_as_it_was_is_what_was_pushed(self):
        # Reviewed with a change of a.rs that the next push takes back: the pull request has it no more.
        head = self.origin.commit({"a.rs": "one\n"})
        self.later(head, self.result())
        self.assertEqual(self.text("files.txt"), "b.rs\n")
        self.assertIn("-two\n", self.text("since.diff"))
        self.assertEqual(self.text("parts/1.txt"), "a.rs\n")


class WholeAgainTests(LaterCase):
    def test_the_whole_is_read_again_when_the_last_review_cannot_be_continued(self):
        head = self.origin.commit({"b.rs": "b\nc\n"})
        controls = self.origin.commit({"b.rs": "x\x1b\n"})
        cleaned = self.origin.commit({"b.rs": "b\nc\n"})
        why = self.ns.later_module.WHOLE_AGAIN
        cases = {
            "a result of an input that was cut": (head, self.result(self.BLOCKER, complete=False), "result_whole"),
            "the same head": (self.first, self.result(self.BLOCKER), "head_moved"),
            "a diff that cannot be shown": (cleaned, self.result(head=controls), "pushed_known"),
            "a commit git no longer holds": (head, self.result(self.BLOCKER, head="e" * 40), "pushed_known"),
            "a start git no longer holds": (head, self.result(base="e" * 40), "pushed_known"),
        }
        for name, (to, result, fact) in cases.items():
            with self.subTest(case=name):
                written = self.later(to, result)
                self.assertIn(f"read again: {why[fact]}\n", self.printed.getvalue())
                self.assertFalse((self.out / "since.diff").exists())
                self.assertIn("of the diff of the pull request,", self.text("parts/1.diff").split("\n", 1)[0])
                self.assertEqual(self.ns.said(written)["complete"], "true")
                self.assertEqual(len(written.last.blockers), len(result["blockers"]))

    def test_the_first_review_has_nothing_before_it(self):
        written = self.later(self.first)
        self.assertEqual((written.last.blockers, written.last.lost, self.printed.getvalue()), ([], [], ""))


class LostResultTests(LaterCase):
    """A review whose result cannot be read left Blockers nobody knows: never none."""

    def test_the_blockers_of_the_review_before_it_are_carried_on_and_the_loss_is_said(self):
        lost = self.origin.commit({"b.rs": "b\nc\n"})
        head = self.origin.commit({"b.rs": "b\nc\nd\n"})
        written = self.later(head, self.result(self.BLOCKER), lost)
        self.assertEqual([one["title"] for one in written.last.blockers], ["t"])
        self.assertEqual(self.ns.said(written)["lost"], f"[{RUN + 1}]")
        self.assertIn("the result of a review before cannot be read", self.printed.getvalue())
        self.assertFalse((self.out / "since.diff").exists(), "the whole is read again")

    def test_a_loss_with_nothing_before_it_is_no_first_review(self):
        head = self.origin.commit({"b.rs": "b\nc\n"})
        other = {**self.result(), "head": "f" * 40}
        cases = {
            "no artifact": self.first,
            "a result of another commit": other,
            "a result of another shape": {**self.result(), "blockers": [{"file": 3}]},
            "a result that names no start": {**self.result(), "base": None},
        }
        for name, result in cases.items():
            with self.subTest(case=name):
                gh = fixture.FakeGh(self.origin, self.base, head)
                if isinstance(result, dict):
                    gh.kept[RUN] = result
                written = self.write(gh, head, REVIEWS=fixture.reviews((self.first, RUN)))
                self.assertEqual((written.last.blockers, written.last.lost), ([], [RUN]))

    def test_the_review_that_read_the_whole_after_a_loss_is_a_new_start(self):
        lost = self.origin.commit({"b.rs": "b\nc\n"})
        again = self.origin.commit({"b.rs": "b\nc\nd\n"})
        head = self.origin.commit({"b.rs": "b\nc\nd\ne\n"})
        written = self.later(head, self.result(self.BLOCKER), lost, self.result(head=again))
        self.assertEqual((written.last.blockers, written.last.lost), ([], []))
        self.assertIn("+e\n", self.text("since.diff"))

    def test_a_thousand_reviews_without_a_result_are_all_said(self):
        head = self.origin.commit({"b.rs": "b\nc\n"})
        written = self.later(head, self.result(self.BLOCKER), *[self.first] * 1000)
        self.assertEqual((len(written.last.lost), len(written.last.blockers)), (1000, 1))

    def test_what_names_the_reviews_is_checked(self):
        for reviews in ("", "{}", "[{}]", '[{"head": "HEAD", "run": 41}]', f'[{{"head": "{self.first}", "run": "41"}}]'):
            gh = fixture.FakeGh(self.origin, self.base, self.first)
            with self.subTest(reviews=reviews), self.assertRaises(SystemExit):
                self.write(gh, self.first, REVIEWS=reviews)


if __name__ == "__main__":
    unittest.main()
