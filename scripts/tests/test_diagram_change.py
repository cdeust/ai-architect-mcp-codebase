"""Tests for docs/diagrams/codebase-change.svg: it is refused, or drawn again, once a workflow says something else.

A job, a workflow, an event, a condition, a schedule, a floor or a system that
changed on one side alone is seen refused here, each on a broken copy.
"""

from __future__ import annotations

import re
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import diagram_change as change  # noqa: E402  (imports follow the path fix)
from diagram_fixtures import FLOWS, REPO, Views  # noqa: E402


class TheChangeFollowsTheWorkflows(Views):
    PIPELINE = f"{FLOWS}/pipeline.yml"

    def test_a_new_job_or_workflow_is_refused_by_its_name_until_it_has_a_step(self) -> None:
        job = "\n  brand-new:\n    runs-on: ubuntu-latest\n    steps:\n      - run: 'true'\n"
        self.refused(
            change,
            REPO.overlay({self.PIPELINE: REPO.read(self.PIPELINE) + job}),
            "JOB_WITHOUT_STEP pipeline.yml:brand-new: ",
        )
        self.refused(
            change, REPO.overlay({f"{FLOWS}/new.yml": f"on: push\njobs:{job}"}), "JOB_WITHOUT_STEP new.yml:brand-new: "
        )

    def test_a_job_that_is_gone_or_renamed_is_refused(self) -> None:
        self.refused(change, REPO.overlay({f"{FLOWS}/dco.yml": None}), "JOB_GONE dco.yml:dco")
        self.refused(
            change,
            self.edited(f"{FLOWS}/fuzz.yml", "\n  fuzz:", "\n  fuzzing:"),
            "JOB_WITHOUT_STEP fuzz.yml:fuzzing",
            "JOB_GONE fuzz.yml:fuzz",
        )

    def test_a_job_that_stands_in_two_steps_is_refused(self) -> None:
        self.refused(
            change,
            self.said(change, lambda d: d["runs"]["merge"][0]["jobs"].update({"dco.yml": ["dco"]})),
            "JOB_TWICE dco.yml:dco",
        )

    def test_a_workflow_that_no_longer_starts_there_is_refused(self) -> None:
        repo = self.edited(f"{FLOWS}/release.yml", "on:\n  push:\n    tags:", "on:\n  create:\n    tags:")
        self.refused(change, repo, "EVENT_GONE release.yml:push")

    def test_a_job_that_the_last_one_does_not_wait_for_is_refused(self) -> None:
        read = change.read_workflows(REPO)["pipeline.yml"].jobs["merge"].needs
        self.assertIn("e2e", read)
        text = REPO.read(self.PIPELINE)
        start = text.index("\n  merge:")
        line = next(each for each in text[start:].splitlines() if each.strip().startswith("needs:"))
        self.assertIn("e2e", line)
        without = text[:start] + text[start:].replace(line, line.replace(", e2e", "").replace("e2e, ", ""), 1)
        self.refused(change, REPO.overlay({self.PIPELINE: without}), "JOB_NOT_WAITED_FOR pipeline.yml:e2e")

    def test_a_system_that_leaves_is_drawn_and_one_without_a_name_is_refused(self) -> None:
        path = f"{FLOWS}/pipeline-post-merge.yml"
        whole = "os: [ubuntu-latest, macos-latest, windows-latest]"
        text = REPO.read(path)
        fewer = REPO.overlay({path: text.replace(whole, "os: [ubuntu-latest, macos-latest]")})
        svg = change.draw(fewer)[0][change.PICTURE]
        self.assertIn("Linux and macOS", svg)
        self.refused(
            change,
            REPO.overlay({path: text.replace(whole, "os: [ubuntu-latest, solaris]")}),
            "SYSTEM_WITHOUT_NAME pipeline-post-merge.yml:environment:solaris",
        )

    def test_a_schedule_and_a_floor_that_change_are_drawn(self) -> None:
        self.drawn_again(change, self.edited(self.PIPELINE, "coverage.xml --min 90", "coverage.xml --min 77"), "77 %")
        weekly = self.edited(f"{FLOWS}/rattle-record.yml", "*/2 * * *", "*/5 * * *")
        self.drawn_again(change, weekly, "Every 5 hours")

    def test_a_condition_that_changed_is_refused_until_its_words_are_read_again(self) -> None:
        for name, old, new, job in (
            ("claude.yml", "github.event.sender.login == github.repository_owner\n", "true\n", "claude"),
            ("claude-review.yml", "head_repository.full_name == github.repository", "head_repository.id > 0", "budget"),
            ("pipeline.yml", ".head.repo.full_name == github.repository", ".head.repo.id > 0", "merge"),
            ("job-retry.yml", "conclusion == 'failure'", "conclusion == 'success'", "retry"),
        ):
            with self.subTest(name):
                self.refused(change, self.edited(f"{FLOWS}/{name}", old, new), f"CONDITION_CHANGED {name}:{job}: ")
        floor = "      - name: Enforce the coverage floor\n"
        for line in ("if: false", "continue-on-error: true"):
            with self.subTest(line):
                repo = self.edited(self.PIPELINE, floor, f"{floor}        {line}\n")
                self.refused(change, repo, "EVIDENCE_CONDITION tests.holds[5].code: ")

    def test_every_event_of_a_workflow_is_told(self) -> None:
        read = change.read_workflows(REPO)
        told = {
            "codeql.yml": "On a pull request, on main and every week",
            "scorecard.yml": "On main, every week, when another workflow calls it and when the rules of a branch "
            "change",
            "job-retry.yml": "Every hour and after another run",
            "marketplace-pins.yml": "On a pull request that changes its files, on main when its files change and "
            "every week",
            "claude.yml": "On a comment and on an issue",
            "rattle-toolchain.yml": "By hand",
        }
        self.assertEqual({name: change._when(name, read[name]) for name in told}, told)

    def test_an_event_that_goes_or_that_nothing_narrows_any_more_is_drawn(self) -> None:
        push = "  push:\n    branches: [main]\n"
        for name, lost, said in (
            ("codeql.yml", push, "On a pull request and every week"),
            ("scorecard.yml", push, "Every week, when another workflow calls it and when the rules of a branch change"),
            ("job-retry.yml", self.event("job-retry.yml", "workflow_run"), "Every hour"),
            (
                "marketplace-pins.yml",
                self.paths("marketplace-pins.yml"),
                "On a pull request, on main when its files change and every week",
            ),
        ):
            with self.subTest(name):
                repo = self.edited(f"{FLOWS}/{name}", lost, "")
                self.assertEqual(change._when(name, change.read_workflows(repo)[name]), said)
                self.assertNotEqual(change._when(name, change.read_workflows(REPO)[name]), said)
                self.assertNotEqual(change.draw(repo)[0][change.PICTURE], REPO.read(change.PICTURE))

    def event(self, name: str, event: str) -> str:
        """An event of a workflow, with the lines under it."""
        return re.search(rf"^  {event}:\n(?:(?:    .*)?\n)*", REPO.read(f"{FLOWS}/{name}"), re.M).group(0)

    def paths(self, name: str) -> str:
        """The first list of files that narrows an event of a workflow."""
        lines = REPO.read(f"{FLOWS}/{name}").splitlines(keepends=True)
        start = lines.index("    paths:\n")
        end = next(at for at in range(start + 1, len(lines)) if not lines[at].startswith("      - "))
        return "".join(lines[start:end])

    def test_an_event_without_a_word_is_refused(self) -> None:
        path = f"{FLOWS}/fuzz.yml"
        self.refused(change, self.edited(path, "on:\n", "on:\n  watch:\n"), "EVENT_WITHOUT_WORDS fuzz.yml:watch: ")
        self.refused(
            change,
            self.edited(path, "on:\n", "on:\n  push:\n    branches: [other]\n"),
            "EVENT_WITHOUT_WORDS fuzz.yml:push: ",
        )

    def test_a_workflow_that_can_be_started_by_hand_is_named(self) -> None:
        self.assertIn("by hand: Known faults, Fuzzing, ", change.draw(REPO)[1][0].lines[0])
        without = self.edited(f"{FLOWS}/fuzz.yml", "  workflow_dispatch:\n", "")
        self.assertIn("by hand: Known faults, Scorecard, ", change.draw(without)[1][0].lines[0])

    def test_a_size_of_the_parts_that_changes_is_drawn(self) -> None:
        self.drawn_again(
            change, self.edited("scripts/ci_review_parts.py", "PART_BYTES = 512", "PART_BYTES = 256"), "256 KiB"
        )


if __name__ == "__main__":
    unittest.main()
