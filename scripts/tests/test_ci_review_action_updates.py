"""The update of an action that the judges run merges without a person, and every other change of a judge waits for the
owner (ADR-0063): from the commits of a pull request to the answer of the resolver. test_ci_review_action_pins.py has
the cases of one line.
"""

from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
import json
import re
import sys
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(ROOT / "scripts/tests")]
import ci_judges  # noqa: E402
from ci_action_pins import pin_of  # noqa: E402
from ci_github import Unanswered  # noqa: E402
from proof_inputs import WORKFLOW as PROOF  # noqa: E402
from proved_commits import CODE, READER, RULE, Commits, changed  # noqa: E402
from test_ci_judges import OTHERS, OWNER  # noqa: E402
from test_ci_proved_together import CONFLICT, STALE, FakeGitHub, Resolved, brought  # noqa: E402
from test_ci_review_action_pins import (  # noqa: E402
    BEFORE, CHECKOUT, GATE, MOVED, NEW, NEWER, REVIEW, TAGS, UPDATE, pin, workflow,
)

LATER = "post-merge: what judges runs a later version of an action: "
UPDATED = BEFORE.replace(CHECKOUT, UPDATE)
REWRITTEN = BEFORE.replace("run: ls", "run: id")


class ActionUpdatesTests(Resolved):
    def setUp(self):
        tags = mock.patch.object(FakeGitHub, "tags", TAGS)
        tags.start()
        self.addCleanup(tags.stop)

    def resolve(self, commits, reviewed=True):
        self.printed = StringIO()
        with redirect_stdout(self.printed):
            return super().resolve(commits, reviewed)

    def of(self, brings, **history):
        return {"has": {path: BEFORE for path in (REVIEW, GATE, PROOF)}, "brings": brings, **history}

    def is_the_owners(self, about, brings, **history):
        self.assertIn(f"({about})", self.held(OWNER, **self.of(brings, **history)))
        self.assertNotIn(LATER, self.printed.getvalue())

    def test_updates_of_actions_alone_merge_and_the_log_names_them(self):
        both = workflow(UPDATE, pin("actions/cache/save", NEW, "v6.2.0"))
        self.merges(**self.of({REVIEW: both, GATE: both, "docs/adr/a.md": "Why.\n"}))
        said = self.printed.getvalue()
        but = "but for the actions that it updates"
        self.assertRegex(said, f"was judged, by the judges of main's [0-9a-f]{{40}}, {but}\n")
        self.assertIn(f"{LATER}actions/checkout v7.0.2, {NEW}\n", said)
        self.assertIn(f"{LATER}actions/cache/save v6.2.0, {NEW}\n", said)

    def test_the_launcher_of_the_proof_is_updated_like_any_other(self):
        # It is among what decides, so what the merge gives main has to be what its run judged.
        self.merges(**self.of({PROOF: UPDATED}))
        self.merges(**self.of({PROOF: UPDATED}, since=[changed(CODE)]))
        self.waits(STALE, **self.of({PROOF: UPDATED}, since=[changed(RULE)]))

    def test_any_other_change_holds_the_updates_beside_it_and_the_owner_is_told_why(self):
        moved = BEFORE.replace(CHECKOUT, pin("actions/checkout", MOVED, "v7.0.2"))
        why = f"actions/checkout: v7.0.2 is the commit {NEW}, and the pin runs {MOVED}"
        self.is_the_owners(f"{json.dumps(GATE)}; {why}", {REVIEW: UPDATED, GATE: moved})
        self.is_the_owners('"SECURITY.md"', {REVIEW: UPDATED, "SECURITY.md": UPDATE})

    def test_a_workflow_that_comes_goes_or_changes_its_mode_is_the_owners(self):
        new = ".github/workflows/claude-new.yml"
        for what, name, brings in (
            ("comes", new, {new: BEFORE}),
            ("goes", GATE, {GATE: None}),
            ("becomes a program", GATE, {GATE: ("100755", UPDATED)}),
            ("becomes a link", GATE, {GATE: ("120000", "claude-review.yml")}),
        ):
            with self.subTest(what):
                self.is_the_owners(json.dumps(name), {REVIEW: UPDATED, **brings})

    def test_what_the_merge_changes_is_compared_with_main_as_it_is(self):
        later = {REVIEW: BEFORE.replace(CHECKOUT, pin("actions/checkout", NEWER, "v8"))}
        self.waits(CONFLICT, **self.of({REVIEW: UPDATED}, since=[later]))
        # Main took the same version since: the merge changes no judge, and its run had the update.
        self.merges(**self.of({REVIEW: UPDATED, CODE: "a\n"}, since=[{REVIEW: UPDATED}]))
        self.assertIn("but for the actions that it updates", self.printed.getvalue())
        self.assertNotIn(LATER, self.printed.getvalue())
        # Main took it back since: the merge brings it again.
        back = {"before": [{REVIEW: UPDATED}], "since": [{REVIEW: BEFORE}]}
        self.merges(**self.of({REVIEW: UPDATED, CODE: "a\n"}, **back))
        self.assertIn(LATER, self.printed.getvalue())

    def test_a_run_that_was_judged_by_more_than_updates_waits_for_one_of_mains(self):
        # Main took the other change since, so all that the merge changes is the update of an action.
        for path, brings in ((READER, brought(READER)), (GATE, {GATE: REWRITTEN})):
            with self.subTest(path):
                said = self.waits(OTHERS, **self.of({REVIEW: UPDATED, **brings}, since=[brings]))
                self.assertIn(f"({json.dumps(path)})", said)

    def test_the_rule_asks_nothing_about_the_author(self):
        for login, kind in (("dependabot[bot]", "Bot"), ("someone", "User")):
            with self.subTest(login), mock.patch.object(FakeGitHub, "author", {"login": login, "type": kind}):
                self.merges(**self.of({REVIEW: UPDATED}))
                self.is_the_owners(json.dumps(REVIEW), {REVIEW: REWRITTEN})

    def test_an_update_needs_its_review(self):
        self.held("no Claude review ran on this head", reviewed=False, **self.of({REVIEW: UPDATED}))

    def test_github_that_does_not_answer_about_a_tag_ends_the_run_in_red(self):
        request = FakeGitHub.request

        def silent(api, method, path, body=None):
            if path in TAGS:
                raise Unanswered(f"GitHub {method} {path}: HTTP 503")
            return request(api, method, path, body)

        commits = Commits(**self.of({REVIEW: UPDATED}))
        with mock.patch.object(FakeGitHub, "request", silent), self.assertRaisesRegex(Unanswered, "HTTP 503"):
            self.resolve(commits)
        # The same run started again merges once GitHub answers.
        self.assertEqual(len(self.resolve(commits)[0].puts), 1)


