"""What the resolver merged in an attempt of its run before this one, and did not test (ADR-0062, point 15).

A run that merges tests what it merged. When it stops between the two and is started again, it has to find its merge: no
other run tests it, for the merge of a job starts no run of main. The run that woke it does not say which pull request
it was: a branch moves on, and a new pull request is opened from it.
"""

from __future__ import annotations

import re
from typing import NamedTuple

# The job that runs ci_resolver.py, as GitHub names it: that of pipeline-after-merge.yml which calls, and that of
# pipeline-post-merge.yml. No other one merges beside it.
# source: runs 50939088719 and 50288336701 of this repository. The first merged pull request 648 while it ran.
JOB = "pipeline / resolve"
# The step of that job that runs the resolver, and how a step ends on a machine that sent all that the resolver wrote. A
# process that is killed ends its step in failure. GitHub leaves the step of a lost machine `in_progress`, without a
# conclusion, and writes `cancelled` on one that was cut. One that the job did not come to has no start, or was skipped.
# source: the jobs 159287933852 of cdeust/architect-os (a machine lost) and 159374583940 and 159373189230 of this
# repository (cancelled), read on 24 December 2026
STEP = "Resolve protected merge"
ENDED = ("success", "failure", "skipped")
# Who merges with the token of a job, as GitHub names it. source: `merged_by` of pull request 648, merged by that run.
MERGER = "github-actions[bot]"
# What the resolver writes on its job right before it asks GitHub for a merge, and then the number of the pull request:
# GitHub can make the merge once the process was killed, or the job has ended. The machine sends each line as it comes.
ASKED = "Merge asked for"
# The same once GitHub confirmed that merge, and once it refused it: another run can still merge that one.
MADE, REFUSED = "Merged", "Merge refused"
# The same when nothing says what came of the request, or what became of one that was merged already. GitHub answers the
# next request that a merge is in progress.
# source: Ovis-Gestao-de-Ovinos/ovis-site#51 and jmorrison-juniper/MistHelper#4536, read on 24 December 2026
UNKNOWN = "Merge without an answer"
# How many of these lines the machine sends of one step. The later ones are in the log alone, which GitHub has not of a
# job whose machine was lost.
# source: https://github.com/actions/runner, src/Runner.Worker/ExecutionContext.cs, AddIssue and its
# `_maxCountPerIssueType`, read on 24 December 2026
KEPT = 10


class Attempt(NamedTuple):
    """This run, and how many times it was started: 1, then one more each time that it is started again.

    source: https://docs.github.com/en/actions/reference/workflows-and-actions/variables, `GITHUB_RUN_ATTEMPT`"""

    run: str
    number: int


class Earlier(NamedTuple):
    """The pull requests that main got by the attempts before this one, by their number.

    One that is found by its time alone can also be the merge that another run asked for, and that GitHub made late."""

    # Those that an attempt named.
    named: dict[int, dict]
    # Those that a job merged while an attempt ran of which a line can be missing.
    meanwhile: dict[int, dict]


def asks_for(number):
    """The line that names, for a later attempt, a pull request whose merge this one is about to ask for."""
    return f"::notice title={ASKED}::#{number}"


def was_refused(number):
    """The line that takes that name back: GitHub answered, and made no merge."""
    return f"::notice title={REFUSED}::#{number}"


def names_its_merge(number):
    """The line that names, for a later attempt, a pull request that this one merged."""
    return f"::notice title={MADE}::#{number}"


def nothing_says(number):
    """The line that names, for a later attempt, a pull request that may be merged."""
    return f"::notice title={UNKNOWN}::#{number}"


def _named(noted, repository, api):
    """The pull requests that an earlier attempt named in its notes and did not take back, once they are merged into
    main, whoever merged them."""
    for notes in noted:
        said = {ASKED: [], MADE: [], UNKNOWN: [], REFUSED: []}
        for note in notes:
            if note["title"] in said:
                said[note["title"]] += re.findall(r"\A#([0-9]+)\Z", note["message"] or "")
        refused = said.pop(REFUSED)
        for number in dict.fromkeys(number for named in said.values() for number in named if number not in refused):
            pr = api.request("GET", f"/repos/{repository}/pulls/{number}")
            if pr["merged"] is True and pr["base"]["ref"] == "main":
                yield pr


def _made_while(jobs, repository, api):
    """Those that main got by the merge of a job while one of these ran.

    The job that merges is alone in its group from the moment when a machine takes it, so what a job merged since then
    it merged itself, or GitHub made late what an earlier run had asked for. What a person merged meanwhile has that
    person's name. The commit of a merge has the time of the merge, or the second before it.
    source: https://docs.github.com/en/rest/commits/commits#list-commits, `since`; the 92 last merges of this
    repository and the 87 last ones of ai-architect-mcp-spec, read on 24 December 2026"""
    spans = sorted((job["started_at"], job["completed_at"]) for job in jobs)

    def meanwhile(time):
        return any(start <= time <= end for start, end in spans)

    for commit in api.records(f"/repos/{repository}/commits?sha=main&since={spans[0][0]}") if spans else ():
        if meanwhile(commit["commit"]["committer"]["date"]):
            for listed in api.records(f"/repos/{repository}/commits/{commit['sha']}/pulls"):
                pr = api.request("GET", f"/repos/{repository}/pulls/{listed['number']}")
                by = (pr["merged_by"] or {}).get("login")
                if by == MERGER and pr["merge_commit_sha"] == commit["sha"] and meanwhile(pr["merged_at"]):
                    yield pr


def _began(job):
    """Whether the resolver can have run in this job. It did not in one that no machine took, or that ended before its
    step. Of one that a machine took GitHub can give no steps: then nobody knows where it stopped.
    source: https://docs.github.com/en/rest/actions/workflow-jobs#list-jobs-for-a-workflow-run: `steps` is optional"""
    steps = job.get("steps")
    return bool(job["runner_id"]) and (not steps or any(step["name"] == STEP and step["started_at"] for step in steps))


def _is_told_in_part(job, notes):
    """Whether a line that the resolver wrote in this job can be missing from its notes: nothing says that its step
    ended, or there are as many notes as GitHub keeps of a step."""
    ended = any(step["name"] == STEP and step["conclusion"] in ENDED for step in job.get("steps") or ())
    return not ended or len(notes) >= KEPT


def merged_before(attempt, repository, api):
    """What main got by the attempts of this run before this one. The time is asked about for want of a word alone."""
    if attempt.number == 1:
        return Earlier({}, {})
    ran = [
        job
        for job in api.records(f"/repos/{repository}/actions/runs/{attempt.run}/jobs?filter=all", "jobs")
        if job["name"] == JOB and job["run_attempt"] < attempt.number and _began(job)
    ]
    # source: https://docs.github.com/en/rest/checks/runs#list-check-run-annotations
    noted = [list(api.records(f"/repos/{repository}/check-runs/{job['id']}/annotations")) for job in ran]
    named = _named(noted, repository, api)
    in_part = [job for job, notes in zip(ran, noted) if _is_told_in_part(job, notes)]
    meanwhile = _made_while(in_part, repository, api)
    return Earlier({pr["number"]: pr for pr in named}, {pr["number"]: pr for pr in meanwhile})
