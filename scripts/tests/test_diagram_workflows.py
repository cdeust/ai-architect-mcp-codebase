"""Tests for scripts/diagram_workflows.py: what the picture of a change reads in the workflows.

The command reads YAML with the standard library alone, so what it reads in every
workflow of this repository is compared here with what a YAML parser reads.
"""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

import yaml

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from diagram_sources import Repo  # noqa: E402  (imports follow the path fix)
from diagram_workflows import FOLDER, Unread, how_often, read_workflow, read_workflows  # noqa: E402

REPO = Repo(Path(__file__).resolve().parent.parent.parent)


def listed(value) -> tuple[str, ...]:
    return (value,) if isinstance(value, str) else tuple(value or ())


class WhatAParserReads(unittest.TestCase):
    def test_every_workflow_is_read_as_a_yaml_parser_reads_it(self) -> None:
        read = read_workflows(REPO)
        self.assertEqual(
            sorted(read),
            sorted(path.name for path in (REPO.root / FOLDER).iterdir() if path.suffix in (".yml", ".yaml")),
        )
        for name, workflow in read.items():
            # `on` is the key True for a parser of YAML 1.1.
            parsed = yaml.safe_load(REPO.read(f"{FOLDER}/{name}"))
            events = parsed[True]
            schedule = events.get("schedule", []) if isinstance(events, dict) else []
            with self.subTest(name):
                self.assertEqual(workflow.events, listed(events))
                self.assertEqual(workflow.crons, tuple(each["cron"] for each in schedule))
                self.assertEqual(workflow.filters, self.narrowed(events))
                self.assertEqual(list(workflow.jobs), list(parsed["jobs"]))
            for job, held in parsed["jobs"].items():
                with self.subTest(workflow=name, job=job):
                    said = workflow.jobs[job]
                    self.assertEqual(said.needs, listed(held.get("needs")))
                    self.assertEqual(said.uses, held.get("uses", ""))
                    self.assertEqual((said.condition, said.may_fail), self.when(held))
                    self.assertEqual(
                        [(step.name, step.condition, step.may_fail) for step in said.steps],
                        [(step.get("name", ""), *self.when(step)) for step in held.get("steps", [])],
                    )
                    self.compare_matrix(said.matrix, held.get("strategy", {}).get("matrix", {}))

    def when(self, held: dict) -> tuple[str, str]:
        """The condition on one line, and `continue-on-error` as YAML writes it."""
        may_fail = held.get("continue-on-error", "")
        return " ".join(str(held.get("if", "")).split()), str(may_fail).lower()

    def narrowed(self, events) -> dict:
        given = events if isinstance(events, dict) else dict.fromkeys(listed(events))
        return {
            event: {key: listed(value) for key, value in held.items()} if isinstance(held, dict) else {}
            for event, held in given.items()
        }

    def compare_matrix(self, said: dict, matrix: dict) -> None:
        values = {
            key: [value] if isinstance(value, str) else list(value) for key, value in matrix.items() if key != "include"
        }
        for row in matrix.get("include", []):
            for key, value in row.items():
                values.setdefault(key, []).append(value)
        texts = {
            key: tuple(dict.fromkeys(each)) for key, each in values.items() if all(isinstance(one, str) for one in each)
        }
        self.assertEqual({key: said.get(key) for key in texts}, texts)


class WhatItRefuses(unittest.TestCase):
    JOB = "  one:\n    runs-on: ubuntu-latest\n    steps:\n      - run: |\n          jobs:\n            two:\n"
    TEXT = f"name: x\non: [push]\njobs:\n{JOB}"

    def test_the_text_of_a_script_is_no_job(self) -> None:
        self.assertEqual(list(read_workflow("x.yml", self.TEXT).jobs), ["one"])

    def test_a_workflow_without_an_event_or_a_job_is_refused(self) -> None:
        for text in (self.TEXT.replace("on: [push]\n", ""), self.TEXT.split("jobs:")[0], ""):
            with self.assertRaisesRegex(Unread, "^WORKFLOW_UNREAD x.yml$"):
                read_workflow("x.yml", text)

    def test_how_often_a_schedule_runs(self) -> None:
        said = {
            "17 * * * *": "every hour",
            "17 */2 * * *": "every 2 hours",
            "5 4 * * *": "every day",
            "5 4 * * 1": "every week",
            "5 4 1 * *": "every month",
        }
        self.assertEqual({cron: how_often(cron) for cron in said}, said)
        for cron in ("*/5 * * * *", "5 4 1 2 *"):
            with self.assertRaisesRegex(Unread, "^CRON_UNREAD "):
                how_often(cron)


if __name__ == "__main__":
    unittest.main()
