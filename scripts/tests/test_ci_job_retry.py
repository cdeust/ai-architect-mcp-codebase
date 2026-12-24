"""A job GitHub had no machine for is run again, against a GitHub in memory (scripts/ci_job_retry.py, ADR-0061)."""

import copy
import json
import re
import subprocess
import sys
import unittest
from datetime import datetime
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[2]
WORKFLOWS = ROOT / ".github" / "workflows"
sys.path.insert(0, str(ROOT / "scripts"))
import ci_job_retry as RETRY  # noqa: E402, N812

REPO = "o/r"
SHA = "a" * 40
NOTE = "The job was not acquired by Runner of type hosted even after multiple attempts"


def at(time):
    return datetime.fromisoformat(f"2026-12-20T{time}+00:00")


def run_of(**changed):
    run = {
        "id": 41,
        "event": "workflow_run",
        "conclusion": "failure",
        "run_attempt": 1,
        "created_at": "2026-12-20T00:00:00Z",
        "updated_at": "2026-12-20T01:00:00Z",
        "head_sha": SHA,
        "head_repository": REPO,
    }
    return {**run, **changed}


def job_of(**changed):
    job = {"id": 410, "workflow_name": "Pipeline", "name": "environment", "conclusion": "cancelled"}
    job |= {"runner_id": 0, "steps": 0, "completed_at": "2026-12-20T00:50:00Z", "failed": [], "note": NOTE}
    return {**job, **changed}


def ran(identity, conclusion="success", *failed, **changed):
    """A job a machine ran, which failed at the steps of `failed`."""
    job = {"id": identity, "name": "unit", "conclusion": conclusion, "runner_id": 7, "steps": 3, "failed": list(failed)}
    return job_of(**{**job, **changed})


ASKS = "Require the test jobs of this run"
ADMISSION = "python3 -I scripts/ci_start.py scripts/ci_admission.py"


def merge_of(*failed, conclusion="failure", **changed):
    """The job that waits for the test jobs, which failed at the steps of `failed`."""
    return ran(412, conclusion, *failed, **{"name": "merge", **changed})


class GitHub:
    """Answers what `gh api` would; `asked` keeps the calls, `started` what was asked to run again. `before` holds the
    jobs of the earlier attempts, which the list of every attempt gives too."""

    def __init__(self, runs, jobs, pulls=(), last="2026-12-20T00:59:59Z", refused=(), before=()):
        self.runs, self.jobs, self.pulls, self.last = runs, jobs, pulls, last
        self.refused, self.before, self.asked, self.started = refused, list(before), [], []

    def __call__(self, arguments):
        path = arguments[0].removeprefix(f"repos/{REPO}/")
        self.asked.append(path)
        if "POST" in arguments:
            if path in self.refused:
                raise subprocess.CalledProcessError(1, "gh")
            self.started.append(path.removeprefix("actions/"))
            return ""
        return "\n".join(json.dumps(row) for row in self.answer(path))

    def answer(self, path):
        if path.startswith("actions/workflows/job-retry.yml/runs"):
            return [{"created_at": self.last}] if self.last else []
        if path.startswith("actions/runs?"):
            since, until = re.search(r"created=([^.]+)\.\.([^&]+)", path).groups()
            found = [run for run in self.runs if since <= run["created_at"] <= until]
            return [len(found)] if "per_page=1&" in path + "&" else found
        if path.startswith("commits/"):
            return list(self.pulls)
        if path.startswith("check-runs/"):
            job = next(job for job in [*self.before, *self.jobs] if str(job["id"]) == path.split("/")[1])
            return [{"message": job["note"]}] if job["note"] else []
        number = int(path.split("/")[2])
        held = {"latest": [], "all": self.before}[re.search(r"filter=(\w+)", path)[1]]
        return [job for job in [*held, *self.jobs] if job.get("run", 41) == number]


