"""The list of what judges pull requests holds each file a verdict depends on, found in the workflows (ADR-0065)."""

from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

TESTS = Path(__file__).resolve().parent
sys.path[:0] = [str(TESTS.parent), str(TESTS)]
import review_files  # noqa: E402
import ci_judges  # noqa: E402


class TheListIsWholeTests(unittest.TestCase):
    """The judges are found in the workflows and in what their programs load, then looked for in the list."""

    def test_every_file_a_verdict_depends_on_is_held(self):
        held, found = ci_judges.JUDGES, review_files.judges()
        self.assertEqual([path for path in sorted(found) if not ci_judges._judging(path)], [])
        # Each name of the list holds a file that is there: a renamed script leaves none behind.
        self.assertEqual([name for name in held if not any(path.startswith(name) for path in found)], [])

    def test_what_is_left_aside_is_named_by_the_reviews_or_the_merge(self):
        # A reason that no longer applies would hide the file on the day it judges.
        self.assertEqual(set(review_files.ASIDE) - review_files.judges(aside=()), set())

    def test_the_search_reaches_what_is_known_to_judge(self):
        found = review_files.judges()
        for path in (
            "scripts/ci_review_decisions.py",
            "scripts/ci_review_git.py",
            ".github/claude/answer.py",
            ".github/claude-review/managed-settings.json",
            ".github/claude-security-review/findings.schema.json",
            ".github/claude-security-review/scan-instructions.txt",
            ".github/workflows/claude-review-request.yml",
            ".github/workflows/claude-security-review.yml",
            ".github/workflows/pipeline-post-merge.yml",
            ".claude/commands/review-pr.md",
            "CONTRIBUTING.md",
            "docs/ASSURANCE-CASE.md",
        ):
            self.assertIn(path, found)

    def test_a_document_sends_to_others_by_any_of_their_names_and_no_list_finds_itself(self):
        files = {"docs/a.md", "docs/b.md", "c.md", "docs/d.txt", "scripts/x.py", "docs/adr/e.md"}
        with tempfile.TemporaryDirectory() as folder, patch.object(review_files, "ROOT", Path(folder)):
            (Path(folder) / "docs").mkdir()
            (Path(folder) / "docs/a.md").write_text(
                "See @c.md, [b](b.md#part), `docs/d.txt` and (../docs/adr/e.md). Run scripts/x.py. Not docs/b.mdx.\n"
            )
            self.assertEqual(
                review_files.in_document("docs/a.md", files), {"docs/b.md", "c.md", "docs/d.txt", "docs/adr/e.md"}
            )
        self.assertEqual(review_files.in_program("", 'JUDGES = ("c.md",)\nMEMORY = ("docs/a.md",)', files), set())
        self.assertEqual(review_files.in_program("", 'READ = ("c.md",)', files), {"c.md"})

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
