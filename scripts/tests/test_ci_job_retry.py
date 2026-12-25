"""A job that got no machine or no answer runs again, against a GitHub in memory (scripts/ci_job_retry.py, ADR-0061)."""

import copy
import itertools
import json
import os
import re
import subprocess
import sys
import tempfile
import unittest
from datetime import datetime, timedelta
from functools import cache
from pathlib import Path
from unittest import mock
from urllib.parse import parse_qsl, unquote

import yaml

ROOT = Path(__file__).resolve().parents[2]
WORKFLOWS = ROOT / ".github" / "workflows"
sys.path.insert(0, str(ROOT / "scripts"))
sys.path.insert(0, str(ROOT / "scripts" / "tests"))
import ci_github  # noqa: E402
import ci_ended_jobs as JOBS  # noqa: E402, N812
import ci_ended_runs as ENDED  # noqa: E402, N812
import ci_job_retry as RETRY  # noqa: E402, N812
import ci_run_awaited as AWAITED  # noqa: E402, N812
from job_logs import Played, note as written  # noqa: E402

REPO = "o/r"
SHA = "a" * 40
NOTE = "The job was not acquired by Runner of type hosted even after multiple attempts"
LOST = "The hosted runner lost communication with the server. Anything in your workflow that terminates the runner"
# The jobs 89677208160 and four others of this repository, 25 July 2026.
CUT = "GitHub Actions has encountered an internal error when running your job."
SESSION = "Claude session failure"
# What the steps of the seven jobs that GitHub lost from 24 November to 24 December 2026 wrote (ADR-0061), but for the
# two that docker ended: the log alone has why (test_ci_job_log.py).
SEEN = (
    "unable to access 'https://github.com/o/r/': Connection timed out after 300025 milliseconds",
    "Failed to CreateArtifact: Failed to make request after 5 attempts: Request timeout: /twirp/github.actions",
    "unable to access 'https://github.com/o/r/': Failed to connect to github.com port 443 after 19 ms: Couldn't "
    "connect to server",
    "unable to access 'https://github.com/o/r/': The requested URL returned error: 503",
)
DOWN = SEEN[-1]
# The number of the last sweep, and of its job; and of the one that asks.
SWEEP = 7000001
HERE = 7999999
# The sweep that asks, by no end of a run.
ALONE = RETRY.Woken((HERE, 1), None)
# What they write when what they ask for is not there, or may not be had, from the sources of the runner and of the
# actions at the commits that the workflows name.
REFUSED = (
    "Unable to resolve action `actions/checkout@" + "5" * 40 + "`, unable to find version `" + "5" * 40 + "`",
    "An action could not be found at the URI 'https://codeload.github.com/o/r/tar.gz/x' (1F40:3E8)",
    "Failed to download archive 'https://codeload.github.com/o/r/tar.gz/x' after 1 attempts.",
    # The runner ends so whatever stopped it, and says what did beside it (test_ci_evidence_of_a_silence.py).
    "Failed to download archive 'https://codeload.github.com/o/r/tar.gz/x' after 3 attempts.",
    "Failed to resolve action download info.",
    "Docker pull failed with exit code 1",
    "Can't use 'tar -xzf' extract archive file: /x.tar.gz",
    "Unable to download artifact(s): Artifact download failed after 5 retries.",
    "InternalError: error creating signing certificate - (400) Bad Request",
    "InternalError: error creating tlog entry - (409) Conflict",
    'missing "id-token" permission. Please add "permissions: id-token: write" to your workflow.',
    "No files were found with the provided path: reports/timeout-503.json. No artifacts will be uploaded.",
    "Failed to CreateArtifact: Received non-retryable error: Failed request: (409) Conflict: an artifact with this "
    "name already exists on the workflow run",
    "Unable to download artifact(s): Artifact not found for name: review",
    "A branch or tag with the name 'claude/fix-error-503' could not be found",
    "couldn't find remote ref refs/pull/7/merge",
    "remote error: upload-pack: not our ref " + SHA,
    "unable to access 'https://github.com/o/r/': The requested URL returned error: 403",
    "The process '/usr/bin/git' failed with exit code 128",
    "Resource not accessible by integration",
    "Process completed with exit code 1.",
)


# The line by which a sweep leaves the runs that it holds to the next one, and that of a sweep that holds none.
LEAVES = "::notice title=Next sweep reads again::"
NONE = f"{LEAVES}none"


def at(time):
    return datetime.fromisoformat(f"2026-12-20T{time}+00:00")


def run_of(**changed):
    run = {
        "id": 41,
        "path": ".github/workflows/pipeline-after-merge.yml",
        "event": "workflow_run",
        "conclusion": "failure",
        "run_attempt": 1,
        "created_at": "2026-12-20T00:00:00Z",
        "updated_at": "2026-12-20T01:00:00Z",
        "display_title": "Pipeline after merge",
        "head_branch": "main",
        "head_sha": SHA,
        "head_repository": REPO,
        "referenced_workflows": [],
    }
    run |= changed
    # When this attempt began.
    return {"run_started_at": run["created_at"], **run}


def tested(**changed):
    """A run of the Pipeline that is for no pull request."""
    return run_of(**{"path": ".github/workflows/pipeline.yml", "event": "push", "display_title": "a commit", **changed})


@cache
def named_in(file):
    """The name of a workflow, that of its file when it has none, and whether it gives a title to its runs."""
    flow = yaml.safe_load(file.read_text(encoding="utf-8")) if file.is_file() else {}
    return flow.get("name", str(file.relative_to(ROOT))), "run-name" in flow


def named_by_github(run):
    """What GitHub gives as the `name` of a run and as the `workflow_name` of each of its jobs: the title of the run
    when the workflow has a `run-name`, and else the name of the workflow (run 51668544113 of this repository, a review:
    "PR Review claude/lost-jobs-179810785710995 ab187025bc76b9f2647f50175bb526c36c625bc2")."""
    name, has_title = named_in(ROOT / run["path"])
    return run["display_title"] if has_title else name


def review_of(head="b" * 40, **changed):
    """A run of the review of that head: GitHub files it under the default branch."""
    named = {"path": ".github/workflows/claude-review.yml", "display_title": f"PR Review claude/x {head}"}
    return run_of(**{**named, **changed})


def pull(head="b" * 40, branch="claude/x", owner="o", state="open", number=7):
    """A pull request, as the fake keeps it."""
    return {"head": head, "branch": branch, "owner": owner, "state": state, "number": number}


def of_a_pull(**changed):
    """A run of a pull request of this repository."""
    return run_of(**{"event": "pull_request", "head_branch": "claude/x", **changed})


def job_of(**changed):
    job = {"id": 410, "name": "environment", "conclusion": "cancelled"}
    job |= {"runner_id": 0, "steps": 0, "completed_at": "2026-12-20T00:50:00Z"}
    job |= {"failed": [], "reached": [], "note": NOTE, "title": None}
    return {**job, **changed}


def ran(identity, conclusion="success", *failed, **changed):
    """A job a machine ran, which failed at the steps of `failed`."""
    job = {"id": identity, "name": "unit", "conclusion": conclusion, "runner_id": 7, "steps": 3, "failed": list(failed)}
    return job_of(**{**job, "reached": ["Set up job", *failed], **changed})


def unserved(identity, *failed, **changed):
    """A job that failed at the steps of `failed`, the first because a service did not answer."""
    return ran(identity, "failure", *failed, **{"note": DOWN, **changed})


ASKS = "Require the test jobs of this run"
CHECKOUT = "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1"
ADMISSION = "python3 -I scripts/ci_start.py scripts/ci_admission.py"


def merge_of(*failed, conclusion="failure", **changed):
    """The job that waits for the test jobs, which failed at the steps of `failed`."""
    return ran(412, conclusion, *failed, **{"name": "merge", **changed})


def lost(identity=410, *failed, **changed):
    """A job whose machine GitHub lost, in the middle of a step: no step says that it failed."""
    return {**ran(identity, "failure", *failed), "note": LOST, **changed}


def silent(identity=410, word="RATE_LIMIT", **changed):
    """A job whose session says why it failed, in one word."""
    return ran(identity, "failure", "PR Review", **{"note": word, "title": SESSION, **changed})


def played(job):
    """What the steps of the job did, each for two seconds: the first that failed, or else the last, wrote at its end
    what is noted, the last note first, and the others nothing. What GitHub says itself of the job is in no log."""
    notes = [(job["title"], job["note"])] if job["note"] else []
    notes = [*notes, *job.get("more", ())]
    notes = [written(str(message), job.get("level", "error"), title or "") for title, message in reversed(notes)]
    said = [note for note in notes if note["message"] in (NOTE, LOST, CUT) or not job["reached"]]
    writes = next(iter(job["failed"]), job["reached"][-1] if job["reached"] else None)
    ends = {name: "failure" for name in job["failed"]}
    steps = [
        (name, ends.get(name, "success"), 2, *(note for note in notes if name == writes and note not in said))
        for name in dict.fromkeys(job["reached"])
    ]
    found = Played(*steps)
    places = {"path": ".github", "start_line": 1, "annotation_level": "failure"}
    found.annotations += [{"title": note["title"], "message": note["message"], **places} for note in said]
    return found


NOT_FOUND = subprocess.CalledProcessError(1, "gh", stderr=b"gh: Not Found (HTTP 404)")
# What the list of the runs of a workflow can be asked for.
# source: https://docs.github.com/en/rest/actions/workflow-runs#list-workflow-runs-for-a-workflow, `status`
STATES = {"requested", "waiting", "pending", "queued", "in_progress", "completed", "success", "failure", "cancelled"}
STATES |= {"skipped", "neutral", "stale", "timed_out", "action_required"}


