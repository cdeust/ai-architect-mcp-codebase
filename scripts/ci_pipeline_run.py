"""The Pipeline that a pull request is merged on: which run that is, and what it ran; and the one that tests the commit
of a merge on main.

They are in the proved tables of rattle/tested_run and rattle/after_merge (ADR-0064). ci_resolver.py asks.
"""

from __future__ import annotations

from ci_decisions import decide
from ci_github import require, runs_of
from ci_merge_policy import COUNTS
from ci_merge_result import ran_on
from ci_steps import PASS, step


PIPELINE = ".github/workflows/pipeline.yml"


def _whose(run, pr, repository):
    """Which pull request this run of the Pipeline tested, by the tables: "this" one, "another", or "unnamed" when
    GitHub does not say. What GitHub was asked for is read again: a filter that it dropped would let another run in."""
    told = ran_on(run, repository)
    answer = decide(
        "tested_run",
        "run",
        by_pull_request=run.get("event") == "pull_request",
        of_this_repository=(run.get("head_repository") or {}).get("full_name") == repository,
        of_pipeline=run.get("path") == PIPELINE,
        outside_main=run.get("head_branch") not in (None, "", "main"),
    )
    return decide(
        "tested_run",
        "whose",
        ran_here=answer == PASS,
        same_branch=run.get("head_branch") == pr["head"]["ref"],
        same_head=run.get("head_sha") == pr["head"]["sha"],
        names_one=told is not None,
        same_number=told is not None and told[0] == pr["number"],
    )


# source: the matrix of the environment and install jobs of pipeline.yml.
RUNNERS = ("ubuntu-latest", "macos-latest", "windows-latest")
# Whether the run tested the three systems, by what the table says of its two matrices.
SYSTEMS = {"all": True, "linux_alone": False}
INEXACT = {
    "environment_inexact": "source merge gate requires the exact environment matrix",
    "install_inexact": "source merge gate requires the exact install matrix",
    "unlike": "source merge gate requires the same environment and install matrices",
}


def validate_jobs(jobs):
    # Owner rule 2026-10-29: the required jobs are the tests, the proof of the
    # decisions (ADR-0062), which its own workflow makes, and their
    # aggregate `merge`; the Claude verdict is read by
    # review_approves. Overall success alone accepts skipped jobs.
    # ADR-1133: environment and install ran on the three systems, or both on
    # Linux alone. False is returned for Linux alone: resolve() then requires a
    # documentation-only pull request.
    required = ["contract", "unit", "regression", "proof / proof", "e2e", "merge"]
    facts, names = {}, sorted(job["name"] for job in jobs)
    for category in ("environment", "install"):
        actual = [name for name in names if name.startswith(f"{category} (")]
        full = sorted(f"{category} ({runner})" for runner in RUNNERS)
        facts[f"{category}_full"] = actual == full
        facts[f"{category}_linux"] = actual == [f"{category} ({RUNNERS[0]})"]
        required.extend(actual)
    systems = decide("tested_run", "matrices", **facts)
    require(systems in SYSTEMS, INEXACT.get(systems))
    for name in required:
        matching = [job for job in jobs if job.get("name") == name]
        step(
            "tested_run",
            "job",
            about=name,
            once=len(matching) == 1,
            completed=lambda: matching[0].get("status") == "completed",
            succeeded=lambda: matching[0].get("conclusion") == "success",
        )
    return SYSTEMS[systems]


def effective_jobs(rows, run):
    # GitHub list-jobs filter=all includes jobs retained from earlier attempts.
    # source: https://docs.github.com/en/rest/actions/workflow-jobs#list-jobs-for-a-workflow-run
    indexed, identities = {}, set()
    for job in rows:
        attempt, identity, name = job.get("run_attempt"), job.get("id"), job.get("name")
        require(type(attempt) is int and 0 < attempt <= run["run_attempt"],
                "invalid job attempt")
        require(type(identity) is int and identity > 0 and identity not in identities,
                "invalid or duplicate job identity")
        require(job.get("run_id") == run["id"] and job.get("head_sha") == run["head_sha"],
                "job source identity differs")
        require(isinstance(name, str), "invalid job name")
        identities.add(identity)
        previous = indexed.get(name)
        require(previous is None or previous["run_attempt"] != attempt,
                "duplicate job name in one attempt")
        if previous is None or attempt > previous["run_attempt"]:
            indexed[name] = job
    return list(indexed.values())


