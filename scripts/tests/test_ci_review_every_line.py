"""Every line a pull request adds or takes away was given to a review, whatever became of its files (ADR-0065).

One file for each combination of what it was: on the base at the last review, in the pull request then, on the base now
and in the pull request now. All of them are in one pull request, reviewed twice, so the test is exhaustive over these
kinds and not a list of the cases somebody thought of.
"""

from itertools import product
from pathlib import Path
import subprocess
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import review_input_fixture as fixture  # noqa: E402

IMAGE = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\n"
# What a file can be, with a name an image has: its first bytes, its mode, and the line that differs from the others.
KINDS = {
    "absent": None,
    "an image": (IMAGE, 0o644, "one"),
    "another image": (IMAGE, 0o644, "other"),
    "an image that is a program": (IMAGE, 0o755, "one"),
    "a script with a NUL byte": (b"\x00#!/bin/sh\n", 0o644, "one"),
    "a script": (b"#!/bin/sh\n", 0o644, "one"),
}
ON_THE_BASE = ("absent", "an image", "a script with a NUL byte", "a script")
LINES = 20  # more than the three lines git gives around a change, so that a change does not show the whole file


class EveryLineTests(fixture.InputCase):
    def commit(self, cases, moment):
        for number, case in enumerate(cases):
            file, kind = self.origin.tree / f"{number}.png", KINDS[case[moment]]
            file.unlink(missing_ok=True)
            if kind is not None:
                start, mode, differs = kind
                lines = [f"line {number}.{rank}\n" for rank in range(LINES)] + [f"{differs} {number}\n"]
                file.write_bytes(start + "".join(lines).encode())
                file.chmod(mode)
        return self.origin.commit({"moment.rs": f"{moment}\n"})

    def lines(self, diff):
        """The lines a diff adds or takes away, file by file, each NUL byte as the sessions are shown it."""
        found, path = {}, None
        for line in diff.replace(b"\0", "␀".encode()).split(b"\n"):
            if line.startswith(b"diff --git "):
                path = line.rsplit(b" b/", 1)[1].decode()
            elif line.startswith((b"+", b"-")) and not line.startswith((b"+++ ", b"--- ")):
                found.setdefault(path, set()).add(line)
        return found

    def test_no_line_of_the_pull_request_is_left_unread_by_two_reviews(self):
        cases = list(product(ON_THE_BASE, KINDS, ON_THE_BASE, KINDS))
        start = self.commit(cases, 0)
        first = self.commit(cases, 1)
        self.origin.git("branch", "feature")
        self.origin.git("checkout", "--quiet", "--detach", start)
        base = self.commit(cases, 2)
        self.origin.git("checkout", "--quiet", "feature")
        self.origin.git("merge", "--quiet", "--no-edit", "-s", "ours", base)
        head = self.commit(cases, 3)

        given = {}
        gh = fixture.FakeGh(self.origin, start, first)
        for review in (1, 2):
            written = self.write(gh, first, REVIEWS="[]") if review == 1 else self.write(
                gh, head, REVIEWS=fixture.reviews((first, fixture.REVIEW_RUN))
            )
            self.assertEqual(self.ns.said(written)["complete"], "true")
            for path, lines in self.lines(b"\n".join(self.parts())).items():
                given.setdefault(path, set()).update(lines)
            gh = fixture.FakeGh(self.origin, base, head)
            gh.kept[fixture.REVIEW_RUN] = {
                "head": first, "complete": True, "blockers": [], "taken": [], "told": [], "files": written.files,
            }
        self.assertTrue((self.out / "since.diff").exists(), "the second review starts from the first")

        told = self.text("binary.txt").splitlines()
        named = {line.split(":", 1)[0] for line in told if line.endswith("not in the diff: an image or a font")}
        raw = subprocess.run(
            ["git", "diff", "--text", "-M", base, head], cwd=self.origin.tree, capture_output=True, check=True
        ).stdout
        unread = {
            f"{path}: {' | '.join(cases[int(path.split('.')[0])])}": sorted(lines - given.get(path, set()))[:2]
            for path, lines in self.lines(raw).items()
            if path not in named and path != "moment.rs" and lines - given.get(path, set())
        }
        self.assertEqual(unread, {})
        self.assertLess(len(named), len(cases) / 2, "most of these files show their lines")


if __name__ == "__main__":
    unittest.main()