class GitHub:
    """Answers what `gh api` would; `asked` keeps the calls, but for what the last sweep left, and `started` what was
    asked to run again. `before` holds the jobs of the earlier attempts, which the list of every attempt gives too.
    `last` is when that sweep began, `ended_as` how it ended, and `said` what its job wrote: that it left no run when it
    is None. So it is for the others that ended, and one that goes on has written nothing."""

    def __init__(self, runs, jobs, pulls=(), last="2026-12-20T00:59:59Z", refused=(), before=(), issues=None):
        self.runs, self.jobs, self.pulls, self.last, self.issues = runs, jobs, pulls, last, issues or {}
        self.refused, self.before, self.asked, self.started, self.said = refused, list(before), [], [], None
        self.ended_as = "success"
        # The runs of this workflow that others made: a pull request can change its file, from a branch it calls `main`.
        self.forged = []
        # The state in which GitHub still gives a sweep that has ended, in the lists, and by its number too when it is
        # one of `behind`; the sweeps that are gone, and are in the lists alone; and those that no list has yet.
        self.late, self.behind, self.gone, self.unseen = {}, set(), set(), set()
        # The filters of the list of the sweeps that it does not apply.
        self.drops = ()
        # The runs that the lists do not have yet: GitHub gives each by its number before.
        self.unlisted = set()
        # Each attempt that was started again already, by its run.
        self.again = set()
        # The time at which it is asked, when a test says it, and the sweep that asks.
        self.now, self.own = None, ALONE.own

    def __call__(self, arguments):
        path = arguments[0].removeprefix(f"repos/{REPO}/")
        if not re.search(r"/7\d{6,7}\b", path):
            self.asked.append(path)
        if log := re.fullmatch(r"actions/jobs/(\d+)/logs", path):
            assert len(arguments) == 1, arguments
            return played(self.job(log[1])).log
        if "POST" in arguments:
            assert arguments[1:] == ["--method", "POST"], arguments
            attempt = self.attempt_of(path)
            # A run that goes on, or that was started again already, is refused, though a list still says that it ended,
            # and so is one of 30 days.
            if path in self.refused or attempt in self.again or self.is_old(attempt[0]):
                raise subprocess.CalledProcessError(1, "gh")
            self.again.add(attempt)
            self.started.append(path.removeprefix("actions/"))
            return ""
        return "\n".join(json.dumps(row) for row in self.answer(path, arguments[-1]))

    def attempt_of(self, path):
        """The run that a request to start again is for, and its attempt."""
        one, number = re.fullmatch(r"actions/(?:(jobs)|runs)/(\d+)/rerun(?(1)|-failed-jobs)", path).groups()
        run = self.job(number).get("run", 41) if one else int(number)
        return run, next(held["run_attempt"] for held in self.runs if held["id"] == run)

    def is_old(self, number):
        # source: https://docs.github.com/en/actions/how-tos/manage-workflow-runs/re-run-workflows-and-jobs
        [run] = [run for run in self.runs if run["id"] == number]
        return self.now is not None and self.now >= datetime.fromisoformat(run["created_at"]) + timedelta(days=30)

    def answer(self, path, jq):
        if path.startswith("actions/workflows/job-retry.yml/runs"):
            return self.sweeps(dict(parse_qsl(path.partition("?")[2])))
        if of_a_sweep := re.fullmatch(r"(actions/runs|check-runs)/(7\d{6})(?:/attempts/)?(\d)(/.+)?", path):
            return self.of_a_sweep(*of_a_sweep.groups())
        if path.startswith("actions/runs?"):
            asked = r"actions/runs\?status=(failure|cancelled)&created=([^.&]+)\.\.([^&]+)&per_page=(1|100)"
            ended, since, until, page = re.fullmatch(asked, path).groups()
            listed = [run for run in self.runs if run["id"] not in self.unlisted]
            found = [run for run in listed if run["conclusion"] == ended and since <= run["created_at"] <= until]
            return [len(found)] if page == "1" else found
        if alone := re.fullmatch(r"actions/runs/(\d+)", path):
            found = [run for run in self.runs if run["id"] == int(alone[1])]
            if not found:
                raise NOT_FOUND
            return [{"status": "completed" if found[0]["conclusion"] else "in_progress", **found[0]}]
        if path.startswith("pulls?"):
            owner, branch = re.fullmatch(r"pulls\?state=open&head=([\w-]+):([^&]+)&per_page=100", path).groups()
            asked = {"state": "open", "owner": owner, "branch": unquote(branch)}
            return [{"head": pull["head"]} for pull in self.pulls if asked.items() <= pull.items()]
        if path.startswith("issues/"):
            return [{"state": self.issues[path.removeprefix("issues/")]}]
        if path.startswith("pulls/"):
            assert jq == "{state, head: .head.sha}", jq
            [pull] = [pull for pull in self.pulls if str(pull["number"]) == path.removeprefix("pulls/")]
            return [{"state": pull["state"], "head": pull["head"]}]
        if path.startswith("actions/workflows/"):
            return self.newer(path, jq)
        if one := re.fullmatch(r"check-runs/(\d+)/annotations\?per_page=100", path):
            return played(self.job(one[1])).annotations
        number = int(re.fullmatch(r"actions/runs/(\d+)/jobs\?filter=\w+&per_page=100", path)[1])
        held = {"latest": [], "all": self.before}[re.search(r"filter=(\w+)", path)[1]]
        [run] = [run for run in self.runs if run["id"] == number]
        # A copy has the number of the attempt that copied it (51537229102 of this repository), and is made with it.
        first = {"run_attempt": run["run_attempt"] - 1, "created_at": run["created_at"]}
        last = {"run_attempt": run["run_attempt"], "created_at": run["run_started_at"]}
        found = [{**first, **job} for job in held] + [{**last, **job} for job in self.jobs]
        found = [job for job in found if job.get("run", 41) == number]
        return [{**job, "workflow_name": named_by_github(run), "ran": played(job).steps} for job in found]

    def all_sweeps(self):
        """Each attempt of the runs of this workflow as it is: the last one, those that others made, and the one that
        asks. GitHub numbers the runs one after the other, whoever made them."""
        ours = {"event": "schedule", "head_branch": "main", "head_repository": REPO}
        now = f"{self.now:%Y-%m-%dT%H:%M:%SZ}" if self.now else "2026-12-20T00:59:59Z"
        own = {"id": self.own[0], "run_attempt": self.own[1], "conclusion": None}
        held = [*self.forged, {"created_at": now, **ours, **own}]
        if self.last:
            held.append({"id": SWEEP, "created_at": self.last, **ours, "conclusion": self.ended_as, "said": self.said})
        places = {number: place for place, number in enumerate(sorted({run["id"] for run in held}), 1)}
        whole = {"run_attempt": 1, "said": None}
        whole = [{"updated_at": run["created_at"], "run_started_at": run["created_at"], **whole} for run in held]
        return [{**more, "run_number": places[run["id"]], **run} for more, run in zip(whole, held)]

    def given(self, run, late):
        """How GitHub gives this run of the workflow: one that has ended can be late, and then has no end."""
        state = self.late.get(run["id"]) if late else None
        ended = {"status": "completed" if run["conclusion"] else "in_progress"}
        return {**ended, **run, **({"status": state, "conclusion": None} if state else {})}

    def sweeps(self, asked):
        """The runs of this workflow, the last one first: all of them, page after page, or as GitHub picks them by
        branch, by event and by status: what it calls so is the state of a run, or its end. A run is there as its last
        attempt."""
        by, page = asked.keys() - {"per_page", "page"}, int(asked.get("page", 1))
        assert "per_page" in asked and by in (set(), {"status", "branch", "event"}), asked
        assert not by or asked["status"] in STATES, asked
        last = {run["id"]: run for run in sorted(self.all_sweeps(), key=lambda run: run["run_attempt"])}
        found = [self.given(run, True) for run in last.values() if run["id"] not in self.unseen]
        if "status" in by - set(self.drops):
            found = [run for run in found if asked["status"] in (run["status"], run["conclusion"])]
        for key, name in (("branch", "head_branch"), ("event", "event")):
            found = [run for run in found if key not in by - set(self.drops) or run[name] == asked[key]]
        size = int(asked["per_page"])
        return sorted(found, key=lambda run: run["id"], reverse=True)[size * (page - 1) : size * page]

    def of_a_sweep(self, kind, number, attempt, more):
        """An attempt of a run of this workflow; its one job, which has the number of both; or what that one wrote."""
        one = (int(number), int(attempt))
        found = [run for run in self.all_sweeps() if (run["id"], run["run_attempt"]) == one]
        if not found or one[0] in self.gone:
            raise NOT_FOUND
        [run] = found
        if kind == "check-runs":
            assert more == "/annotations?per_page=100", more
            nothing = [{"title": "Next sweep reads again", "message": "none"}] if run["conclusion"] else []
            return nothing if run["said"] is None else run["said"]
        if more is None:
            return [self.given(run, run["id"] in self.behind)]
        assert more == "/jobs?per_page=100", more
        return [{"id": int(number + attempt)}]

    def job(self, identity):
        return next(job for job in [*self.before, *self.jobs] if str(job["id"]) == identity)

    def newer(self, path, jq):
        """The runs of a workflow on a branch since a moment, the last one first, each with the fields asked for."""
        asked = r"actions/workflows/([\w.-]+)/runs\?branch=([^&]+)&created=%3E%3D([^&]+)&per_page=100"
        file, branch, since = re.fullmatch(asked, path).groups()
        wanted = {"path": f".github/workflows/{file}", "head_branch": unquote(branch)}
        states = ({"status": "completed" if run["conclusion"] else "in_progress", **run} for run in self.runs)
        found = [run for run in states if wanted.items() <= run.items() and run["created_at"] >= since]
        given = [field.partition(":")[0].strip() for field in re.search(r"{(.+)}", jq)[1].split(",")]
        return [{key: run.get(key) for key in given} for run in reversed(found)]


