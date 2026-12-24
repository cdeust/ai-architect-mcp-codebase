"""The workflows of this repository as a picture tells them: what starts each one, its jobs, and what a job waits for.

Standard library only, so it reads the lines of the files and no more than it
needs: the events under `on`, the hours of a schedule, and of each job its
systems, what it needs and the names of its steps. A layout it does not know is
refused by name. scripts/tests/test_diagram_workflows.py compares what it reads
in every workflow with what a YAML parser reads.
source: docs.github.com, "Workflow syntax for GitHub Actions".
"""

from __future__ import annotations

import re
from typing import NamedTuple

FOLDER = ".github/workflows"
KEY = re.compile(r"(?P<indent> *)(?P<key>[\w-]+):(?: +(?P<value>\S.*))?$")
ITEM = re.compile(r"(?P<indent> *)- (?P<value>\S.*)$")
CRON = re.compile(r"\s*- cron: ['\"]([^'\"]+)['\"]")
BLOCK = re.compile(r"[|>][+-]?\d*$")


class Job(NamedTuple):
    """`matrix` holds the values of each key of the matrix, those of its `include` rows too."""

    needs: tuple[str, ...]
    uses: str
    matrix: dict[str, tuple[str, ...]]
    steps: tuple[str, ...]


class Workflow(NamedTuple):
    events: tuple[str, ...]
    crons: tuple[str, ...]
    jobs: dict[str, Job]


class Unread(Exception):
    """A workflow this reader does not know how to read, as `CODE where`."""


def _bare(value: str | None) -> str:
    """A scalar without its comment and its quotes."""
    value = re.sub(r"(?:^|\s)#.*$", "", value or "").strip()
    return value[1:-1] if len(value) > 1 and value[0] == value[-1] and value[0] in "'\"" else value


def _flow(value: str) -> tuple[str, ...]:
    """The entries of `[a, b]`, or the one word."""
    inside = value[1:-1].split(",") if value.startswith("[") else [value]
    return tuple(_bare(each) for each in inside if _bare(each))


def _lines(text: str) -> list[str]:
    """The lines that say something: no comment, no empty line, and no text of a block scalar."""
    kept: list[str] = []
    deeper_than = None
    for line in text.splitlines():
        indent = len(line) - len(line.lstrip())
        if not line.strip() or (deeper_than is not None and indent > deeper_than):
            continue
        deeper_than = None
        if line.lstrip().startswith("#"):
            continue
        kept.append(line)
        # The text of `- run: |` is deeper than its dash; that of `run: |` is deeper than the key.
        if ":" in line and BLOCK.search(_bare(line.split(":", 1)[1])):
            deeper_than = indent
    return kept


def _under(lines: list[str], key: str, indent: int) -> tuple[str, list[str]]:
    """What stands on the line of `key` at this indent, and the lines under it."""
    for index, line in enumerate(lines):
        match = KEY.match(line)
        if match and match["key"] == key and len(match["indent"]) == indent:
            under = []
            for each in lines[index + 1 :]:
                deeper = len(each) - len(each.lstrip())
                if deeper < indent or (deeper == indent and not each.lstrip().startswith("- ")):
                    break
                under.append(each)
            return _bare(match["value"]), under
    return "", []


def _entries(value: str, under: list[str]) -> tuple[str, ...]:
    """A list, written on the line of its key or under it; or the keys of a mapping."""
    if value or (under and under[0].lstrip().startswith("[")):
        return _flow(" ".join([value, *(line.strip() for line in under)]).strip())
    if not under:
        return ()
    indent = len(under[0]) - len(under[0].lstrip())
    items = [ITEM.match(line) for line in under if len(line) - len(line.lstrip()) == indent]
    if all(items):
        return tuple(_bare(item["value"]) for item in items)
    keys = [KEY.match(line) for line in under if len(line) - len(line.lstrip()) == indent]
    return tuple(key["key"] for key in keys if key)


def _step_names(steps: list[str]) -> tuple[str, ...]:
    """The name of each step that has one, wherever it stands in the step."""
    if not steps:
        return ()
    dash = len(steps[0]) - len(steps[0].lstrip())
    names = []
    for line in steps:
        inner = line[:dash] + "  " + line[dash + 2 :] if line[dash : dash + 2] == "- " else line
        match = KEY.match(inner)
        if match and match["key"] == "name" and len(match["indent"]) == dash + 2:
            names.append(_bare(match["value"]))
    return tuple(names)


def _matrix(job: list[str]) -> dict[str, tuple[str, ...]]:
    """The values of each key of the matrix of a job, in order, each once."""
    matrix = _under(_under(job, "strategy", 4)[1], "matrix", 6)[1]
    keys = [match["key"] for match in map(KEY.match, matrix) if match and len(match["indent"]) == 8]
    values = {key: list(_entries(*_under(matrix, key, 8))) for key in keys if key != "include"}
    for line in _under(matrix, "include", 8)[1]:
        row = KEY.match(line.lstrip(" -"))
        if row and row["value"]:
            values.setdefault(row["key"], []).append(_bare(row["value"]))
    return {key: tuple(dict.fromkeys(each)) for key, each in values.items()}


def _job(lines: list[str]) -> Job:
    return Job(
        _entries(*_under(lines, "needs", 4)),
        _under(lines, "uses", 4)[0],
        _matrix(lines),
        _step_names(_under(lines, "steps", 4)[1]),
    )


def read_workflow(name: str, text: str) -> Workflow:
    """The workflow `name` from its text."""
    lines = _lines(text)
    events = _entries(*_under(lines, "on", 0))
    under = _under(lines, "jobs", 0)[1]
    ids = [match["key"] for match in map(KEY.match, under) if match and len(match["indent"]) == 2]
    if not events or not ids:
        raise Unread(f"WORKFLOW_UNREAD {name}")
    crons = tuple(match[1] for match in map(CRON.match, _under(lines, "on", 0)[1]) if match)
    return Workflow(events, crons, {job: _job(_under(under, job, 2)[1]) for job in ids})


def read_workflows(repo) -> dict[str, Workflow]:
    """Every workflow of the repository, by the name of its file."""
    paths = repo.listing(FOLDER, "*.yml") + repo.listing(FOLDER, "*.yaml")
    return {path.rsplit("/", 1)[1]: read_workflow(path, repo.read(path)) for path in paths}


def how_often(cron: str) -> str:
    """How often a schedule runs, in the words of a reader."""
    minute, hour, day, month, weekday = cron.split()
    if month != "*" or not minute.isdigit():
        raise Unread(f"CRON_UNREAD {cron}")
    if day != "*":
        return "every month"
    if weekday != "*":
        return "every week"
    every = re.fullmatch(r"\*(?:/(\d+))?", hour)
    if every is None:
        return "every day"
    return f"every {every[1]} hours" if every[1] else "every hour"
