"""Which change of a file that judges pull requests is the update of an action, and nothing else (ADR-0063).

Each file is given as the two versions that a merge has of it. GitHub is played by the tags it names a commit for; each
version that is not among them is one it does not know, which it answers with HTTP 422.
"""

from itertools import product
from pathlib import Path
import json
import sys
from types import SimpleNamespace
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(ROOT / "scripts/tests")]
from ci_action_pins import Change, is_later, pin_of, unread, updates_alone  # noqa: E402
from ci_decisions import decide  # noqa: E402
from ci_github import Refused, Unanswered  # noqa: E402

REVIEW, GATE = ".github/workflows/claude-review.yml", ".github/workflows/pipeline.yml"
OLD, NEW, NEWER, MOVED = "1" * 40, "2" * 40, "3" * 40, "4" * 40
PLAIN, PROGRAM, LINK, NONE = "100644", "100755", "120000", "000000"


def tag(action, version):
    return f"/repos/{action}/commits/refs/tags/{version}"


def pin(action, commit, version):
    return f"uses: {action}@{commit} # {version}"


def workflow(*pins, more="      - run: ls\n"):
    return "jobs:\n  one:\n    steps:\n" + "".join(f"      - {one}\n" for one in pins) + more


CHECKOUT, CACHE = pin("actions/checkout", OLD, "v7.0.1"), pin("actions/cache/save", OLD, "v6.1.0")
UPDATE = pin("actions/checkout", NEW, "v7.0.2")
BEFORE = workflow(CHECKOUT, CACHE)
TAGS = {
    tag("actions/checkout", "v7.0.2"): {"sha": NEW},
    tag("actions/checkout", "v8"): {"sha": NEWER},
    tag("actions/checkout", "v7.0.1"): {"sha": MOVED},
    tag("actions/checkout", "v7"): {"sha": NEW},
    tag("actions/cache", "v6.2.0"): {"sha": NEW},
    tag("someone/checkout", "v8"): {"sha": NEWER},
}


class GitHub:
    def __init__(self, tags):
        self.tags, self.asked = tags, []

    def request(self, method, path, body=None):
        self.asked.append(path)
        if method != "GET" or path not in self.tags:
            raise Refused(f"GitHub {method} {path}: HTTP 422", 422)
        return self.tags[path]


def version(path, before, after, old_mode=PLAIN, mode=PLAIN):
    """A file in two versions."""
    return SimpleNamespace(path=path, before=(old_mode, before), after=(mode, after))


class Git:
    """A repository with these files, where the two sides are `before` and `after`."""

    def __init__(self, files):
        self.files, self.read = {file.path: vars(file) for file in files}, []

    def is_plain(self, side, path):
        return self.files[path][side][0] == PLAIN

    def content(self, side, path):
        self.read.append(path)
        held = self.files[path][side][1]
        return held if isinstance(held, bytes) else held.encode()