def _as_it_ended(path, api):
    """A run as GitHub has it now, and its jobs once it has ended.

    The jobs of a run that still goes on change while they are read, so they are read after its end. It is read again
    after them, and they too if it was started again meanwhile: GitHub can still give the jobs of the attempt before.
    Each turn reads the jobs of a later attempt than the last, so the turns end."""
    run, attempt, jobs = api.request("GET", path), None, []
    while run.get("status") == "completed" and run.get("run_attempt") != attempt:
        attempt = run.get("run_attempt")
        jobs = list(api.records(f"{path}/jobs?filter=all", "jobs"))
        run = api.request("GET", path)
    return run, jobs


def _runs_of(pr, repository, api):
    """The runs of the Pipeline on this head, the newest first, each with whose it is.

    GitHub can list a run for a while as it was before its end, and a merge that waits for one that ended would not be
    looked at again. So one that would be waited for is read by its number."""
    path = f"/repos/{repository}/actions/runs"
    listed = api.records(runs_of(repository, "pipeline.yml", pr["head"]["sha"]), "workflow_runs")
    runs = {}
    for run in sorted(listed, key=lambda run: run["id"], reverse=True):
        if _goes_on(run, _whose(run, pr, repository)):
            run = api.request("GET", f"{path}/{run['id']}")
        runs[run["id"]] = run, _whose(run, pr, repository)
    return runs


def _goes_on(run, whose):
    """Whether it may be of this pull request, and has not ended."""
    return whose == "unnamed" and run.get("status") != "completed"


def pipeline_of(pr, repository, api):
    """The last Pipeline of this pull request, which succeeded, and whether it tested the three systems.

    A pull request that is opened again has a new one, on a merge with main as it is then, so an older one that
    succeeded stands in for none that failed or still runs. Without one the merge is held, and its own completion wakes
    the resolver. Another pull request can have the same commit: that of another branch, of a stranger, or of this
    branch into another base. Its Pipeline tested another merge.

    GitHub names no pull request in a run whose file calls no proof of its own commit, or that did not start. Such a
    run lets nothing in. While a newer one goes on, it can be of this pull request, on a later merge: the merge waits
    for its end, whatever it is, as the start of a job again does (ci_run_awaited.py), and that end wakes the resolver.
    One that ended keeps nothing from the run that names this one. If it was of this one, GitHub did not start it, or
    its file is at fault: main has that file, or this one changes it, and then a person merges it (ci_judges.py).
    GitHub names the pull request of any other run from the queue on (run 51668489566)."""
    runs = _runs_of(pr, repository, api)
    whose = {identity: which for identity, (_, which) in runs.items()}
    last = next((identity for identity, which in whose.items() if which == "this"), None)
    run, jobs = {}, []
    if last is not None:
        run, jobs = _as_it_ended(f"/repos/{repository}/actions/runs/{last}", api)
        whose[last] = _whose(run, pr, repository)
    # Those that are newer than the last: all of them when there is none.
    awaited = [str(identity) for identity, one in runs.items() if (last is None or identity > last) and _goes_on(*one)]
    step(
        "tested_run",
        "pipeline",
        about=", ".join(awaited),
        is_there=whose.get(last) == "this",
        completed=run.get("status") == "completed",
        succeeded=run.get("conclusion") == "success",
        one_is_unnamed="unnamed" in whose.values(),
        unnamed_goes_on=bool(awaited),
    )
    require(type(run.get("run_attempt")) is int and run["run_attempt"] > 0, "invalid source run attempt")
    require(run["id"] == last, "source run identity changed")
    return run, validate_jobs(effective_jobs(jobs, run))


# source: https://docs.github.com/en/rest/actions/workflow-runs#list-workflow-runs-for-a-workflow, `status`
TO_COME = ("queued", "in_progress", "waiting", "pending", "requested")


def _push_covers_commit(push, sha):
    weight = decide(
        "after_merge",
        "push",
        by_push=push.get("event") == "push",
        this_commit=push.get("head_sha") == sha,
        of_pipeline=push.get("path") == PIPELINE,
        on_main=push.get("head_branch") == "main",
        to_come=push.get("status") in TO_COME,
        completed=push.get("status") == "completed",
        said=push.get("conclusion") in ("success", "failure"),
    )
    return weight == COUNTS


def _has_push_pipeline(repository, sha, api):
    # Human merges normally have a push run already. Observe once; a
    # not-yet-visible push can cause duplicate tests, never skipped tests.
    pushes = api.records(
        f"/repos/{repository}/actions/workflows/pipeline.yml/runs?event=push&head_sha={sha}",
        "workflow_runs",
    )
    return any(_push_covers_commit(push, sha) for push in pushes)