class Machines(GitHub):
    """A GitHub that starts the job it is asked for: the next attempt holds that job as `later` says it ends, and a copy
    of each other one, with another id and without its annotations. The copy of one that had no machine has `null` for
    the 0 of the original, and GitHub ends an attempt with a copy of a cancelled job `cancelled`, whatever failed beside
    it (attempt 2 of the run 51537229102 of this repository)."""

    def __init__(self, run, jobs, later):
        super().__init__([run], jobs)
        self.later = later

    def __call__(self, arguments):
        answer = super().__call__(arguments)
        if "POST" in arguments:
            run, identity = self.runs[0], int(arguments[0].split("/")[-2])
            made = {"run_attempt": run["run_attempt"], "created_at": run["run_started_at"]}
            self.before += [{**made, **job} for job in self.jobs]
            turn = 1000 * run["run_attempt"]
            copied = {"note": None, "title": None}
            # The attempt begins after the last of these ended, and what runs in it ends after that.
            began = later(max(job["completed_at"] or "" for job in self.jobs))
            ran = self.later.pop(0)
            ran = {**ran, "completed_at": ran["completed_at"] and max(ran["completed_at"], later(began))}
            self.jobs = [
                ran
                if job["id"] == identity
                else {**job, **copied, "id": turn + job["id"], "runner_id": job["runner_id"] or None}
                for job in self.jobs
            ]
            run["run_attempt"] += 1
            run["run_started_at"] = began
            copies = {job["conclusion"] for job in self.jobs if job["id"] > turn}
            bad = {job["conclusion"] for job in self.jobs} - {"success"}
            run["conclusion"] = "cancelled" if "cancelled" in copies else "failure" if bad else "success"
        return answer


def later(time):
    """The second after this one, as GitHub writes it."""
    return f"{datetime.fromisoformat(time) + timedelta(seconds=1):%Y-%m-%dT%H:%M:%SZ}"


def goes_on(job):
    """True when the job runs though one it needs did not succeed: its `if` holds a function of the state, and does not
    ask for the success of each (without that, GitHub skips the job, and it is no failure)."""
    condition, needs = str(job.get("if")), job.get("needs", [])
    needs = [needs] if isinstance(needs, str) else needs
    asked = set(re.findall(r"needs\.([\w-]+)\.result == 'success'", condition))
    return bool(re.search(r"always\(\)|cancelled\(\)|failure\(\)", condition)) and not set(needs) <= asked


def judges(name, documents, within=""):
    """The jobs of that file, and of those it calls, that run whatever became of the jobs they need, by the name GitHub
    gives them: the one of a called file comes after the name of the job that calls it."""
    for identity, job in documents[name]["jobs"].items():
        shown = within + job.get("name", identity)
        if goes_on(job):
            yield shown, job.get("steps", [])
        called = re.fullmatch(r"\./\.github/workflows/([\w.-]+\.yml)", job.get("uses", ""))
        if called:
            yield from judges(called[1], documents, f"{shown} / ")


def that_go_on(documents):
    """The jobs of that kind in every run, by file and by name, each with its steps. YAML 1.1 reads the key `on` as
    true; a file that is only called has no run of its own."""
    return {
        (name, shown): steps
        for name, document in documents.items()
        if set(document[True]) != {"workflow_call"}
        for shown, steps in judges(name, documents)
    }


def refuses_first(steps, name):
    """True when the step of that name, and no other, is the first after the checkout of the scripts, and refuses to go
    on without the jobs it needs: it reads nothing else."""
    checkout, asks, *others = steps
    return (
        (checkout.get("uses", "").partition("@")[0], "name" in checkout) == ("actions/checkout", False)
        and asks == {"name": name, "env": {"NEEDS": "${{ toJSON(needs) }}"}, "run": ADMISSION}
        and not any(step.get("name") == name for step in others)
    )


def of_the_runs(told):
    """What a sweep did for the runs: all it says but its last line, which is for the next sweep."""
    *done, (dealt, last) = told
    assert dealt and last.startswith(LEAVES), last
    return done


def swept(github, now="01:00:09"):
    return of_the_runs(RETRY.sweep(github, REPO, at(now), ALONE))


def seen(job, *notes):
    """What the program makes of one job alone, on which GitHub or a session wrote these notes."""

    def answers(arguments):
        assert arguments[0] == f"repos/{REPO}/check-runs/{job['id']}/annotations?per_page=100", arguments
        return "\n".join(map(json.dumps, notes))

    return RETRY.kind_of(job, JOBS.Notes(answers, REPO, job, None), True)


class AJobNoMachineRan(unittest.TestCase):
    def test_it_starts_again_alone_with_its_dependents(self):
        for run in (run_of(), run_of(event="push"), run_of(event="workflow_dispatch")):
            with self.subTest(event=run["event"]):
                github = GitHub([run], [job_of(), ran(411)])
                self.assertEqual(swept(github), [(True, "run 41: GitHub gave a job no machine: attempt 2 started")])
                self.assertEqual(github.started, ["jobs/410/rerun"])

    def test_two_of_them_start_again_together(self):
        # A second request would be refused: the run is in progress after the first.
        others = [ran(412), ran(413, "skipped"), ran(414, "neutral")]
        github = GitHub([run_of()], [job_of(), job_of(id=411), *others])
        swept(github)
        self.assertEqual(github.started, ["runs/41/rerun-failed-jobs"])

    def test_a_job_that_failed_for_want_of_them_does_not_keep_them_apart(self):
        for jobs, started in (
            ([job_of(), job_of(id=411), merge_of(ASKS)], ["runs/41/rerun-failed-jobs"]),
            ([job_of(), merge_of(ASKS)], ["jobs/410/rerun"]),
        ):
            with self.subTest(started=started):
                github = GitHub([tested()], jobs)
                swept(github)
                self.assertEqual(github.started, started)

    def test_beside_any_other_bad_job_the_one_that_waited_longest_starts_alone(self):
        # The request that starts them together would start the other one too.
        others = {
            "a test that failed": ran(412, "failure", "Run the shard"),
            "a judge that failed at a step of its own": merge_of("Judge the parts"),
            "a judge that failed at a step of its own first": merge_of("Judge the parts", ASKS),
            "a judge that failed at a step of its own too": merge_of(ASKS, "Keep the receipt"),
            "a judge that asks for something else": merge_of("Require a signed contract"),
            "a judge that says no step of its failure": merge_of(),
            "a judge cancelled at that step": merge_of(ASKS, conclusion="cancelled"),
            "a check whose step begins alike": ran(412, "failure", "Require a signed contract"),
            "another job with a step of that name": ran(412, "failure", ASKS),
            "another job that says no step of its failure": ran(412, "failure"),
            "a job of that name in a called workflow": merge_of(ASKS, name="pipeline / merge"),
            "one that ran past its time": ran(412, "timed_out"),
            "one cancelled on its machine": ran(412, "cancelled"),
            "one a person took out of the queue": job_of(id=412, note="The run was canceled by @someone."),
        }
        for what, other in others.items():
            with self.subTest(what):
                self.assert_one_alone(tested(), other)
        # Its title is the one of the Pipeline: what a workflow is called does not say which one it is.
        named = {"path": ".github/workflows/claude-review.yml", "event": "push", "display_title": "Pipeline"}
        for what, other in (("another workflow", run_of()), ("one with the title of this one", run_of(**named))):
            with self.subTest(f"a job of that name in {what}"):
                self.assert_one_alone(other, merge_of(ASKS))
        # What GitHub runs for itself is under a path of its own.
        theirs = "dynamic/agents/pipeline-after-merge.yml"
        self.assertEqual(AWAITED.file_of({"path": theirs}), theirs)

    def assert_one_alone(self, run, other):
        longest = job_of(id=411, name="install", completed_at="2026-12-20T00:40:00Z")
        github = GitHub([run], [job_of(), other, longest])
        self.assertEqual(
            swept(github), [(True, "run 41: GitHub gave a job no machine: attempt 2 started, 1 more after it")]
        )
        self.assertEqual(github.started, ["jobs/411/rerun"])

    def test_each_has_its_turn_from_attempt_to_attempt_and_the_failure_none(self):
        jobs = [
            job_of(id=1, completed_at="2026-12-20T00:40:00Z"),
            ran(2, "failure", "Run the shard"),
            job_of(id=3, name="install"),
        ]
        # The first finds no machine again, so the other one, which has waited longer now, comes next.
        later = [job_of(id=4, completed_at="2026-12-20T00:55:00Z"), ran(5), ran(6)]
        github = Machines(run_of(), jobs, later)
        for _ in range(5):
            swept(github)
        self.assertEqual(github.started, ["jobs/1/rerun", "jobs/1003/rerun", "jobs/2004/rerun"])
        self.assertEqual([job["failed"] for job in github.jobs if job["conclusion"] != "success"], [["Run the shard"]])

    def test_a_job_a_partial_run_only_copied_is_read_on_its_original(self):
        copied = job_of(id=420, runner_id=None, note=None)
        for what, original, started in (
            ("its original", job_of(), ["jobs/420/rerun"]),
            ("its original, without a number of a machine", job_of(runner_id=None), ["jobs/420/rerun"]),
            ("another job", job_of(name="install"), []),
            ("the same job, at another attempt", job_of(completed_at="2026-12-20T00:20:00Z"), []),
            ("an original with a machine", job_of(runner_id=7, steps=2), []),
            ("an original a person cancelled", job_of(note="The run was canceled by @someone."), []),
        ):
            with self.subTest(what):
                again = run_of(run_attempt=2, run_started_at="2026-12-20T00:52:00Z")
                github = GitHub([again], [copied], before=[original])
                swept(github)
                self.assertEqual(github.started, started)
                # Nothing is written on a copy.
                self.assertEqual(github.asked.count("check-runs/420/annotations?per_page=100"), 0)

    def test_on_a_pull_request_it_starts_again_while_that_head_is_open(self):
        for owner in ("fork", "o"):
            run = of_a_pull(head_repository=f"{owner}/r", head_branch="fix/#7 é")
            this = {"head": SHA, "branch": "fix/#7 é", "owner": owner}
            for pulls, started in (
                ([pull(**this)], ["jobs/410/rerun"]),
                ([pull(**this, state="closed")], []),
                ([pull(**{**this, "head": "b" * 40})], []),
                # Another branch on the same commit, and the same name in another fork.
                ([pull(**{**this, "branch": "claude/x"}), pull(**{**this, "owner": "other"})], []),
                ([], []),
            ):
                with self.subTest(owner, pulls=pulls):
                    github = GitHub([run], [job_of()], pulls)
                    self.assertEqual([done for done, _ in swept(github)], [True] * len(started))
                    self.assertEqual(github.started, started)

    def test_a_run_that_is_for_no_pull_request_asks_for_none(self):
        # Main, a tag, a schedule: GitHub answers an error for a pull request of nothing, and the sweep would be red.
        for changed in ({}, {"event": "push", "head_branch": "v0.17.0"}, {"event": "schedule"}):
            with self.subTest(changed):
                github = GitHub([run_of(**changed)], [job_of()])
                self.assertEqual([done for done, _ in swept(github)], [True])
                self.assertEqual(github.started, ["jobs/410/rerun"])
                self.assertEqual([path for path in github.asked if "pulls" in path or "issues" in path], [])

    def test_a_run_that_says_no_commit_is_named_and_stops_no_other(self):
        runs = [of_a_pull(head_sha=None), run_of(id=42)]
        github = GitHub(runs, [job_of(), job_of(id=420, run=42)])
        self.assertEqual(
            swept(github),
            [
                (False, "::error title=Job retry::run 41: a run without its commit"),
                (True, "run 42: GitHub gave a job no machine: attempt 2 started"),
            ],
        )

    def test_a_review_starts_again_while_the_head_it_names_is_open(self):
        # GitHub files the review under the default branch: its own commit says nothing of the pull request.
        head = "b" * 40
        security = {"path": ".github/workflows/claude-security-review.yml"}
        security["display_title"] = f"Claude security review claude/x {head}"
        for run in (review_of(head), review_of(head, **security)):
            for one, started in (
                (pull(head), 1),
                (pull(head, state="closed"), 0),
                (pull(SHA), 0),
                (pull(head, "claude/y"), 0),
                (pull(head, owner="fork"), 0),
            ):
                with self.subTest(run["display_title"], pull=one):
                    github = GitHub([run], [job_of()], [one])
                    swept(github)
                    self.assertEqual(len(github.started), started)
        # One whose files are those of a fork starts for a machine, and never for a word that its jobs write.
        pulls = [pull(head)]
        for job, told in ((job_of(), 1), (silent(), 0)):
            github = GitHub([review_of(head, head_repository="fork/r")], [job], pulls)
            # No wait is announced for the second either.
            self.assertEqual((len(swept(github)), len(github.started)), (told, told))
        # A title that names no commit is that of a run of this repository's own.
        github = GitHub([review_of(display_title="PR Review")], [job_of()])
        swept(github)
        self.assertEqual(github.started, ["jobs/410/rerun"])

    def test_a_run_of_a_fork_that_is_no_pull_request_is_left_alone(self):
        github = GitHub([run_of(event="push", head_repository="fork/r")], [job_of()])
        self.assertEqual(swept(github), [])

    def test_a_job_that_ran_or_that_someone_cancelled_does_not_start_again(self):
        others = {
            "cancelled in the queue by a person": job_of(note="The run was canceled by @someone."),
            "cancelled on its machine": job_of(runner_id=7, steps=2),
            "cancelled before its first step": job_of(runner_id=7),
            "failed": job_of(conclusion="failure", runner_id=7, steps=2),
            "succeeded": job_of(conclusion="success", runner_id=7, steps=2),
        }
        for what, job in others.items():
            with self.subTest(what):
                # Beside one for which the run failed: a run that has none has no list of its jobs yet.
                github = GitHub([run_of()], [job, ran(411, "failure")])
                self.assertEqual(swept(github), [])
                self.assertEqual(github.started, [])