class UpdatesAloneTests(unittest.TestCase):
    def said(self, *files, tags=TAGS):
        self.github, self.git = GitHub(tags), Git(files)
        return updates_alone(Change(self.git, "before", "after", list(self.git.files)), self.github)

    def held(self, path, after, before=BEFORE, **more):
        """What the owner is told of the change of one file, after its name."""
        found = self.said(version(path, before, after), **more)
        self.assertFalse(found.alone)
        self.assertTrue(found.about.startswith(json.dumps(path)), found.about)
        return found.about.removeprefix(json.dumps(path)).removeprefix("; ")

    def test_no_file_is_no_change(self):
        self.assertEqual(self.said(), (True, "", []))
        self.assertEqual(self.github.asked, [])

    def test_updates_of_actions_alone_are_told_with_their_commit(self):
        after = workflow(UPDATE, pin("actions/cache/save", NEW, "v6.2.0"))
        found = self.said(version(REVIEW, BEFORE, after), version(GATE, BEFORE, after))
        told = [f"actions/cache/save v6.2.0, {NEW}", f"actions/checkout v7.0.2, {NEW}"]
        self.assertEqual(found, (True, "", told))
        # Two files and four lines name two versions: GitHub is asked for each once.
        self.assertCountEqual(self.github.asked, [tag("actions/checkout", "v7.0.2"), tag("actions/cache", "v6.2.0")])

    def test_one_line_of_any_other_kind_is_told_whatever_is_updated_beside_it(self):
        for what, after in {
            "a command": workflow(UPDATE, CACHE, more="      - run: rm -r /\n"),
            "a line more": workflow(UPDATE, CACHE, more="      - run: ls\n        shell: sh\n"),
            "a line less": workflow(UPDATE, CACHE, more=""),
            "two lines that change places": workflow(CACHE, UPDATE),
            "a condition in the place of a step": workflow(UPDATE + "\n        if: false", CACHE, more=""),
            "no line at the end": workflow(UPDATE, CACHE, more="      - run: ls"),
            "a pin somewhere else in the line": workflow(UPDATE, f" {CACHE}"),
            "a byte that is no text": workflow(UPDATE, CACHE, more="").encode() + b"      - run: l\xff\n",
            "a byte that is no text in the pin": workflow(UPDATE, CACHE).encode().replace(b"v7.0.2", b"v7.0.2\xff"),
        }.items():
            with self.subTest(what):
                self.held(REVIEW, after)

    def test_every_file_with_another_change_is_named_once_and_no_other(self):
        rewritten = workflow(UPDATE, pin("actions/cache/save", MOVED, "v6.2.0"), more="      - run: id\n")
        found = self.said(
            version(REVIEW, BEFORE, rewritten), version(GATE, BEFORE, BEFORE.replace(CHECKOUT, UPDATE)),
            version("a\n::error::b", "1", "2"),
        )
        why = f"actions/cache/save: v6.2.0 is the commit {NEW}, and the pin runs {MOVED}"
        self.assertEqual((found.alone, found.about), (False, f'"{REVIEW}", "a\\n::error::b"; {why}'))

    def test_a_pin_that_is_no_update_is_told_with_its_reason(self):
        asked = "GitHub GET /repos/actions/checkout/commits/refs/tags"
        for line, why in {
            pin("actions/checkout", MOVED, "v7.0.2"):
                f"actions/checkout: v7.0.2 is the commit {NEW}, and the pin runs {MOVED}",
            pin("actions/checkout", NEW, "v7.0.3"):
                f"actions/checkout: GitHub names no commit for v7.0.3 ({asked}/v7.0.3: HTTP 422)",
            pin("someone/checkout", NEWER, "v8"): "someone/checkout takes the place of actions/checkout",
            pin("actions/checkout/sub", NEWER, "v8"): "actions/checkout/sub takes the place of actions/checkout",
            # Forty digits are a number as well: what is asked for is the tag of that name, not the commit.
            pin("actions/checkout", NEW, NEW):
                f"actions/checkout: GitHub names no commit for {NEW} ({asked}/{NEW}: HTTP 422)",
            # The tag of the version that was pinned gives another commit now: nobody released a new one.
            pin("actions/checkout", MOVED, "v7.0.1"): "actions/checkout v7.0.1 is no later version than v7.0.1",
            pin("actions/checkout", NEW, "v7"): "actions/checkout v7 is no later version than v7.0.1",
            # In these forms a line says of itself which commit is right, or says nothing.
            pin("actions/checkout", "a" * 40, "a" * 40): "",
            pin("actions/checkout", NEW, "main"): "",
            f"uses: actions/checkout@{NEW}": "",
            "uses: actions/checkout@v8 # v8": "",
            f"uses: 'actions/checkout@{NEWER}' # v8": "",
            pin("actions/checkout", NEWER, "v8 "): "",
        }.items():
            with self.subTest(line=line):
                self.assertEqual(self.held(REVIEW, workflow(line, CACHE)), why)

    def test_an_answer_that_is_no_commit_is_none(self):
        for answer in ({"sha": "v7.0.2"}, {"sha": None}, {}, [], None):
            with self.subTest(answer=answer):
                why = self.held(REVIEW, workflow(UPDATE, CACHE), tags={tag("actions/checkout", "v7.0.2"): answer})
                self.assertIn("GitHub names no commit for v7.0.2 (GitHub did not return a full commit SHA)", why)

    def test_a_github_that_does_not_answer_says_nothing_of_the_pin(self):
        with mock.patch.object(GitHub, "request", side_effect=Unanswered("GitHub GET /x: HTTP 503")):
            with self.assertRaisesRegex(Unanswered, "HTTP 503"):
                self.said(version(REVIEW, BEFORE, workflow(UPDATE, CACHE)))

    def test_a_refusal_that_is_not_of_the_tag_says_nothing_of_the_pin(self):
        """The credential is wrong, or may not read: the pin can be right."""
        for status, held in ((404, True), (422, True), (401, False), (403, False), (409, False)):
            refused = Refused(f"GitHub GET /x: HTTP {status}", status)
            with self.subTest(status), mock.patch.object(GitHub, "request", side_effect=refused):
                if held:
                    why = f"GitHub names no commit for v7.0.2 (GitHub GET /x: HTTP {status})"
                    self.assertIn(why, self.held(REVIEW, workflow(UPDATE, CACHE)))
                else:
                    with self.assertRaisesRegex(Refused, f"HTTP {status}"):
                        self.said(version(REVIEW, BEFORE, workflow(UPDATE, CACHE)))

    def test_nothing_is_asked_of_a_line_that_is_no_update_whatever_the_answer(self):
        self.held(REVIEW, workflow(pin("someone/checkout", NEWER, "v8"), CACHE))
        self.assertEqual(self.github.asked, [])

    def test_a_pin_where_github_runs_no_action_is_a_change_like_any_other(self):
        for path in ("SECURITY.md", "scripts/ci_judges.py", ".github/claude-review/pins.yml", "ci.json, docs_paths"):
            with self.subTest(path=path):
                self.assertEqual(self.held(path, workflow(UPDATE, CACHE)), "")
                self.assertEqual(self.git.read, [])

    def test_a_file_that_comes_goes_or_is_no_plain_file_on_a_side_is_not_read(self):
        for modes in product((PLAIN, PROGRAM, LINK, NONE), repeat=2):
            if modes != (PLAIN, PLAIN):
                with self.subTest(modes=modes):
                    one = version(REVIEW, BEFORE, workflow(UPDATE, CACHE), *modes)
                    self.assertEqual(self.said(one), (False, json.dumps(REVIEW), []))
                    self.assertEqual(self.git.read, [])


