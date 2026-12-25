"""The workflows of this repository as a picture tells them: what starts each one, its jobs, and what a job waits for.

Standard library only, so it reads the lines of the files and no more than it
needs: the events under `on` with what narrows them, the hours of a schedule, and
of each job its condition, its systems, what it needs and its steps. A layout it
does not know is refused by name. scripts/tests/test_diagram_workflows.py compares what it reads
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
# A condition that only waits for the jobs before this one, and that a reader need not be told.
AFTER_GREEN_JOBS = re.compile(r"!cancelled\(\)(?: && needs\.[\w-]+\.result == 'success')*")


class Step(NamedTuple):
    """A step with its `if` and its `continue-on-error`; what it does not write is empty."""

    name: str
    condition: str
    may_fail: str


class Job(NamedTuple):
    """`matrix` holds the values of each key of the matrix, those of its `include` rows too."""

    needs: tuple[str, ...]
    uses: str
    condition: str
    may_fail: str
    matrix: dict[str, tuple[str, ...]]
    steps: tuple[Step, ...]


class Workflow(NamedTuple):
    """`filters` has, for each event, the values of each key that narrows it, as `branches` or `paths`."""

    events: tuple[str, ...]
    filters: dict[str, dict[str, tuple[str, ...]]]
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
    """The lines that say something: no comment, no empty line, and of the text of a block scalar only a condition."""
    kept: list[str] = []
    deeper_than = None
    for line in text.splitlines():
        indent = len(line) - len(line.lstrip())
        if not line.strip():
            continue
        if deeper_than is not None and indent > deeper_than:
            if re.match(r"\s*(?:- )?if: ", kept[-1]):
                kept[-1] = f"{re.sub(r'(?<=if:) [|>][+-]?$', '', kept[-1])} {line.strip()}"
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


def _steps(lines: list[str]) -> tuple[Step, ...]:
    """Each step, with its name and its condition wherever they stand in it."""
    if not lines:
        return ()
    dash = len(lines[0]) - len(lines[0].lstrip())
    steps: list[dict[str, str]] = []
    for line in lines:
        starts = line[dash : dash + 2] == "- "
        match = KEY.match(line[:dash] + "  " + line[dash + 2 :] if starts else line)
        steps += [{}] if starts else []
        if match and len(match["indent"]) == dash + 2:
            steps[-1][match["key"]] = _bare(match["value"])
    return tuple(Step(*(each.get(key, "") for key in ("name", "if", "continue-on-error"))) for each in steps)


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
        _under(lines, "if", 4)[0],
        _under(lines, "continue-on-error", 4)[0],
        _matrix(lines),
        _steps(_under(lines, "steps", 4)[1]),
    )


def _filters(on: list[str], event: str) -> dict[str, tuple[str, ...]]:
    """What narrows an event: the values of each key under it. A schedule has a list, and no key."""
    under = _under(on, event, 2)[1]
    keys = [match["key"] for match in map(KEY.match, under) if match and len(match["indent"]) == 4]
    return {key: _entries(*_under(under, key, 4)) for key in keys}


def read_workflow(name: str, text: str) -> Workflow:
    """The workflow `name` from its text."""
    lines = _lines(text)
    value, on = _under(lines, "on", 0)
    events = _entries(value, on)
    under = _under(lines, "jobs", 0)[1]
    ids = [match["key"] for match in map(KEY.match, under) if match and len(match["indent"]) == 2]
    if not events or not ids:
        raise Unread(f"WORKFLOW_UNREAD {name}")
    crons = tuple(match[1] for match in map(CRON.match, on) if match)
    filters = {event: _filters(on, event) for event in events}
    return Workflow(events, filters, crons, {job: _job(_under(under, job, 2)[1]) for job in ids})


def read_workflows(repo) -> dict[str, Workflow]:
    """Every workflow of the repository, by the name of its file."""
    paths = repo.listing(FOLDER, "*.yml") + repo.listing(FOLDER, "*.yaml")
    return {path.rsplit("/", 1)[1]: read_workflow(path, repo.read(path)) for path in paths}


def told(given: Job | Step) -> list[str]:
    """What a reader must be told of a job or a step: its condition, unless it only waits, and a failure let pass."""
    condition = [given.condition] if given.condition and not AFTER_GREEN_JOBS.fullmatch(given.condition) else []
    return condition + ([f"continue-on-error: {given.may_fail}"] if given.may_fail not in ("", "false") else [])


def _block(text: str, name: str) -> tuple[str, list[str]]:
    """The id of the job that is `name` or holds the step `name`, and the lines of that job or of that step."""
    lines = text.splitlines()
    job = ""
    for index, line in enumerate(lines):
        header = re.fullmatch(r"  ([\w-]+):\s*(?:#.*)?", line)
        job = header[1] if header else job
        step = re.fullmatch(r"( +)(?:- |  )name: (\S.*)", line)
        if header and job == name:
            return job, _deeper(lines, index, 2)
        if step and _bare(step[2]) == name:
            dash = len(step[1])
            first = next(at for at in range(index, -1, -1) if lines[at].startswith(" " * dash + "- "))
            return job, _deeper(lines, first, dash)
    return "", []


def _deeper(lines: list[str], first: int, indent: int) -> list[str]:
    """The line `first` and those under it that stand deeper than this indent, with the empty ones between them."""
    block = [lines[first]]
    for line in lines[first + 1 :]:
        if line.strip() and len(line) - len(line.lstrip()) <= indent:
            break
        block.append(line)
    return block


def part_of(text: str, name: str) -> str:
    """The text of the job or of the step `name`, without its comments; empty when the workflow has neither."""
    return "\n".join(line for line in _block(text, name)[1] if not line.lstrip().startswith("#"))


def conditions_of(text: str, name: str) -> list[str]:
    """What a reader must be told of the job `name`, or of the step `name` and of its job."""
    job = _block(text, name)[0]
    whole = read_workflow(name, text).jobs[job]
    return told(whole) + [each for step in whole.steps if step.name == name != job for each in told(step)]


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