class EveryPinOfThisRepositoryTests(unittest.TestCase):
    """What the rule and Dependabot need of the files themselves."""

    # No release holds the commit of its pin, so the owner is the one who moves it.
    UNRELEASED = {"anthropics/claude-code-action"}

    def pins(self):
        for file in sorted((ROOT / ".github").rglob("*.yml")):
            for line in file.read_text(encoding="utf-8").splitlines():
                run = re.fullmatch(r"\s*(?:- )?uses: ([^\s@.][^\s@]*)@(\S+)(?: # (.*))?", line)
                if run:
                    yield str(file.relative_to(ROOT)), line, run

    def test_every_action_that_judges_run_is_pinned_in_the_form_that_the_rule_reads(self):
        found = [(line, run[1]) for file, line, run in self.pins() if ci_judges.is_a_judge(file)]
        self.assertGreater(len(found), 10)
        self.assertEqual({action for line, action in found if not pin_of(line)}, self.UNRELEASED)

    def test_a_commit_is_said_to_be_of_one_version_everywhere(self):
        said = {}
        for _, _, run in self.pins():
            said.setdefault(("/".join(run[1].split("/")[:2]), run[2]), set()).add(run[3])
        self.assertEqual({commit: versions for commit, versions in said.items() if len(versions) > 1}, {})

    def test_no_update_waits_for_one_that_only_the_owner_can_make(self):
        config = (ROOT / ".github/dependabot.yml").read_text(encoding="utf-8")
        apart = config.partition("exclude-patterns:\n")[2].partition("commit-message:")[0]
        self.assertEqual(set(re.findall(r'- "([^"]+)"', apart)), self.UNRELEASED)


if __name__ == "__main__":
    unittest.main()