class AJobThatGitHubLost(unittest.TestCase):
    def test_it_starts_again_at_once_the_first_time(self):
        whole = {
            "a machine lost in the middle of a step": lost(),
            "a machine that was shut down": lost(
                note="The runner has received a shutdown signal. This can happen when"
            ),
            "a job that GitHub cut itself": ran(410, "cancelled", note=CUT, steps=0),
            "a machine lost while it asked": lost(410, "Take the input of the review", more=[(None, DOWN)]),
            "the set-up of the job": unserved(410, "Set up job"),
            "a checkout without a name": unserved(410, f"Run {CHECKOUT}"),
            "an artifact handed over": unserved(410, "Hand the answer over"),
            "the image of an action": unserved(410, "Pull ghcr.io/ossf/scorecard-action:v2.6.0"),
            "the end of a checkout": unserved(410, "Post Checkout the default branch's commit of this run"),
            "one that asked, and one that failed for it": unserved(410, "Hand the answer over", "Run the shard"),
        }
        for what, job in whole.items():
            with self.subTest(what):
                github = GitHub([run_of()], [job, ran(411)])
                self.assertEqual(swept(github), [(True, "run 41: GitHub lost a job: attempt 2 started")])
                self.assertEqual(github.started, ["jobs/410/rerun"])

    def test_in_a_run_of_a_fork_no_name_of_a_step_says_that_a_job_was_lost(self):
        # Its author wrote the names, and GitHub asks nobody to agree again when a run starts again.
        run = of_a_pull(head_repository="fork/r")
        pulls = [pull(SHA), pull(SHA, owner="fork")]
        for step in ("Set up job", "Pull ghcr.io/ossf/scorecard-action:v2.6.0", "Hand the answer over"):
            for where, started in ((run, []), (of_a_pull(), ["jobs/410/rerun"])):
                with self.subTest(step, of=where["head_repository"]):
                    github = GitHub([where], [unserved(410, step)], pulls)
                    swept(github)
                    self.assertEqual(github.started, started)
        # What GitHub says of its machine counts there too, beside no step that failed.
        for job, started in ((lost(), ["jobs/410/rerun"]), (lost(410, "Set up job", more=[(None, DOWN)]), [])):
            github = GitHub([run], [job], pulls)
            swept(github)
            self.assertEqual(github.started, started)

    def test_a_failure_of_the_commit_stays_one(self):
        for what, job in {
            "a test that failed": ran(410, "failure", "Run the shard"),
            "a test that failed before an artifact": unserved(410, "Run the shard", "Hand the answer over"),
            "a test that failed on a machine lost after it": lost(410, "Run the shard"),
            "a step whose name holds that of one that asks": unserved(410, "Pull the image", "Set up job"),
            "one that says no step and no loss": ran(410, "failure", note="Process completed with exit code 1."),
            "one that ran past its time on a machine lost": lost(conclusion="timed_out"),
            "one that ran past its time and was cut": ran(410, "timed_out", note=CUT),
        }.items():
            with self.subTest(what):
                github = GitHub([run_of()], [job])
                self.assertEqual((swept(github), github.started), ([], []))

    def test_a_step_that_asked_was_lost_only_when_no_service_answered(self):
        said = [(message, ["jobs/410/rerun"]) for message in SEEN] + [(message, []) for message in REFUSED]
        # Neither the address of GitHub nor the title of a note is a word on the service.
        said += [("https://www.githubstatus.com", []), (None, [])]
        for message, started in said:
            with self.subTest(message):
                github = GitHub([run_of()], [unserved(410, "Set up job", note=message, title="timed out")])
                swept(github)
                self.assertEqual(github.started, started)

    def test_the_lines_of_one_attempt_of_a_step_are_read_together(self):
        """GitHub gives them the last one first. An attempt that came before is read no more (test_ci_job_log.py)."""
        other = "server certificate verification failed. CAfile: none CRLfile: none"
        gone, ended = "The requested URL returned error: 404", "The process '/usr/bin/git' failed with exit code 128"
        for what, messages, started in (
            ("nobody answered, twice", (ended, DOWN, ended, DOWN), ["jobs/410/rerun"]),
            ("nobody answered in the end", (ended, DOWN, ended, gone), ["jobs/410/rerun"]),
            ("refused in the end", (ended, gone, ended, DOWN), []),
            ("another answered first", (ended, DOWN, ended, other), []),
            ("another answered in the end", (ended, other, ended, DOWN), []),
        ):
            with self.subTest(what):
                note, *more = messages
                job = unserved(410, "Set up job", note=note, more=[(None, message) for message in more])
                github = GitHub([run_of()], [job])
                swept(github)
                self.assertEqual(github.started, started)

    def test_each_word_of_a_service_that_did_not_answer_counts_by_itself(self):
        for message in (
            *("Failed to connect to x", "Couldn't connect to x", "Could not resolve host: github.com"),
            *("Recv failure: Connection reset by peer", "Connection refused", "Action 'x' download has timed out."),
            *("Request timeout: /twirp", "early EOF", "the remote end hung up unexpectedly", "read ECONNRESET"),
            *("connect ECONNREFUSED 140.82.121.3:443", "write ECONNABORTED", "connect ETIMEDOUT"),
            *("getaddrinfo ENOTFOUND api.github.com", "getaddrinfo EAI_AGAIN api.github.com"),
            *("The requested URL returned error: 429", "Unexpected HTTP response: 502", "Failed request: (503) No"),
            *("Unexpected status 500", "HTTP 504"),
            *("Empty reply from server", "HTTP/2 stream 1 was not closed cleanly: CANCEL (err 8)"),
            *(
                "OpenSSL SSL_read: SSL_ERROR_SYSCALL, errno 0",
                "GnuTLS recv error (-110): cut",
                "Upload progress stalled.",
            ),
            *("gnutls_handshake() failed: Error in the pull function.", "Connection died, tried 5 times"),
            *("Failure when receiving data from the peer", "The server is busy.\nRequestId:1"),
            *("Ingress is over the account limit.", "Operation could not be completed within the specified time.\nR"),
            *("InternalError: error creating signing certificate", "InternalError: error retrieving identity token"),
            *("InternalError: error creating tlog entry\n", "InternalError: error creating timestamp"),
            *(f"error creating signing certificate - ({status}) x" for status in (429, 500, 503)),
        ):
            with self.subTest(message):
                self.assertIs(ci_github.no_service(message), True)

    def test_it_waits_as_long_as_the_run_lasts_when_the_run_was_started_again_already(self):
        # Created at 00:00 and ended at 01:00: it starts again at 02:00.
        run = run_of(run_attempt=2)
        for now, last, told in (
            ("01:00:09", "00:59:59", ["run 41: GitHub lost a job again: runs again after 2026-12-20T02:00:00Z"]),
            ("01:59:59", "01:30:00", []),
            ("02:00:00", "01:30:00", ["run 41: GitHub lost a job again: attempt 3 started"]),
            ("02:30:00", "02:00:00", []),
        ):
            with self.subTest(now=now):
                github = GitHub([run], [lost()], last=f"2026-12-20T{last}Z")
                self.assertEqual([line for _, line in swept(github, now)], told)
                self.assertEqual(len(github.started), len([line for line in told if "started" in line]))

    def test_one_that_no_machine_ran_comes_first(self):
        github = GitHub([run_of()], [lost(), job_of(id=411)])
        self.assertEqual(swept(github), [(True, "run 41: GitHub gave a job no machine: attempt 2 started")])
        self.assertEqual(github.started, ["jobs/411/rerun"])

    def test_the_steps_that_ask_are_those_of_the_actions_of_github(self):
        asking = JOBS.asking_steps()
        self.assertIn("Checkout the default branch's commit of this run", asking)
        self.assertIn("Hand the answer over", asking)
        self.assertIn(f"Run {CHECKOUT}", asking)
        for name in ("PR Review", "Publish the review", "Run the shard"):
            self.assertNotIn(name, asking)
        # A step that runs a command never bears the name of one that asks: its failure would be taken for a loss.
        for path in WORKFLOWS.glob("*.yml"):
            for job in yaml.safe_load(path.read_text(encoding="utf-8"))["jobs"].values():
                for step in job.get("steps", []):
                    if not step.get("uses", "").startswith("actions/"):
                        self.assertFalse(JOBS.asks(step.get("name", "Run it")), f"{path.name}: {step.get('name')}")


