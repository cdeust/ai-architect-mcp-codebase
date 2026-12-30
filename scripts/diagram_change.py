"""docs/diagrams/codebase-change.svg: from a pull request to a release, with the job that does each step.

The words are in docs/diagrams/codebase-change.json, the jobs in the workflows.
Each job of each workflow stands once in the data: one that is new, gone or
renamed is refused by its name, so the picture cannot forget it. When a workflow
runs, on which systems, and what the last job waits for are read, not told. The
condition of a job is copied in the data: when it changes, its step is refused
until a person has read its words again.
"""

from __future__ import annotations

from diagram_markdown import Block, figure, folded, link, markdown_text
from diagram_sources import Refused, Repo, is_text, shape_reasons
from diagram_story import Lists, Rows, description, evidence, read_story, render
from diagram_story import told as told_whole
from diagram_workflows import FOLDER, Unread, Workflow, how_often, read_workflows, told

DATA = "docs/diagrams/codebase-change.json"
PICTURE = "docs/diagrams/codebase-change.svg"
DOCUMENT = "docs/development.md"
OWN = ("starts", "gate", "matrices", "names", "conditions", "runs")
BY_HAND = "workflow_dispatch"
# What a reader is told of an event, by its name and by what narrows it. A push that nothing narrows is not here.
EVENTS = {
    ("pull_request",): "on a pull request",
    ("pull_request", "branches"): "on a pull request",
    ("pull_request", "paths"): "on a pull request that changes its files",
    ("push", "branches"): "on main",
    ("push", "branches", "paths"): "on main when its files change",
    ("workflow_run",): "after another run",
    ("issue_comment",): "on a comment",
    ("issues",): "on an issue",
    ("branch_protection_rule",): "when the rules of a branch change",
    ("workflow_call",): "when another workflow calls it",
}
# The events that a change meets, and those of a clock, before the others.
FIRST = ("pull_request", "push", "schedule")
# The keys under an event that a reader is not told of: which kind of the event, and what a caller gives.
NOT_TOLD = {"types", "workflows", "inputs", "outputs", "secrets"}


def _placed(runs: dict[str, list[dict]]) -> list[tuple[str, str, str]]:
    """Every job of the data as its list, its workflow and its name."""
    return [
        (name, workflow, job)
        for name, rows in runs.items()
        for row in rows
        for workflow, jobs in row["jobs"].items()
        for job in jobs
    ]


def _place_reasons(data: dict, workflows: dict[str, Workflow]) -> list[str]:
    """Why the jobs of the data are not those of the workflows, each once, or a workflow lost its event."""
    placed = [(workflow, job) for _, workflow, job in _placed(data["runs"])]
    held = [(name, job) for name, workflow in workflows.items() for job in workflow.jobs]
    events = {name: workflow.events for name, workflow in workflows.items()}
    return [
        *(
            f"JOB_WITHOUT_STEP {name}:{job}: give it a step and its words in {DATA}"
            for name, job in held
            if (name, job) not in placed
        ),
        *(f"JOB_GONE {name}:{job}" for name, job in placed if (name, job) not in held),
        *(f"JOB_TWICE {name}:{job}" for name, job in sorted(set(placed)) if placed.count((name, job)) > 1),
        *(f"EVENT_GONE {name}:{event}" for name, event in data["starts"].items() if event not in events.get(name, ())),
    ]


def _condition_reasons(data: dict, workflows: dict[str, Workflow]) -> list[str]:
    """Why a job runs when the data does not say: its words were read with another condition."""
    held = {(name, job): told(given) for name, workflow in workflows.items() for job, given in workflow.jobs.items()}
    said = {(name, job): [text] for name, jobs in data["conditions"].items() for job, text in jobs.items()}
    return [
        f"CONDITION_CHANGED {name}:{job}: read the words of its step in {DATA} again, then copy what it says now: "
        f"{' and '.join(held.get((name, job), [])) or 'nothing'}"
        for name, job in sorted({*said, *(place for place, each in held.items() if each)})
        if held.get((name, job)) != said.get((name, job))
    ]


def _waits_for(workflow: Workflow, job: str) -> set[str]:
    """Every job that has to end before this one starts."""
    needs = set(workflow.jobs[job].needs)
    return needs.union(*(_waits_for(workflow, each) for each in needs))


def _gate_reasons(data: dict, workflows: dict[str, Workflow]) -> list[str]:
    """Why the job that says that all is green does not wait for a job that the picture puts before it."""
    gate = data["gate"]
    waited = _waits_for(workflows[gate["workflow"]], gate["job"]) | {gate["job"]}
    before = [
        job for name, workflow, job in _placed(data["runs"]) if name in gate["lists"] and workflow == gate["workflow"]
    ]
    return [f"JOB_NOT_WAITED_FOR {gate['workflow']}:{job}" for job in before if job not in waited]