class PinTests(unittest.TestCase):
    def test_versions_are_compared_as_numbers(self):
        rising = ["v0", "v0.0.1", "v0.9", "v0.10", "v1", "v1.0.1", "v1.1", "2", "v7.0.1", "v7.0.02", "v10", "9" * 5000]
        for (low, before), (high, later) in product(enumerate(rising), repeat=2):
            with self.subTest(before=before[:9], later=later[:9]):
                self.assertEqual(is_later(later, before), high > low)
        for same in ("1", "v1.0", "v01.0.0"):
            self.assertFalse(is_later(same, "v1") or is_later("v1", same))

    def test_a_pin_is_a_whole_line_and_its_action_is_no_path_through_the_api(self):
        self.assertEqual(pin_of(f"      - {CHECKOUT}").action, "actions/checkout")
        self.assertEqual(pin_of(f"        {CACHE}")[1:3], ("actions/cache", "/save"))
        for line in (
            CHECKOUT + "\n", CHECKOUT + "\r", CHECKOUT + ".", f"\t{CHECKOUT}", f"a {CHECKOUT}", f"# {CHECKOUT}",
            pin("actions/..", OLD, "v1"), pin("../x", OLD, "v1"), pin("actions", OLD, "v1"), pin("a/b", "A" * 40, "v1"),
            pin("a/b", OLD, "v1.x"), pin("a/b", OLD, "v1-rc1"), pin("a/b", OLD, "v1."), pin("a/b", OLD, "v١"),
        ):
            with self.subTest(line=line):
                self.assertIsNone(pin_of(line))

    def test_a_line_that_runs_an_action_in_another_form_is_told_apart_from_one_that_runs_none(self):
        for line, what in {
            f"  - uses: a/b@{OLD}": f"a/b@{OLD}",
            '  - "uses" : "a/b@main"': "a/b@main",
            "uses: docker://alpine:3 # v3": "docker://alpine:3",
            f"  - {CHECKOUT}": None, "uses: ./.github/actions/x": None, "  run: ls": None, "# uses: a/b@v1": None,
        }.items():
            with self.subTest(line=line):
                self.assertEqual(unread(line), what)

    def test_only_a_later_version_of_the_same_action_at_its_own_commit_is_an_update(self):
        names = ("pins", "same_action", "later", "of_the_version")
        updates = [
            facts for facts in product((False, True), repeat=4)
            if decide("action_update", "difference", **dict(zip(names, facts))) == "update"
        ]
        self.assertEqual(updates, [(True, True, True, True)])
        said = {facts: decide("action_update", "pin", answered=facts[0], same_commit=facts[1])
                for facts in product((False, True), repeat=2)}
        self.assertEqual(
            said, {(0, 0): "unknown", (0, 1): "unknown", (1, 0): "different", (1, 1): "same"}
        )
        together = [decide("action_update", "differences", some_rewrite=some) for some in (False, True)]
        self.assertEqual(together, ["updates_alone", "rewritten"])


if __name__ == "__main__":
    unittest.main()