class ASessionThatMayWrite(unittest.TestCase):
    """What it did a second one would do again: a branch, a pull request, a comment."""

    STEP = "Answer the request"

    def of_it(self, job, **changed):
        """That job as the one of claude.yml."""
        return {**job, "name": "claude", **changed}

    def started(self, job, now="02:00:00", issue="open", **changed):
        named = {"path": ".github/workflows/claude.yml", "display_title": "Claude Code for #7"}
        run = run_of(**{**named, "event": "issue_comment", **changed})
        github = GitHub([run], [job], last="2026-12-20T00:59:59Z", issues={"7": issue})
        self.assertEqual({done for done, _ in swept(github, now)} - {True}, set())
        return github.started

    def test_it_starts_again_only_when_it_did_not_begin(self):
        again = ["jobs/410/rerun"]
        refused = {**silent(410, "RATE_LIMIT"), "failed": [self.STEP], "reached": ["Set up job", self.STEP]}
        at_checkout, at_session = ["Set up job", f"Run {CHECKOUT}"], ["Set up job", f"Run {CHECKOUT}", self.STEP]
        for what, job, started in (
            ("no machine", job_of(), again),
            # Its action wrote to the issue before the model refused, and the person may have asked again.
            ("a limit of the model", refused, []),
            ("a checkout without an answer", unserved(410, f"Run {CHECKOUT}"), again),
            ("a machine lost before it", lost(reached=at_checkout), again),
            ("a machine lost in it", lost(reached=at_session), []),
            ("a machine lost, and no step is said", lost(reached=[], steps=0), []),
            ("one that GitHub cut, and no step is said", ran(410, "cancelled", note=CUT, reached=[], steps=0), []),
        ):
            with self.subTest(what):
                self.assertEqual(self.started(self.of_it(job)), started)

    def test_a_request_that_is_closed_is_not_done(self):
        jobs = (job_of(), unserved(410, f"Run {CHECKOUT}"), lost(reached=["Set up job", f"Run {CHECKOUT}"]))
        for job in map(self.of_it, jobs):
            self.assertEqual(self.started(job), ["jobs/410/rerun"])
            self.assertEqual(self.started(job, issue="closed"), [])
            # One whose title does not say for what it is: nobody knows whether that is open.
            for title in ("Claude Code", "fix the bug", "Claude Code for #7 #8"):
                self.assertEqual(self.started(job, display_title=title), [])

    def test_the_title_is_the_one_that_the_workflow_gives(self):
        flow = yaml.safe_load((WORKFLOWS / AWAITED.REQUESTS).read_text(encoding="utf-8"))
        title = flow["run-name"].replace("${{ github.event.issue.number }}", "661")
        self.assertEqual(AWAITED.ASKED.fullmatch(title)[1], "661")
        # The two events that hold an issue, and that GitHub serves with the file of the default branch.
        self.assertEqual(set(flow[True]), {"issue_comment", "issues"})

    def test_another_job_and_another_workflow_have_no_such_session(self):
        lost_in_it = lost(reached=["Set up job", self.STEP])
        for job, run in (
            (self.of_it(lost_in_it, name="unit"), {}),
            (self.of_it(lost_in_it), {"path": ".github/workflows/pipeline.yml", "event": "push"}),
        ):
            self.assertEqual(self.started(job, **run), ["jobs/410/rerun"])

    def test_the_table_names_each_session_with_a_permission_to_write(self):
        found = {}
        for path in WORKFLOWS.glob("*.yml"):
            flow = yaml.safe_load(path.read_text(encoding="utf-8"))
            for identity, job in flow["jobs"].items():
                rights = job.get("permissions", flow.get("permissions"))
                # `write-all` in one word, or one right at a time; the token of an identity writes nothing here.
                writes = rights != {} and (
                    not isinstance(rights, dict)
                    or any(right == "write" for name, right in rights.items() if name != "id-token")
                )
                for step in job.get("steps", []):
                    if writes and step.get("uses", "").startswith("anthropics/"):
                        found[path.name, job.get("name", identity)] = step["name"]
        self.assertEqual(found, RETRY.ACTS)
        self.assertEqual(found[("claude.yml", "claude")], self.STEP)


class ARunThatANewerOneStandsFor(unittest.TestCase):
    """The workflow lets the newer one cancel the older: started again, the older would cancel the newer. What a run is
    of which GitHub does not say for which pull request it is, is in test_ci_newer_run.py."""

    def started(self, older, *others):
        pulls = [pull(SHA), pull(SHA, owner="fork", number=8), pull(SHA, "main", "fork", number=9)]
        github = GitHub([older, *others], [job_of()], pulls)
        self.assertEqual({done for done, _ in swept(github)} - {True}, set())
        return github.started

    def test_the_older_one_is_left_alone(self):
        on_main = {"path": ".github/workflows/codeql.yml", "event": "push", "display_title": "a commit"}
        later = {"id": 42, "conclusion": "success", "created_at": "2026-12-20T00:30:00Z"}
        again = ["jobs/410/rerun"]
        for what, older, newer, started in (
            ("no other run", on_main, None, again),
            ("a push after it", on_main, {}, []),
            ("the weekly run after it", on_main, {"event": "schedule"}, []),
            ("an older one", on_main, {"id": 40}, again),
            ("a push of a tag", on_main, {"head_branch": "v1"}, again),
            ("the main of a fork", on_main, {"event": "pull_request", "head_repository": "fork/r"}, again),
            ("another workflow", on_main, {"path": ".github/workflows/fuzz.yml"}, again),
        ):
            with self.subTest(what):
                others = [] if newer is None else [run_of(**{**on_main, **later, **newer})]
                self.assertEqual(self.started(run_of(**older), *others), started)

    def test_so_is_that_of_a_pull_request_opened_again(self):
        later = {"id": 42, "conclusion": "success", "created_at": "2026-12-20T00:30:00Z"}
        for file, newer, started in (
            # It cancels the older one of a pull request, and nothing on main.
            ("pipeline.yml", {}, []),
            ("pipeline.yml", {"event": "push"}, ["jobs/410/rerun"]),
            ("pipeline.yml", {"head_repository": "fork/r"}, ["jobs/410/rerun"]),
            # Each run of it has its turn.
            ("claude-review-request.yml", {}, ["jobs/410/rerun"]),
        ):
            with self.subTest(file, newer=newer):
                named = {"path": f".github/workflows/{file}", "referenced_workflows": self.calls(7)}
                self.assertEqual(self.started(of_a_pull(**named), of_a_pull(**{**named, **later, **newer})), started)

    @staticmethod
    def calls(number, merge=SHA):
        """What GitHub writes in a run of this pull request, on this merge of it, that calls the proof."""
        path = f"{REPO}/.github/workflows/rattle-proof.yml@{merge}"
        return [{"path": path, "sha": merge, "ref": f"refs/pull/{number}/merge"}]

    def of(self, number, identity, merge=SHA):
        """A Pipeline of this pull request, on this merge of it, or one in which GitHub names none."""
        calls = self.calls(number, merge) if number else []
        path = {"path": ".github/workflows/pipeline.yml", "referenced_workflows": calls}
        return of_a_pull(**path, id=identity, conclusion="failure" if identity == 41 else "success")

    def test_one_that_was_closed_has_no_run_that_is_waited_for(self):
        """The branch has a new pull request at the same head: what becomes of that one says nothing of the run of the
        first. Started again, it would hold the merge of the second, whose commit has its check."""
        for first, second, started in (("closed", "open", []), ("open", "closed", ["jobs/410/rerun"])):
            with self.subTest(first=first):
                pulls = [pull(SHA, state=first), pull(SHA, state=second, number=8)]
                github = GitHub([self.of(7, 41), self.of(8, 42)], [job_of()], pulls)
                swept(github)
                self.assertEqual(github.started, started)
        moved = GitHub([self.of(7, 41)], [job_of()], [pull("5" * 40)])
        swept(moved)
        self.assertEqual(moved.started, [])

    def test_that_of_another_pull_request_of_the_branch_stands_for_none(self):
        """A branch can have one into main and one into a release: the group of pipeline.yml is the number."""

        of, again = self.of, ["jobs/410/rerun"]
        for what, ours, theirs, started in (
            ("the same one", 7, 7, []),
            ("another one", 7, 8, again),
            # GitHub gives no number, and the newer one has ended: it stands for nothing for sure.
            ("one without its number", 7, None, again),
            ("this one without its number", None, 7, again),
        ):
            with self.subTest(what):
                self.assertEqual(self.started(of(ours, 41), of(theirs, 42)), started)
        # One that is opened again after main moved has another merge, and is the same one.
        self.assertEqual(self.started(of(7, 41), of(7, 42, "5" * 40)), [])
        # Of any number of them, one of its own is enough.
        self.assertEqual(self.started(of(7, 41), of(8, 42), of(7, 43), of(8, 44)), [])
        self.assertEqual(self.started(of(7, 41), of(8, 42), of(9, 43), of(7, 40)), again)

    def test_a_workflow_that_cancels_nothing_on_main_runs_for_each_commit(self):
        later = {"id": 42, "conclusion": "success", "created_at": "2026-12-20T00:30:00Z"}
        for file in ("pipeline.yml", "pipeline-after-merge.yml", "rattle-toolchain.yml", "gone.yml"):
            with self.subTest(file):
                path = {"path": f".github/workflows/{file}", "event": "push"}
                self.assertEqual(self.started(run_of(**path), run_of(**{**path, **later})), ["jobs/410/rerun"])

    def test_every_workflow_says_it_in_a_form_that_is_read(self):
        found = {}
        for path in WORKFLOWS.glob("*.yml"):
            text = path.read_text(encoding="utf-8")
            whole = yaml.safe_load(text).get("concurrency") or {}
            says = whole.get("cancel-in-progress", False)
            read = AWAITED.CANCELS.search(text)
            self.assertEqual(read[1] if read else "false", {True: "true", False: "false"}.get(says, says), path.name)
            if says:
                self.assertIn(read[1], AWAITED.CANCELLED, path.name)
                found[path.name] = whole["group"]
        # The group is that of the ref, or of the pull request by its number.
        for name, group in found.items():
            self.assertTrue(re.search(r"github\.ref }}|github\.event\.pull_request\.number", group), name)
        self.assertLessEqual({"codeql.yml", "fuzz.yml", "pipeline.yml"}, set(found))


