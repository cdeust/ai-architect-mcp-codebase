"""What the first step of a job that failed wrote at its last attempt (ADR-0061, point 8).

GitHub gives the annotations of a job all together, and says of none which step wrote it. Nor does the level: a step
that asks again writes `failure` for an attempt after which it succeeded (actions/checkout), and `warning` for one of
those that ended it. So an annotation is found again in the log of the job:

- that log is those of the steps, one after the other, and each line has its time;
- `start_line` is the number of the line in the log of its step, so the two numbers give the line where that begins;
- a step wrote the lines that came while it ran. GitHub gives its first and its last second: two steps can share one.

What the step wrote before it asked again says how an attempt ended, and not how the step did: only what comes after
counts. The step that pulls the image of an action annotates that it failed, whatever docker says, and docker says why
in the log alone: there nothing but docker writes, so its lines count beside the annotation. When the log is gone, when
a line is not where its number says, or when the times allow more than one step, nobody knows who wrote it, and nothing
is returned.

source: read on 24 December 2026 in the logs of 320 jobs that failed in this repository, architect-os,
ai-architect-mcp-spec and Cortex. Each annotation that a log holds was at the line that its number says, and a step had
run then. What GitHub says itself of a job, as that its machine was lost, is in no log. The jobs of test_ci_job_log.py
are some of them.
https://docs.github.com/en/rest/actions/workflow-jobs#download-job-logs-for-a-workflow-run
https://docs.github.com/en/rest/checks/runs#list-check-run-annotations
"""

from __future__ import annotations

import re
from typing import Any, NamedTuple

Record = dict[str, Any]

# A line of a log: its time, to the second as that of a step, and its text.
LINE = re.compile(r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d)\.\d+Z (.*)")
# Where GitHub puts an annotation that names no file: one of a step, or its own.
OF_NO_FILE = ".github"
# How the log of a step begins that only asks for something: an action of GitHub, its end, and the image of an action.
# The one that takes the actions is the first of all, so it begins the log of the job.
BEGINS = re.compile(r"##\[group\](?:Run actions/|Pull down action image )|Post job cleanup\.")
# The one whose log has the lines of docker, how its annotation begins, and how what the runner writes among those lines
# does: the command, which names an image that the change can choose, and the marks of a group and of an annotation.
# source: https://github.com/actions/runner, src/Runner.Worker/ActionManager.cs, lines 928 to 963
PULLS = "##[group]Pull down action image "
NOT_PULLED = "Docker pull failed with exit code "
OF_THE_RUNNER = "##["
# What such a step writes between two attempts.
# source: https://github.com/actions/checkout, src/retry-helper.ts; https://github.com/actions/runner,
# src/Runner.Worker/ActionManager.cs; npm @actions/artifact 6.3.1, lib/internal/shared/artifact-twirp-client.js
AGAIN = re.compile(
    r"Waiting \d+ seconds before trying again|[Bb]ack off \S+ seconds before retry|Retrying (?:request )?in "
)


class Line(NamedTuple):
    second: str
    text: str


def lines_of(log: str) -> list[Line]:
    """The lines of the log of a job. It begins with the mark of its encoding, and a line of Windows ends with CR."""
    found = (LINE.match(line) for line in log.removeprefix("\ufeff").split("\n"))
    return [Line(line[1], line[2].rstrip("\r")) if line else Line("", "") for line in found]


def written(notes: list[Record], lines: list[Line]) -> dict[int, dict[int, str]]:
    """The messages, by the line where the log of their step begins and then by their own line. The text of a line can
    be there twice: what begins no log is no step's."""
    logs: dict[int, dict[int, str]] = {}
    for note in notes:
        message = str(note.get("message"))
        if note.get("path") != OF_NO_FILE:
            continue
        for number, line in enumerate(lines):
            first = number - note["start_line"] + 1
            # A step shows more of the line than its annotation has: "fatal: unable to access".
            its_line = line.text.startswith("##[") and line.text.endswith(message.split("\n")[0])
            if its_line and (first == 0 or (first > 0 and BEGINS.match(lines[first].text))):
                logs.setdefault(first, {})[number] = message
    return logs


def last_words(notes: list[Record], steps: list[Record], log: str | None) -> list[str]:
    """What the first step that failed wrote at its last attempt, in the order in which it wrote it, though GitHub gives
    the last message first: its messages, and the lines of docker where it pulled an image. `steps` are those of the
    job that ran, each with its conclusion and its two times, and `log` is that of the job, None when it is gone."""
    lines = lines_of(log or "")
    fails = next((number for number, step in enumerate(steps) if step["conclusion"] == "failure"), None)

    def ran(first: int, last: int) -> list[int]:
        """The steps that ran from one of these lines to the other. The machine of one without an end was lost."""
        begins, ends = lines[first].second, lines[last].second
        return [
            number
            for number, step in enumerate(steps)
            if step["started_at"][: len(begins)] <= begins
            and (step["completed_at"] is None or ends <= step["completed_at"][: len(ends)])
        ]

    its = [(first, said) for first, said in written(notes, lines).items() if ran(first, max(said)) == [fails]]
    if len(its) != 1:
        return []
    [(first, said)] = its
    # As far as the step may have written, and not to the last annotation that was found: an attempt can have begun
    # after it, whose own lines GitHub did not keep or are not where their number says.
    begun = (number for number in range(first, len(lines)) if AGAIN.search(lines[number].text))
    asked_again = max((number for number in begun if fails in ran(first, number)), default=first)
    if lines[first].text.startswith(PULLS):
        after = enumerate(lines[asked_again + 1 : max(said)], asked_again + 1)
        said = {number: line.text for number, line in after if not line.text.startswith(OF_THE_RUNNER)} | said
    return [message for number, message in sorted(said.items()) if number > asked_again]
