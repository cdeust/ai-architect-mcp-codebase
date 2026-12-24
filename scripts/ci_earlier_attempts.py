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
# The step of that job that runs the resolver, and how a step ends that wrote all it had to say. GitHub leaves the
# step of a lost machine `in_progress`, without a conclusion, and writes `cancelled` on one that was cut. One that the
# job did not come to has no start, or was skipped.
# source: the jobs 159287933852 of cdeust/architect-os (a machine lost) and 159374583940 and 159373189230 of this
# repository (cancelled), read on 24 December 2026
STEP = "Resolve protected merge"
ENDED = ("success", "failure", "skipped")
# Who merges with the token of a job, as GitHub names it. source: `merged_by` of pull request 648, merged by that run.
MERGER = "github-actions[bot]"
# What the resolver writes on its job once GitHub confirmed the merge that it asked for, and then the number of the pull
# request.
MADE = "Merged"
# The same when nothing says what came of its request. GitHub can make the merge once the job has ended, and answers the
# next request that one is in progress.
# source: Ovis-Gestao-de-Ovinos/ovis-site#51 and jmorrison-juniper/MistHelper#4536, read on 24 December 2026
UNKNOWN = "Merge without an answer"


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
    # Those that a job merged while an attempt ran that was cut before it could name one.
    meanwhile: dict[int, dict]


def names_its_merge(number):
    """The line that names, for a later attempt, a pull request that this one merged."""
    return f"::notice title={MADE}::#{number}"


def nothing_says(number):
    """The line that names, for a later attempt, a pull request that may be merged."""
    return f"::notice title={UNKNOWN}::#{number}"


def _named(jobs, repository, api):
    """The pull requests that an earlier attempt named, once they are merged into main, whoever merged them.
    source: https://docs.github.com/en/rest/checks/runs#list-check-run-annotations"""
    for job in jobs:
        for note in api.records(f"/repos/{repository}/check-runs/{job['id']}/annotations"):
            said = note["title"] in (MADE, UNKNOWN)
            number = re.fullmatch(r"#([0-9]+)", note["message"] or "") if said else None
            if number:
                pr = api.request("GET", f"/repos/{repository}/pulls/{number[1]}")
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


def merged_before(attempt, repository, api):
    """What main got by the attempts of this run before this one. A job whose step never began merged nothing and said
    nothing: one that no machine took has none. Of the others the time is asked about for want of a word alone.
    source: https://docs.github.com/en/rest/actions/workflow-jobs#list-jobs-for-a-workflow-run: `steps` is optional"""
    if attempt.number == 1:
        return Earlier({}, {})
    ran = [
        (job, step["conclusion"])
        for job in api.records(f"/repos/{repository}/actions/runs/{attempt.run}/jobs?filter=all", "jobs")
        if job["name"] == JOB and job["run_attempt"] < attempt.number
        for step in job.get("steps") or ()
        if step["name"] == STEP and step["started_at"]
    ]
    named = _named([job for job, _ in ran], repository, api)
    meanwhile = _made_while([job for job, end in ran if end not in ENDED], repository, api)
    return Earlier({pr["number"]: pr for pr in named}, {pr["number"]: pr for pr in meanwhile})