class AJobThatGotNoAnswer(unittest.TestCase):
    PULLS = [pull()]

    def test_every_part_without_an_answer_starts_again_together_once_the_wait_is_over(self):
        jobs = [silent(1), silent(2, "PROVIDER"), ran(3), ran(4, name="Claude review verdict of the diff from " + SHA)]
        for now, last, told in (
            ("01:00:09", "00:59:59", ["run 41: a job got no answer: runs again after 2026-12-20T02:00:00Z"]),
            ("02:00:09", "01:00:09", ["run 41: a job got no answer: attempt 2 started"]),
        ):
            with self.subTest(now=now):
                github = GitHub([review_of()], jobs, self.PULLS, last=f"2026-12-20T{last}Z")
                self.assertEqual([line for _, line in swept(github, now)], told)
        self.assertEqual(github.started, ["runs/41/rerun-failed-jobs"])

    def test_a_merge_that_github_left_without_an_answer_is_asked_again(self):
        lost_merge = ran(410, "failure", "Resolve protected merge", note="GITHUB", title="No answer")
        # The runner writes beside the word how each step that failed ended.
        lost_merge["more"] = [(None, "Process completed with exit code 1.")]
        github = GitHub([run_of()], [lost_merge], last="2026-12-20T01:30:00Z")
        self.assertEqual(swept(github, "02:00:09"), [(True, "run 41: a job got no answer: attempt 2 started")])
        self.assertEqual(github.started, ["jobs/410/rerun"])

    def test_what_is_written_on_a_job_is_read_once_and_on_its_original_only_when_there_is_one(self):
        """Whether GitHub says why a job ended, and what it says: one answer tells both."""
        for held in (silent(note=None), silent()):
            with self.subTest(held["note"]):
                github = GitHub([review_of()], [held, ran(411)], self.PULLS)
                swept(github)
                notes = [path for path in github.asked if path.startswith("check-runs/")]
                self.assertEqual(notes, ["check-runs/410/annotations?per_page=100"])
                self.assertEqual([path for path in github.asked if "filter=all" in path], [])

    def test_no_other_word_starts_anything(self):
        for word in ("AUTH", "ACCOUNT", "MODEL", "REQUEST", "OUTPUT", "UNCLASSIFIED", "UNAVAILABLE", "rate_limit"):
            with self.subTest(word):
                github = GitHub([review_of()], [silent(word=word)], self.PULLS)
                self.assertEqual((swept(github, "02:00:09"), github.started), ([], []))
        for title, word in (("Another notice", "RATE_LIMIT"), ("No answer", "RATE_LIMIT"), (SESSION, "GITHUB")):
            with self.subTest(title, word=word):
                github = GitHub([review_of()], [silent(word=word, title=title)], self.PULLS)
                self.assertEqual((swept(github), github.started), ([], []))

    def test_a_job_of_a_pull_request_that_writes_the_word_starts_nothing(self):
        pulls = [pull(SHA), pull(SHA, "main")]
        for run in (
            of_a_pull(),
            of_a_pull(head_branch="main"),  # the `main` of a fork, or of this repository
            run_of(event="push", head_branch="v0.17.0"),
        ):
            with self.subTest(event=run["event"], branch=run["head_branch"]):
                github = GitHub([run], [silent()], pulls)
                self.assertEqual((swept(github), github.started), ([], []))

    def test_a_loss_beside_it_starts_first_and_at_once(self):
        github = GitHub([review_of()], [silent(1), lost(2)], self.PULLS)
        self.assertEqual(swept(github), [(True, "run 41: GitHub lost a job: attempt 2 started")])
        self.assertEqual(github.started, ["jobs/2/rerun"])

    def test_the_wait_doubles_and_the_end_is_the_one_of_github(self):
        # Ended 20 days after its creation: twice that is past the 30 days GitHub gives.
        late = review_of(created_at="2026-11-30T01:00:00Z")
        github = GitHub([late], [silent()], self.PULLS)
        said = "run 41: a job got no answer: GitHub runs it again no more, a person starts a new run"
        self.assertEqual((swept(github), github.started), ([(True, said)], []))
        # To the second: 30 days after its creation, GitHub runs it no more.
        for created, closed in (("2026-11-20T01:00:09Z", True), ("2026-11-20T01:00:10Z", False)):
            github = GitHub([run_of(created_at=created)], [job_of()])
            self.assertEqual("no more" in swept(github)[0][1], closed)
        # One that starts at once is within them.
        github = GitHub([late], [job_of()], self.PULLS)
        self.assertEqual(swept(github), [(True, "run 41: GitHub gave a job no machine: attempt 2 started")])


class AJobAsTheApiGivesIt(unittest.TestCase):
    """What `--jq` makes of an answer of GitHub, in jq itself."""

    @staticmethod
    def read(job):
        def answers(arguments):
            command = ["jq", "-c", arguments[arguments.index("--jq") + 1]]
            text = json.dumps({"jobs": [job]})
            return subprocess.run(command, input=text, text=True, capture_output=True, check=True).stdout

        return JOBS.jobs_of(answers, REPO, tested(), "all")

    def test_it_has_the_fields_the_program_reads(self):
        want = {"id": 410, "name": "merge", "run_attempt": 1, "conclusion": "failure", "runner_id": 7}
        want |= {"created_at": "2026-12-20T00:49:50Z", "completed_at": "2026-12-20T00:50:00Z"}
        times = {"started_at": "2026-12-20T00:49:58Z", "completed_at": "2026-12-20T00:50:00Z"}
        steps = [{"name": "Set up job", "conclusion": "success", **times}]
        steps += [{"name": ASKS, "conclusion": "failure", **times}]
        steps += [{"name": "Decide", "status": "completed", "conclusion": "skipped", **times}]
        found = self.read({**want, "steps": steps, "labels": ["ubuntu-latest"], "workflow_name": "a title"})
        ran = [{"conclusion": "success", **times}, {"conclusion": "failure", **times}]
        want |= {"file": "pipeline.yml", "steps": 3, "failed": [ASKS], "reached": ["Set up job", ASKS], "ran": ran}
        self.assertEqual(found, [want])
        unread = JOBS.Notes(lambda _: self.fail("it failed for the others"), REPO, found[0], None)
        self.assertEqual(RETRY.kind_of(found[0], unread, True), "waited")

    def test_the_steps_that_a_lost_machine_had_reached_are_told(self):
        # The run 51539066578 of architect-os.
        began = {"started_at": "2026-12-20T00:49:58Z"}
        steps = [{"name": "Set up job", "status": "completed", "conclusion": "success", **began}]
        steps += [{"name": "Run it", "status": "in_progress", "conclusion": None, **began, "completed_at": None}]
        steps += [{"name": "Send it", "status": "pending", "conclusion": None}]
        found = self.read({"id": 410, "name": "unit", "conclusion": "failure", "runner_id": 7, "steps": steps})
        self.assertEqual((found[0]["failed"], found[0]["reached"]), ([], ["Set up job", "Run it"]))
        self.assertEqual([step["conclusion"] for step in found[0]["ran"]], ["success", None])

    def test_one_that_no_machine_ran_may_have_no_list_of_steps(self):
        # `steps` is optional in the schema of a job.
        job = {"id": 410, "name": "environment", "conclusion": "cancelled", "runner_id": 0, "completed_at": None}
        for answer in (job, {**job, "steps": None}, {**job, "steps": []}):
            with self.subTest(answer):
                found = self.read(answer)
                self.assertEqual([(one["steps"], one["failed"], one["reached"]) for one in found], [(0, [], [])])
                kind = seen(found[0], {"title": None, "message": NOTE})
                self.assertEqual(kind, "queued")


