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
# Who merges with the token of a job, as GitHub names it. source: `merged_by` of pull request 648, merged by that run.
MERGER = "github-actions[bot]"
# What the resolver writes on its job when nothing says what came of its request to merge, and then the number of the
# pull request. GitHub can make the merge once the job has ended, and answers the next request that one is in progress.
# source: Ovis-Gestao-de-Ovinos/ovis-site#51 and jmorrison-juniper/MistHelper#4536, read on 24 December 2026
UNKNOWN = "Merge without an answer"


class Attempt(NamedTuple):
    """This run, and how many times it was started: 1, then one more each time that it is started again.

    source: https://docs.github.com/en/actions/reference/workflows-and-actions/variables, `GITHUB_RUN_ATTEMPT`"""

    run: str
    number: int


def nothing_says(number):
    """The line that names, for a later attempt, a pull request that may be merged."""
    return f"::notice title={UNKNOWN}::#{number}"


def _named(jobs, repository, api):
    """The pull requests that an earlier attempt named so, once they are merged into main, whoever merged them.
    source: https://docs.github.com/en/rest/checks/runs#list-check-run-annotations"""
    for job in jobs:
        for note in api.records(f"/repos/{repository}/check-runs/{job['id']}/annotations"):
            number = re.fullmatch(r"#([0-9]+)", note["message"] or "") if note["title"] == UNKNOWN else None
            if number:
                pr = api.request("GET", f"/repos/{repository}/pulls/{number[1]}")
                if pr["merged"] is True and pr["base"]["ref"] == "main":
                    yield pr


def _made_while(jobs, repository, api):
    """Those that main got by the merge of a job while one of these ran: a job whose machine was lost names none.

    The job that merges is alone in its group from the moment when a machine takes it, so what a job merged since then
    it merged itself. What a person merged meanwhile has that person's name. The commit of a merge has the time of the
    merge, or the second before it.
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
    """The pull requests that this run merged in an attempt before this one, by their number.

    An attempt whose job no machine took merged nothing, and GitHub gives that job the time of its wait, in which
    another run can have merged.
    source: the job 159279558118 (`runner_id` 0, `started_at` the time at which it was created)"""
    if attempt.number == 1:
        return {}
    jobs = api.records(f"/repos/{repository}/actions/runs/{attempt.run}/jobs?filter=all", "jobs")
    earlier = [job for job in jobs if job["name"] == JOB and job["runner_id"] and job["run_attempt"] < attempt.number]
    found = (*_named(earlier, repository, api), *_made_while(earlier, repository, api))
    return {pr["number"]: pr for pr in found}