class Machines(GitHub):
    """A GitHub that starts the job it is asked for: the next attempt holds that job as `later` says it ends, and a copy
    of each other one, with another id and without its annotations."""

    def __init__(self, run, jobs, later):
        super().__init__([run], jobs)
        self.later = later

    def __call__(self, arguments):
        answer = super().__call__(arguments)
        if "POST" in arguments:
            run, identity = self.runs[0], int(arguments[0].split("/")[-2])
            self.before += self.jobs
            turn = 1000 * run["run_attempt"]
            self.jobs = [
                self.later.pop(0) if job["id"] == identity else {**job, "id": turn + job["id"], "note": None}
                for job in self.jobs
            ]
            run["run_attempt"] += 1
            bad = any(job["conclusion"] != "success" for job in self.jobs)
            run["conclusion"] = "failure" if bad else "success"
        return answer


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
    """The jobs of that kind in every run, by workflow and by name, each with its steps. YAML 1.1 reads the key `on` as
    true; a file that is only called has no run of its own."""
    return {
        (document["name"], shown): steps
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


def swept(github, now="01:00:09"):
    return list(RETRY.sweep(github, REPO, at(now)))


class AJobNoMachineRan(unittest.TestCase):
    def test_it_starts_again_alone_with_its_dependents(self):
        for run in (run_of(), run_of(event="push"), run_of(event="workflow_dispatch")):
            with self.subTest(event=run["event"]):
                github = GitHub([run], [job_of(), ran(411)])
                self.assertEqual(
                    swept(github), [(True, "run 41: attempt 2 started, GitHub gave a job no machine")]
                )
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
                github = GitHub([run_of()], jobs)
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
            "a job of that name in another workflow": merge_of(ASKS, workflow_name="Pipeline after merge"),
            "a job of that name in a called workflow": merge_of(ASKS, name="pipeline / merge"),
            "one that ran past its time": ran(412, "timed_out"),
            "one cancelled on its machine": ran(412, "cancelled"),
            "one a person took out of the queue": job_of(id=412, note="The run was canceled by @someone."),
        }
        for what, other in others.items():
            with self.subTest(what):
                longest = job_of(id=411, name="install", completed_at="2026-12-20T00:40:00Z")
                github = GitHub([run_of()], [job_of(), other, longest])
                self.assertEqual(
                    swept(github),
                    [(True, "run 41: attempt 2 started, GitHub gave a job no machine, 1 more after it")],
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
        copied = job_of(id=420, note=None)
        for what, original, started in (
            ("its original", job_of(), ["jobs/420/rerun"]),
            ("another job", job_of(name="install"), []),
            ("the same job, at another attempt", job_of(completed_at="2026-12-20T00:20:00Z"), []),
            ("an original with a machine", job_of(runner_id=7, steps=2), []),
            ("an original a person cancelled", job_of(note="The run was canceled by @someone."), []),
        ):
            with self.subTest(what):
                github = GitHub([run_of(run_attempt=2)], [copied], before=[original])
                swept(github)
                self.assertEqual(github.started, started)

    def test_on_a_pull_request_it_starts_again_while_that_head_is_open(self):
        run = run_of(event="pull_request", head_repository="fork/r")
        cases = [
            ([{"state": "open", "head": SHA}], ["jobs/410/rerun"]),
            ([{"state": "closed", "head": SHA}], []),
            ([{"state": "open", "head": "b" * 40}], []),
            ([], []),
        ]
        for pulls, started in cases:
            with self.subTest(pulls=pulls):
                github = GitHub([run], [job_of()], pulls)
                swept(github)
                self.assertEqual(github.started, started)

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
                github = GitHub([run_of()], [job])
                self.assertEqual(swept(github), [])
                self.assertEqual(github.started, [])


class AJobAsTheApiGivesIt(unittest.TestCase):
    """What `--jq` makes of an answer of GitHub, in jq itself."""

    @staticmethod
    def read(job):
        def answers(arguments):
            command = ["jq", "-c", arguments[arguments.index("--jq") + 1]]
            text = json.dumps({"jobs": [job]})
            return subprocess.run(command, input=text, text=True, capture_output=True, check=True).stdout

        return RETRY.jobs_of(answers, REPO, run_of(), "all")

    def test_it_has_the_fields_the_program_reads(self):
        want = {"id": 410, "workflow_name": "Pipeline", "name": "merge", "conclusion": "failure", "runner_id": 7}
        want["completed_at"] = "2026-12-20T00:50:00Z"
        steps = [{"name": "Set up job", "conclusion": "success"}, {"name": ASKS, "conclusion": "failure"}]
        found = self.read({**want, "steps": steps, "labels": ["ubuntu-latest"]})
        self.assertEqual(found, [{**want, "steps": 2, "failed": [ASKS]}])
        self.assertEqual(RETRY.kind_of(found[0], lambda: self.fail("it ran on a machine")), "waited")

    def test_one_that_no_machine_ran_may_have_no_list_of_steps(self):
        # `steps` is optional in the schema of a job.
        job = {"id": 410, "name": "environment", "conclusion": "cancelled", "runner_id": 0, "completed_at": None}
        for answer in (job, {**job, "steps": None}, {**job, "steps": []}):
            with self.subTest(answer):
                found = self.read(answer)
                self.assertEqual([(one["steps"], one["failed"]) for one in found], [(0, [])])
                self.assertEqual(RETRY.kind_of({**found[0], "workflow_name": "Pipeline"}, lambda: True), "stopped")


class ASweep(unittest.TestCase):
    def test_a_run_the_last_sweep_saw_is_not_read_again(self):
        # GitHub gives its times to the second: a run that ended in that one second may be new to this sweep.
        for last, looked in (("01:17:00", 0), ("01:00:01", 0), ("01:00:00", 1), ("00:59:59", 1)):
            with self.subTest(last=last):
                github = GitHub([run_of()], [job_of()], last=f"2026-12-20T{last}Z")
                self.assertEqual(len(swept(github, "02:17:00")), looked)
                self.assertEqual(len([path for path in github.asked if "/jobs?" in path]), looked)

    def test_a_run_started_again_in_the_second_two_sweeps_share_is_not_started_twice(self):
        github = Machines(run_of(), [job_of()], [ran(411)])
        github.last = "2026-12-20T01:00:00Z"
        self.assertEqual([len(swept(github)) for _ in range(2)], [1, 0])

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
        self.assertLess(len(github.asked), 40)

    def test_a_run_github_refuses_holds_back_no_other_and_the_sweep_fails(self):
        runs = [run_of(id=number) for number in range(1, 1001)]
        jobs = [job_of(id=number * 10, run=number) for number in range(1, 1001)]
        github = GitHub(runs, jobs, refused={"actions/jobs/10/rerun"})
        told = swept(github)
        self.assertEqual(len(github.started), 999)
        self.assertEqual(
            [line for done, line in told if not done], ["::error title=Job retry::run 1: CalledProcessError"]
        )

    def test_a_shape_github_does_not_document_is_an_error_of_that_run(self):
        whole = run_of(id=42, event="pull_request")
        named = job_of(id=420, run=42)
        nameless = {name: value for name, value in named.items() if name != "name"}
        for what, broken, job, kind in (
            ("a head that is no commit", {**whole, "head_sha": "main/../../x"}, named, "ProtocolError"),
            ("a head cut short", {**whole, "head_sha": SHA[:39]}, named, "ProtocolError"),
            ("no head", {**whole, "head_sha": None}, named, "ProtocolError"),
            ("no date", {**whole, "updated_at": None}, named, "ProtocolError"),
            ("a date in words", {**whole, "updated_at": "yesterday"}, named, "ValueError"),
            ("a job without a name", whole, nameless, "KeyError"),
        ):
            with self.subTest(what):
                jobs = [job, job_of()]
                github = GitHub([broken, run_of()], jobs, [{"state": "open", "head": broken["head_sha"]}])
                told = swept(github)
                self.assertEqual(github.started, ["jobs/410/rerun"])
                error = (False, f"::error title=Job retry::run 42: {kind}")
                self.assertEqual([one for one in told if not one[0]], [error])


# The jobs that run though one they need did not succeed and go on with work of their own: a failure there is theirs.
OWN_WORK = {
    # Without the sessions it runs only when the input refused the pull request: then there is nothing for them to read.
    ("PR Review", "Claude review verdict of the diff from ${{ needs.input.outputs.base }}"),
    # Runs when the review left findings to post, whatever its end. Without a machine there is none: this is skipped.
    ("Claude security review", "Publish the security review"),
    # Started by a person it publishes the entry of a release that exists; the jobs that build one are skipped then.
    ("Release binaries", "Publish server.json to the MCP Registry"),
    # Runs only once `admission` succeeded, which asks for every other job.
    ("Pipeline", "tag"),
    ("Pipeline after merge", "pipeline / tag"),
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

    def test_it_listens_to_every_workflow_that_asks_for_a_macos_or_windows_machine(self):
        texts = {path.name: path.read_text(encoding="utf-8") for path in WORKFLOWS.glob("*.yml")}
        code = {name: re.sub(r"(?m)(^|\s)#.*$", "", text) for name, text in texts.items()}
        # The Pipeline takes the systems of two jobs from scripts/ci_platforms.py.
        asks = {name for name, text in code.items() if re.search(r"\b(macos|windows)-|outputs\.platforms\b", text)}
        # The events of a called workflow are those of its caller.
        calls = {called: f"uses: ./.github/workflows/{called}" for called in asks}
        asks |= {name for name, text in code.items() for call in calls.values() if call in text}
        read = [yaml.safe_load(texts[name]) for name in asks]
        names = {workflow["name"] for workflow in read if "workflow_call" not in workflow[True]}
        self.assertEqual(set(self.events["workflow_run"]["workflows"]), names)
        self.assertEqual(self.events["workflow_run"]["types"], ["completed"])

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
        added = {("Pipeline", "late")}
        called = {
            ("Pipeline", "proof / late"),
            ("Pipeline after merge", "pipeline / proof / late"),
            ("Rattle record", "proof / late"),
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
        changed = {("Pipeline", "merge"), ("Pipeline", "the judge")}
        self.assertEqual(set(that_go_on(documents)) ^ set(that_go_on(self.documents)), changed)

    def test_it_runs_the_default_branch_alone_with_the_permissions_it_needs(self):
        self.assertEqual(set(self.events), {"workflow_run", "schedule"})
        self.assertEqual(self.workflow["permissions"], {})
        job = self.workflow["jobs"]["retry"]
        # Of the job, not of the file: a run that skips the job would push out a sweep that waits.
        self.assertNotIn("concurrency", self.workflow)
        self.assertEqual(job["concurrency"], {"group": "job-retry"})
        self.assertEqual(
            job["permissions"],
            {"contents": "read", "actions": "write", "checks": "read", "pull-requests": "read"},
        )
        self.assertEqual(job["steps"][0]["with"]["ref"], "${{ github.sha }}")
        self.assertNotIn("secrets.", (WORKFLOWS / "job-retry.yml").read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()