class ACallOfGh(unittest.TestCase):
    def test_it_gives_what_gh_writes_whatever_its_bytes_and_a_failure_raises(self):
        with tempfile.TemporaryDirectory() as folder, mock.patch.dict(os.environ, {"PATH": folder, "LC_ALL": "C"}):
            for code, expected in ((0, "api repos/o/r é\ufffd"), (1, None)):
                gh = Path(folder, "gh")
                lines = ["import sys", "sys.stdout.buffer.write((' '.join(sys.argv[1:]) + ' é').encode() + b'\\xff')"]
                gh.write_text("\n".join([f"#!{sys.executable}", *lines, f"sys.exit({code})", ""]), encoding="utf-8")
                gh.chmod(0o755)
                if expected is None:
                    self.assertRaises(subprocess.CalledProcessError, RETRY.gh_api, ["repos/o/r"])
                else:
                    self.assertEqual(RETRY.gh_api(["repos/o/r"]), expected)


class ARunAsTheApiGivesIt(unittest.TestCase):
    RUN = run_of(id=41, run_attempt=2)

    @staticmethod
    def read(answer, ask):
        """What `ask` makes of this answer of GitHub, with the filter it gives to `gh`, in jq itself."""

        def answers(arguments):
            assert arguments[-2] == "--jq", arguments
            command = ["jq", "-c", arguments[-1]]
            return subprocess.run(command, input=json.dumps(answer), text=True, capture_output=True, check=True).stdout

        return ask(answers)

    def test_a_run_has_the_fields_the_program_reads(self):
        given = {**self.RUN, "head_repository": {"full_name": REPO, "private": False}, "actor": {"login": "someone"}}
        answer = {"total_count": 1, "workflow_runs": [given]}
        found = self.read(answer, lambda gh: ENDED.failed_runs(gh, REPO, at("00:00:00"), at("02:00:00")))
        self.assertEqual(found, [self.RUN])

    def test_one_without_its_number_is_an_error(self):
        """Nothing can be asked about it, nor started again."""
        since, until = at("00:00:00"), at("02:00:00")
        for lacks in ("id", "run_attempt"):
            for value in (None, "41"):
                with self.subTest(lacks, value=value):
                    given = {**self.RUN, "head_repository": {"full_name": REPO}, lacks: value}
                    answer = {"total_count": 1, "workflow_runs": [given]}
                    with self.assertRaisesRegex(AWAITED.reviews.RunsError, "^a run without its number$"):
                        self.read(answer, lambda gh: ENDED.failed_runs(gh, REPO, since, until))
        with self.assertRaisesRegex(AWAITED.reviews.RunsError, "^a job without its number$"):
            self.read({"jobs": [{**job_of(id=None), "steps": []}]}, lambda gh: JOBS.jobs_of(gh, REPO, self.RUN, "all"))
        with self.assertRaisesRegex(AWAITED.reviews.RunsError, "^not a date$"):
            ENDED.moment(None)

    def test_every_page_of_its_jobs_is_asked(self):
        for attempts in ("latest", "all"):
            gh = mock.Mock(return_value="")
            self.assertEqual(JOBS.jobs_of(gh, REPO, self.RUN, attempts), [])
            [(asked,)] = [call.args for call in gh.mock_calls]
            listing = f"repos/o/r/actions/runs/41/jobs?filter={attempts}&per_page=100"
            self.assertEqual(asked[:-1], [listing, "--paginate", "--jq"])

    def test_an_annotation_has_what_it_says_and_its_place(self):
        want = {"title": SESSION, "message": "RATE_LIMIT", "path": ".github", "start_line": 12}
        want["annotation_level"] = "failure"
        found = self.read([{**want, "end_line": 12}], lambda gh: ENDED.notes_of(gh, REPO, {"id": 410}))
        self.assertEqual(found, [want])


class ASweep(unittest.TestCase):
    def test_a_run_the_last_sweep_saw_is_not_read_again(self):
        # GitHub gives its times to the second: a run that ended in that one second may be new to this sweep.
        for last, looked in (("01:17:00", 0), ("01:00:01", 0), ("01:00:00", 1), ("00:59:59", 1)):
            with self.subTest(last=last):
                github = GitHub([run_of()], [job_of()], last=f"2026-12-20T{last}Z")
                self.assertEqual(len(swept(github, "01:47:00")), looked)
                self.assertEqual(len([path for path in github.asked if "/jobs?" in path]), looked)

    def test_a_run_is_read_when_it_ended_and_when_its_wait_ends_and_never_between(self):
        # Created at 00:00 and ended at 01:00, so a wait would end at 02:00: that second is of the sweep it ends in.
        for last, now, looked in (
            ("01:00:01", "01:59:59", 0),
            ("01:00:01", "02:00:00", 1),
            ("01:59:59", "02:00:01", 1),
            ("02:00:00", "02:17:00", 0),
        ):
            with self.subTest(last=last, now=now):
                github = GitHub([run_of()], [ran(410, "failure", "Run the shard")], last=f"2026-12-20T{last}Z")
                self.assertEqual(swept(github, now), [])
                self.assertEqual(len([path for path in github.asked if "/jobs?" in path]), looked)

    def test_a_run_started_again_in_the_second_two_sweeps_share_is_not_started_twice(self):
        github = Machines(run_of(), [job_of()], [ran(411)])
        github.last = "2026-12-20T01:00:00Z"
        self.assertEqual([len(swept(github)) for _ in range(2)], [1, 0])

    def test_a_run_of_this_workflow_that_a_pull_request_made_is_no_sweep(self):
        # Its author chose when it began and what it wrote. No more is a run of this repository that did not sweep, or
        # that has not ended. A filter that GitHub drops lets no other one in.
        begun = {"id": SWEEP + 1, "created_at": "2026-12-20T01:30:00Z", "head_branch": "main", "head_repository": REPO}
        begun |= {"conclusion": "success"}
        others = (
            {"event": "pull_request", "head_repository": "someone/fork"},
            {"event": "pull_request"},
            {"event": "schedule", "head_repository": "someone/fork"},
            {"event": "schedule", "head_branch": "claude/x"},
            {"event": "workflow_run", "head_repository": None},
            {"event": "push"},
            {"event": "schedule", "conclusion": "skipped"},
            {"event": "workflow_run", "conclusion": None},
        )
        for made, dropped in itertools.product(others, ((), ("event",), ("branch",), ("status",))):
            with self.subTest(made=made, dropped=dropped):
                github = GitHub([run_of()], [job_of()])
                github.forged, github.drops = [{**begun, **made}], dropped
                swept(github, "01:47:00")
                self.assertEqual(github.started, ["jobs/410/rerun"])

    def test_the_last_sweep_is_the_newest_of_its_two_events(self):
        for event in ("schedule", "workflow_run"):
            with self.subTest(event=event):
                github = GitHub([run_of()], [job_of()], last="2026-12-19T00:00:00Z")
                newer = {"id": SWEEP + 1, "created_at": "2026-12-20T01:30:00Z", "event": event}
                newer |= {"conclusion": "success"}
                github.forged = [{**newer, "head_branch": "main", "head_repository": REPO}]
                self.assertEqual(swept(github, "01:47:00"), [])
                self.assertEqual(github.started, [])

    def test_the_events_of_a_sweep_are_those_of_its_file(self):
        document = yaml.safe_load((ROOT / ".github/workflows/job-retry.yml").read_text(encoding="utf-8"))
        self.assertEqual(sorted(document[True]), sorted(ENDED.OWN_EVENTS))

    def test_the_first_sweep_reads_the_whole_period(self):
        github = GitHub([run_of(created_at="2026-11-25T00:00:00Z")], [job_of()], last=None)
        swept(github)
        self.assertEqual(github.started, ["jobs/410/rerun"])

    def test_the_end_is_the_one_of_github_and_is_said(self):
        for attempt, started in ((50, ["jobs/410/rerun"]), (51, [])):
            with self.subTest(attempt=attempt):
                github = GitHub([run_of(run_attempt=attempt)], [job_of()])
                told = swept(github)
                self.assertEqual(github.started, started)
                self.assertEqual("a person starts a new run" in told[0][1], not started)

    def test_thousands_of_other_failures_cost_no_call_each(self):
        others = [
            run_of(id=number, created_at=f"2026-12-{day:02}T00:00:00Z", updated_at=f"2026-12-{day:02}T00:10:00Z")
            for day in range(1, 20)
            for number in range(day * 1000, day * 1000 + 263)
        ]
        github = GitHub([*others, run_of()], [job_of()])
        swept(github)
        self.assertEqual(github.started, ["jobs/410/rerun"])
        self.assertLess(len(github.asked), 60)

    def test_a_name_that_holds_what_python_takes_for_the_end_of_a_line_stops_nothing(self):
        # Anyone names the branch of a pull request, and the steps of its jobs.
        for end in ("\u2028", "\u2029", "\u0085", "\u001c"):
            with self.subTest(ascii(end)):
                name = f"a{end}b"
                named = run_of(id=1, head_branch=name, display_title=name)
                failed = {**ran(10, "failure", name), "run_id": 1, "name": name}
                github = GitHub([named, run_of()], [failed, job_of()])
                swept(github)
                self.assertEqual(github.started, ["jobs/410/rerun"])

    def test_a_run_github_refuses_holds_back_no_other_and_the_sweep_fails(self):
        runs = [run_of(id=number) for number in range(1, 1001)]
        jobs = [job_of(id=number * 10, run=number) for number in range(1, 1001)]
        github = GitHub(runs, jobs, refused={"actions/jobs/10/rerun"})
        told = swept(github)
        self.assertEqual(len(github.started), 999)
        self.assertEqual(
            [line for done, line in told if not done], ["::error title=Job retry::run 1: CalledProcessError"]
        )

    def test_what_somebody_waits_for_is_asked_with_the_whole_command(self):
        """`gh` gives the first page of a list alone without --paginate, and more than is read without the filter."""
        number = {"path": f"{REPO}/.github/workflows/rattle-proof.yml@{SHA}", "sha": SHA, "ref": "refs/pull/7/merge"}
        a_request = run_of(
            path=".github/workflows/claude.yml", event="issue_comment", display_title="Claude Code for #7"
        )
        for run, asked, answer in (
            (
                of_a_pull(),
                [
                    "repos/o/r/pulls?state=open&head=o:claude%2Fx&per_page=100",
                    "--paginate",
                    "--jq",
                    ".[] | {head: .head.sha}",
                ],
                {"head": SHA},
            ),
            (
                of_a_pull(referenced_workflows=[number]),
                ["repos/o/r/pulls/7", "--jq", "{state, head: .head.sha}"],
                {"state": "open", "head": SHA},
            ),
            (a_request, ["repos/o/r/issues/7", "--jq", "{state}"], {"state": "open"}),
        ):
            for given, awaited in ((answer, True), ({}, False)):
                with self.subTest(asked[0], awaited=awaited):
                    gh = mock.Mock(return_value=json.dumps(given))
                    is_open = AWAITED.subject_of(gh, REPO, run)
                    self.assertEqual((is_open(), gh.mock_calls), (awaited, [mock.call(asked)]))
        since = "branch=claude%2Fx&created=%3E%3D2026-12-20T00:00:00Z&per_page=100"
        listing = f"repos/o/r/actions/workflows/pipeline.yml/runs?{since}"
        gives = "{id, event, status, head_repository: .head_repository.full_name, referenced_workflows}"
        gh = mock.Mock(return_value="")
        self.assertEqual(AWAITED.newer_runs(gh, REPO, of_a_pull(path=".github/workflows/pipeline.yml")), {})
        self.assertEqual(gh.mock_calls, [mock.call([listing, "--paginate", "--jq", f".workflow_runs[] | {gives}"])])

    def test_a_pull_request_without_its_head_is_said(self):
        for head in (None, SHA[:39], "main/../../x"):
            with self.subTest(head), self.assertRaisesRegex(AWAITED.reviews.RunsError, "^a run without its commit$"):
                AWAITED.interest_in(self.fail, REPO, of_a_pull(head_sha=head))

    def test_a_shape_github_does_not_document_is_an_error_of_that_run(self):
        """The words of a RunsError are the program's own, and the log has them. Those of any other can be GitHub's, and
        a line of a log can be a command: its kind is all that is said."""
        commitless = "a run without its commit"
        whole = of_a_pull(id=42)
        named = job_of(id=420, run=42)
        nameless = {name: value for name, value in named.items() if name != "name"}
        for what, broken, job, kind in (
            ("a head that is no commit", {**whole, "head_sha": "main/../../x"}, named, commitless),
            ("a head cut short", {**whole, "head_sha": SHA[:39]}, named, commitless),
            ("no head", {**whole, "head_sha": None}, named, commitless),
            ("no date", {**whole, "updated_at": None}, named, "not a date"),
            ("a date in words", {**whole, "updated_at": "yesterday"}, named, "ValueError"),
            ("a job without a name", whole, nameless, "KeyError"),
        ):
            with self.subTest(what):
                jobs = [job, job_of()]
                github = GitHub([broken, run_of()], jobs, [pull(broken["head_sha"])])
                told = swept(github)
                self.assertEqual(github.started, ["jobs/410/rerun"])
                error = (False, f"::error title=Job retry::run 42: {kind}")
                self.assertEqual([one for one in told if not one[0]], [error])