def _machines(data: dict, workflows: dict[str, Workflow]) -> dict[str, str]:
    """The systems of a job, as the words name them: `Linux, macOS and Windows`."""
    said: dict[str, str] = {}
    for name, asked in data["matrices"].items():
        values = workflows[asked["workflow"]].jobs[asked["job"]].matrix.get(asked["key"], ())
        unknown = [value for value in values if value not in data["names"]]
        if unknown or not values:
            raise Refused(
                [f"SYSTEM_WITHOUT_NAME {asked['workflow']}:{asked['job']}:{value}" for value in unknown or ("none",)]
            )
        *others, last = [data["names"][value] for value in values]
        said[name] = f"{', '.join(others)} and {last}" if others else last
    return said


def _when(name: str, workflow: Workflow) -> str:
    """When a workflow runs, from all its events. That a person can start it is told apart, unless nothing else can."""
    said = []
    for event in sorted(workflow.events, key=lambda each: FIRST.index(each) if each in FIRST else len(FIRST)):
        narrowed = {key: values for key, values in workflow.filters[event].items() if key not in NOT_TOLD}
        words = EVENTS.get((event, *sorted(narrowed)))
        if event == "schedule":
            said += map(how_often, workflow.crons)
        elif event != BY_HAND and (words is None or narrowed.get("branches", ("main",)) != ("main",)):
            raise Refused([f"EVENT_WITHOUT_WORDS {name}:{event}: {narrowed or 'nothing narrows it'}"])
        elif event != BY_HAND:
            said.append(words)
    *others, last = said or ["by hand"]
    text = f"{', '.join(others)} and {last}" if others else last
    return f"{text[0].upper()}{text[1:]}"


def _data_reasons(data: dict) -> list[str]:
    reasons: list[str] = []
    for name, rows in data["runs"].items():
        for index, row in enumerate(rows):
            where = f"runs.{name}[{index}]"
            reasons += shape_reasons(row, ("name", "says", "jobs"), (), where) or (
                [] if is_text(row["name"]) else [f"DATA_BAD_TEXT {where}"]
            )
    return reasons


def _rows(data: dict) -> dict[str, Rows]:
    """The lists of the cards; a workflow beside the way of a change is given with when it runs."""
    rows = {name: [(row["name"], row["says"]) for row in given] for name, given in data["runs"].items()}
    return rows | {"beside": [(name, f"{{when_{index}}}. {says}") for index, (name, says) in enumerate(rows["beside"])]}


def _times(data: dict, workflows: dict[str, Workflow]) -> dict[str, str]:
    """When each workflow beside the way of a change runs, under the name that `_rows` gives it; and those by hand."""
    beside = [(row["name"], next(iter(row["jobs"]))) for row in data["runs"]["beside"]]
    *others, last = [title for title, name in beside if BY_HAND in workflows[name].events]
    return {f"when_{index}": _when(name, workflows[name]) for index, (_, name) in enumerate(beside)} | {
        "by_hand": f"{', '.join(others)} and {last}"
    }


def _lists(repo: Repo, data: dict) -> Lists:
    try:
        workflows = read_workflows(repo)
        reasons = _data_reasons(data) or _place_reasons(data, workflows) or _gate_reasons(data, workflows)
        reasons = reasons or _condition_reasons(data, workflows)
        if reasons:
            raise Refused(reasons)
        return Lists(_rows(data), _machines(data, workflows) | _times(data, workflows))
    except Unread as unread:
        raise Refused([str(unread)]) from None


def _job_table(data: dict) -> list[str]:
    """Which jobs do each step, for a reader who looks for one of them."""
    rows = []
    for given in data["runs"].values():
        for row in given:
            jobs = " · ".join(
                f"{link(f'{FOLDER}/{name}', name, DOCUMENT)}: {', '.join(f'`{job}`' for job in each)}"
                for name, each in row["jobs"].items()
            )
            rows.append(f"| {markdown_text(row['name'])} | {jobs} |")
    return ["| Step | Workflow and jobs |", "| --- | --- |", *rows]


def draw(repo: Repo) -> tuple[dict[str, str], list[Block]]:
    """The picture by its path, and the block of the document that shows it."""
    story = read_story(repo, DATA, OWN, lambda data: _lists(repo, data))
    lines = [
        figure(PICTURE, description(story), DOCUMENT),
        "",
        *told_whole(story),
        "",
        *folded("The jobs behind each step", _job_table(story.data)),
        "",
        *evidence(story, DOCUMENT),
    ]
    return {PICTURE: render(story)}, [Block(DOCUMENT, "codebase-change", (DATA, FOLDER), lines)]