# The jobs that run though one they need did not succeed and go on with work of their own: a failure there is theirs.
OWN_WORK = {
    # Without the sessions it runs only when the input refused the pull request: then there is nothing for them to read.
    ("claude-review.yml", "Claude review verdict of the diff from ${{ needs.input.outputs.base }}"),
    # Runs when the review left findings to post, whatever its end. Without a machine there is none: this is skipped.
    ("claude-security-review.yml", "Publish the security review"),
    # Started by a person it publishes the entry of a release that exists; the jobs that build one are skipped then.
    ("release.yml", "Publish server.json to the MCP Registry"),
    # Runs only once `admission` succeeded, which asks for every other job.
    ("pipeline.yml", "tag"),
    ("pipeline-after-merge.yml", "pipeline / tag"),
}


class TheWorkflow(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        files = WORKFLOWS.glob("*.yml")
        cls.documents = {path.name: yaml.safe_load(path.read_text(encoding="utf-8")) for path in files}

    def setUp(self):
        self.workflow = self.documents["job-retry.yml"]
        # YAML 1.1 reads the key `on` as true.
        self.events = self.workflow[True]

    def test_it_listens_to_every_other_workflow_that_has_runs_of_its_own(self):
        own = {doc["name"] for doc in self.documents.values() if set(doc[True]) != {"workflow_call"}}
        listed = self.events["workflow_run"]["workflows"]
        self.assertEqual(listed, sorted(own - {self.workflow["name"]}))
        self.assertEqual(self.events["workflow_run"]["types"], ["completed"])

    def test_every_session_of_the_model_says_why_it_failed(self):
        action, said = "anthropics/claude-code-action@", "Say why the session failed"
        ends = {
            "claude.yml": '/usr/bin/base64 --decode <<< "$PROGRAM" | /usr/bin/python3 -I -',
            "claude-review.yml": "python3 -I scripts/ci_start.py scripts/ci_session_failure.py",
            "claude-security-review.yml": "python3 -I scripts/ci_start.py scripts/ci_session_failure.py",
        }
        found = {}
        for file, document in self.documents.items():
            for job in document["jobs"].values():
                steps = job.get("steps", [])
                for step, after in zip(steps, [*steps[1:], {}]):
                    if step.get("uses", "").startswith(action):
                        failed = f"failure() && steps.{step['id']}.outcome == 'failure'"
                        self.assertEqual((after.get("name"), after.get("if")), (said, failed))
                        found[file] = after["run"]
        self.assertEqual(found, ends)

    def test_a_job_that_waits_for_others_whatever_became_of_them_asks_for_them_first(self):
        found = that_go_on(self.documents)
        self.assertEqual(set(found), set(RETRY.AGGREGATES) | OWN_WORK)
        for where, name in RETRY.AGGREGATES.items():
            with self.subTest(where):
                steps = found[where]
                self.assertTrue(refuses_first(steps, name))
                checkout, first, *others = steps
                for copied in (
                    [checkout, {**first, "name": "Judge"}, *others],
                    [checkout, {"name": "Build"}, first, *others],
                    [{"name": "Build", "run": "cargo build"}, first, *others],
                    [checkout, {**first, "env": {"HEAD": "${{ github.sha }}"}}, *others],
                    [checkout, {**first, "run": "cargo test"}, *others],
                    [checkout, first, {"name": name, "run": "cargo test"}],
                ):
                    self.assertFalse(refuses_first(copied, name))

    def test_one_more_such_job_or_one_renamed_is_not_in_the_table(self):
        late = {"needs": ["unit", "e2e"], "if": "always()", "steps": []}
        half = {**late, "if": "!cancelled() && needs.unit.result == 'success'"}
        whole = {**late, "if": f"{half['if']} && needs.e2e.result == 'success'"}
        added = {("pipeline.yml", "late")}
        called = {
            ("pipeline.yml", "proof / late"),
            ("pipeline-after-merge.yml", "pipeline / proof / late"),
            ("rattle-record.yml", "proof / late"),
        }
        for what, file, change, differs in (
            ("one more", "pipeline.yml", {"late": late}, added),
            ("one that asks for the success of one of two", "pipeline.yml", {"late": half}, added),
            ("one that asks for the success of both", "pipeline.yml", {"late": whole}, set()),
            ("one that runs when they succeed", "pipeline.yml", {"late": {"needs": "unit", "steps": []}}, set()),
            ("one in a called file, once for each way to it", "rattle-proof.yml", {"late": late}, called),
        ):
            with self.subTest(what):
                documents = copy.deepcopy(self.documents)
                documents[file]["jobs"].update(change)
                self.assertEqual(set(that_go_on(documents)) - set(that_go_on(self.documents)), differs)
        documents = copy.deepcopy(self.documents)
        documents["pipeline.yml"]["jobs"]["merge"]["name"] = "the judge"
        changed = {("pipeline.yml", "merge"), ("pipeline.yml", "the judge")}
        self.assertEqual(set(that_go_on(documents)) ^ set(that_go_on(self.documents)), changed)

    def test_it_runs_the_default_branch_alone_with_the_permissions_it_needs(self):
        self.assertEqual(set(self.events), {"workflow_run", "schedule"})
        self.assertEqual(self.workflow["permissions"], {})
        job = self.workflow["jobs"]["retry"]
        # Of the job, not of the file: a run that skips the job takes no place. Each sweep that waits has its turn:
        # cancelled by a newer one, it would leave the run whose end started it to the lists.
        self.assertNotIn("concurrency", self.workflow)
        self.assertEqual(job["concurrency"], {"group": "job-retry", "queue": "max"})
        self.assertEqual(
            job["permissions"],
            {"contents": "read", "actions": "write", "checks": "read", "pull-requests": "read"},
        )
        self.assertEqual(job["steps"][0]["with"]["ref"], "${{ github.sha }}")
        self.assertNotIn("secrets.", (WORKFLOWS / "job-retry.yml").read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()
