"""A silence counts for the step that failed alone, by what the log of the job says (scripts/ci_job_log.py, ADR-0061).

The jobs of GitHub are here as it gave them, with the lines of the log that hold no annotation, begin no step and tell
of no new attempt left out."""

import json
import re
import subprocess
import sys
import unittest
from datetime import datetime
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(SCRIPTS), str(SCRIPTS / "tests")]
import ci_ended_jobs as JOBS  # noqa: E402, N812
import ci_job_retry as RETRY  # noqa: E402, N812
from job_logs import Played, note  # noqa: E402
from test_ci_job_retry import ALONE, of_the_runs  # noqa: E402

REPO = "o/r"
CHECKOUT = "Run actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1"
TIMEOUT = "connect ETIMEDOUT 140.82.121.3:443"
DOWN = "unable to access 'https://github.com/o/r/': The requested URL returned error: 503"
GONE = "couldn't find remote ref refs/pull/7/merge"
UNSURE = "unable to access 'https://github.com/o/r/': server certificate verification failed. CAfile: x CRLfile: none"
ABSENT = "No files were found with the provided path: build. No artifacts will be uploaded."
LATE = "Failed to CreateArtifact: Failed to make request after 5 attempts: Request timeout: /twirp/github.actions"
GIT = "The process '/usr/bin/git' failed with exit code 128"
WAITS = "Waiting 16 seconds before trying again"
SET_UP = ("Set up job", "success", 1)


class Recorded:
    """A job of GitHub: its steps, with the seconds of a day at which each began and ended, the lines of its log that
    say something, each by its number and its second, and the number that each annotation has in the log of its step."""

    def __init__(self, day, steps, lines, notes):
        self.steps = [
            {"name": name, "conclusion": end, "started_at": f"{day}T{began}Z", "completed_at": f"{day}T{ended}Z"}
            for name, end, began, ended in steps
        ]
        # Those that say that another attempt follows are warnings, and the others say how one ended.
        self.annotations = [
            {"title": "", "message": message, "path": ".github", "start_line": number}
            | {"annotation_level": "warning" if "back off" in message else "failure"}
            for number, message in notes
        ]
        log, last = [], None
        for number, second, text in lines:
            log += [f"{day}T{last or second}.0000000Z ..."] * (number - 1 - len(log))
            log.append(f"{day}T{second}.0000000Z {text}")
            last = second
        self.log = "\ufeff" + "\r\n".join([*log, ""])


HOST = "unable to access 'https://github.com/cdeust/{}/': "
CLOSED = "Failed to connect to github.com port 443 after 19 ms: Couldn't connect to server"
REFUSED = HOST.format("architect-os") + CLOSED
SLOW = HOST.format("ai-architect-mcp-spec") + "Connection timed out after 300025 milliseconds"
PROMISED = "could not fetch 889692fa0a302fd7b533c4a3da9d10af918aad9a from promisor remote"
PULLED = "Docker pull failed with exit code 1"
BACK = f"{PULLED}, back off {{}} seconds before retry."
RESOLVED = "v2.6.0: Pulling from ossf/scorecard-action"
NOT_SERVED = (
    "failed to copy: httpReadSeeker: failed open: content at https://ghcr.io/v2/ossf/scorecard-action/manifests/sha256:"
    "7a62770a1e88f3bcaed20cbf9a57206c6531eb77653e415ca3c3c6e8d140877b not found: not found"
)
RUNNER = "Current runner version: '2.338.2'"
RECORDED = {
    "155583601185 of cdeust/ai-architect-mcp-spec": Recorded(
        "2026-12-19",
        [
            ("Set up job", "success", "01:22:52", "01:22:52"),
            ("Checkout the resolver's receipt policy", "failure", "01:22:52", "01:27:53"),
            ("Post Checkout the resolver's receipt policy", "success", "01:27:53", "01:27:53"),
            ("Complete job", "success", "01:27:53", "01:27:53"),
        ],
        [
            (1, "01:22:52", RUNNER),
            (37, "01:22:52", f"##[group]{CHECKOUT}"),
            (123, "01:27:53", f"##[error]fatal: {SLOW}"),
            (124, "01:27:53", f"##[error]fatal: {PROMISED}"),
            (153, "01:27:53", f"##[error]{GIT}"),
            (154, "01:27:53", "Post job cleanup."),
        ],
        [(117, GIT), (88, PROMISED), (87, SLOW)],
    ),
    "155416347138 of cdeust/architect-os": Recorded(
        "2026-12-18",
        [
            ("Set up job", "success", "19:55:38", "19:55:39"),
            ("Require all producers", "success", "19:55:39", "19:55:39"),
            ("Checkout", "failure", "19:55:39", "19:56:13"),
            ("Post Checkout", "success", "19:56:13", "19:56:14"),
            ("Complete job", "success", "19:56:14", "19:56:14"),
        ],
        [
            (1, "19:55:38", RUNNER),
            (37, "19:55:39", '##[group]Run test "$CUCUMBER_RESULT" = success'),
            (46, "19:55:39", "##[group]Run actions/checkout@d23441a48e516b6c34aea4fa41551a30e30af803"),
            (116, "19:55:39", f"##[error]fatal: {REFUSED}"),
            (118, "19:55:39", WAITS),
            (120, "19:55:55", f"##[error]fatal: {REFUSED}"),
            (122, "19:55:55", "Waiting 18 seconds before trying again"),
            (124, "19:56:13", f"##[error]fatal: {REFUSED}"),
            (153, "19:56:13", f"##[error]{GIT}"),
            (154, "19:56:13", "Post job cleanup."),
        ],
        [(108, GIT), (79, REFUSED), (75, REFUSED), (71, REFUSED)],
    ),
    "138688353540 of this repository": Recorded(
        "2026-11-24",
        [
            ("Set up job", "success", "18:42:38", "18:42:39"),
            ("Pull ghcr.io/ossf/scorecard-action:v2.6.0", "failure", "18:42:39", "18:42:56"),
            ("Complete job", "success", "18:42:56", "18:42:56"),
        ],
        [
            (1, "18:42:38", RUNNER),
            (37, "18:42:39", "##[group]Pull down action image 'ghcr.io/ossf/scorecard-action:v2.6.0'"),
            (39, "18:42:40", RESOLVED),
            (40, "18:42:40", NOT_SERVED),
            (41, "18:42:40", f"##[warning]{BACK.format('6.508')}"),
            (43, "18:42:47", RESOLVED),
            (44, "18:42:47", NOT_SERVED),
            (45, "18:42:47", f"##[warning]{BACK.format('8.735')}"),
            (47, "18:42:56", RESOLVED),
            (48, "18:42:56", NOT_SERVED),
            (50, "18:42:56", f"##[error]{PULLED}"),
        ],
        [(14, PULLED), (9, BACK.format("8.735")), (5, BACK.format("6.508"))],
    ),
}


class GitHub:
    """One run of the default branch that failed, with this job alone, each answer read with the filter of the program
    by jq itself. `listed` are its attempts as GitHub lists them: `original` ran it, and the others hold a copy. `log`
    is what `gh` says when GitHub does not give the log."""

    def __init__(self, job, log=None, listed=(410,), original=410):
        self.jobs, self.log, self.asked, self.started = dict.fromkeys(listed, job), log, [], []
        self.original = original
        self.run = {
            "id": 41, "path": ".github/workflows/pipeline-after-merge.yml", "event": "workflow_run",
            "head_sha": "a" * 40, "conclusion": "failure", "run_attempt": len(self.jobs),
            "created_at": "2026-12-20T00:00:00Z", "run_started_at": self.began(len(self.jobs)),
            "updated_at": "2026-12-20T01:00:00Z", "display_title": "x", "head_branch": "main",
            "head_repository": {"full_name": REPO}, "referenced_workflows": [],
        }  # fmt: skip

    @staticmethod
    def began(attempt):
        """When this attempt began: each after the first later than the end of the job."""
        return f"2026-12-20T00:5{attempt}:00Z" if attempt > 1 else "2026-12-20T00:00:00Z"

    def __call__(self, arguments):
        path, *options = arguments
        path = path.removeprefix(f"repos/{REPO}/")
        self.asked.append(path)
        if options[:2] == ["--method", "POST"]:
            self.started.append(path)
            return ""
        if found := re.fullmatch(r"actions/jobs/(\d+)/logs", path):
            assert not options, options
            if self.log:
                raise subprocess.CalledProcessError(1, "gh", stderr=self.log)
            return self.jobs[int(found[1])].log
        command = ["jq", "-c", options[options.index("--jq") + 1]]
        text = json.dumps(self.answer(path))
        return subprocess.run(command, input=text, capture_output=True, text=True, check=True).stdout

    def answer(self, path):
        if path.startswith("actions/workflows/job-retry.yml/runs?"):
            if "status=" in path and "event=schedule&status=success" not in path:
                return {"workflow_runs": []}
            made = {"created_at": "2026-12-20T00:59:59Z", "updated_at": "2026-12-20T01:00:01Z", "run_attempt": 1}
            made |= {"run_started_at": made["created_at"]}
            made |= {"head_branch": "main", "head_repository": {"full_name": REPO}, "event": "schedule"}
            ended = {"id": 40, "run_number": 1, "status": "completed", "conclusion": "success"}
            own = {"id": ALONE.own[0], "run_number": 2, "status": "in_progress", "conclusion": None}
            return {"workflow_runs": [{**made, **own}, {**made, **ended}] if "status=" not in path else [made | ended]}
        if path == "actions/runs/40/attempts/1/jobs?per_page=100":
            return {"jobs": [{"id": 400}]}
        if path == "check-runs/400/annotations?per_page=100":
            return [{"title": "Next sweep reads again", "message": "none"}]
        if ended := re.match(r"actions/runs\?status=(failure|cancelled)&created=[^&]+&per_page=(?:1|100)$", path):
            found = [self.run] if self.run["conclusion"] == ended[1] else []
            return {"total_count": len(found), "workflow_runs": found}
        if found := re.fullmatch(r"check-runs/(\d+)/annotations\?per_page=100", path):
            return self.jobs[int(found[1])].annotations if int(found[1]) == self.original else []
        [which] = re.fullmatch(r"actions/runs/41/jobs\?filter=(latest|all)&per_page=100", path).groups()
        same = {"name": "unit", "workflow_name": "Pipeline after merge", "conclusion": "failure", "runner_id": 7}
        same["completed_at"] = "2026-12-20T00:50:00Z"
        listed = {"latest": [410], "all": list(self.jobs)}[which]
        # Each attempt numbers its jobs after those of the one before it.
        attempts = {number: attempt for attempt, number in enumerate(sorted(self.jobs), 1)}
        made = {number: {"run_attempt": one, "created_at": self.began(one)} for number, one in attempts.items()}
        return {"jobs": [{**same, "id": number, "steps": self.jobs[number].steps, **made[number]} for number in listed]}


def reads_the_log(github):
    return [path for path in github.asked if path.endswith("/logs")]


class ASilenceOfTheStepThatFailed(unittest.TestCase):
    def setUp(self):
        # The names of the steps of these jobs: those of two are in other repositories.
        names = {step["name"] for job in RECORDED.values() for step in job.steps if step["conclusion"] == "failure"}
        asking = JOBS.asking_steps() | names
        JOBS.asking_steps, before = lambda: asking, JOBS.asking_steps
        self.addCleanup(setattr, JOBS, "asking_steps", before)

    def started(self, job, **how):
        github = GitHub(job, **how)
        told = of_the_runs(RETRY.sweep(github, REPO, datetime.fromisoformat("2026-12-20T01:00:09+00:00"), ALONE))
        self.assertEqual({done for done, _ in told} - {True}, set())
        self.assertEqual(len(told), len(github.started))
        self.github = github
        return bool(github.started)

    def test_the_jobs_that_github_lost_start_again(self):
        for name, job in RECORDED.items():
            with self.subTest(name):
                self.assertTrue(self.started(job))
                self.assertEqual(reads_the_log(self.github), ["actions/jobs/410/logs"])

    def test_one_that_another_step_recovered_from_starts_nothing(self):
        """The step went on, whatever level its line has, and the one that failed did so for the change."""
        for level in ("warning", "error"):
            asked = note(TIMEOUT, level)
            for what, before in {
                "a step": (CHECKOUT, "success", asked, 9),
                "a step in the second when the other one began": (CHECKOUT, "success", asked),
                "the step that takes the actions": ("Set up job", "success", asked, 9),
            }.items():
                with self.subTest(what, level=level):
                    steps = [before] if before[0] == "Set up job" else [SET_UP, before]
                    fails = ("Hand the answer over", "failure", 1, note(ABSENT))
                    self.assertFalse(self.started(Played(*steps, fails)))
                    # Words that are no annotation of the step, on the line that has one in the log of the other.
                    self.assertFalse(self.started(Played(*steps, (*fails[:3], TIMEOUT, fails[3]))))
                    self.assertTrue(self.started(Played(*steps, ("Hand the answer over", "failure", 90, note(LATE)))))
            ends = (f"Post {CHECKOUT}", "success", asked)
            self.assertFalse(self.started(Played(SET_UP, ("Hand the answer over", "failure", note(ABSENT), 1), ends)))

    def test_one_that_the_same_step_recovered_from_starts_nothing(self):
        """Its last attempt had an answer, and that is why it failed."""
        down, gone, git = note(DOWN, shows="fatal: "), note(GONE, shows="fatal: "), note(GIT)
        unsure = note(UNSURE, shows="fatal: ")
        for what, did, starts in (
            ("silent to the end", (down, GIT, WAITS, 16, down, git), True),
            ("refused whoever answered, then silent", (unsure, GIT, WAITS, 16, down, git), True),
            ("silent, then refused whoever answered", (down, GIT, WAITS, 16, unsure, git), False),
            ("refused beside a silence, in one attempt", (unsure, down, git), False),
            ("answered in the end", (down, GIT, WAITS, 16, gone, git), False),
            ("answered at the third attempt", (down, GIT, WAITS, 16, down, GIT, WAITS, 16, gone, git), False),
            ("answered at first", (gone, GIT, WAITS, 16, down, git), True),
            ("one attempt", (300, down, note(PROMISED, shows="fatal: "), git), True),
            ("a message of two lines", (9, note(f"{TIMEOUT}\n    at the network")), True),
        ):
            with self.subTest(what):
                self.assertIs(self.started(Played(SET_UP, (CHECKOUT, "failure", *did))), starts)
        back = note("Back off 12.5 seconds before retry.", "warning")
        for last, starts in (("Failed to download action 'x'. Error: Connection reset by peer", True), (GONE, False)):
            tries = [note("Failed to download action 'x'. Error: HTTP 503", "warning"), back, 12]
            job = Played(("Set up job", "failure", *tries, note(last)), ("Complete job", "success"))
            self.assertIs(self.started(job), starts)
        # One line for both: what the attempt before got, and that another one follows, as the runner writes it and as
        # an artifact does.
        for follows in ("Retrying in 12 seconds", "Retrying request in 12000 ms..."):
            both = note(f"{TIMEOUT}. {follows}", "warning")
            self.assertFalse(self.started(Played(("Set up job", "failure", both, 12, note(GONE)))))
            self.assertTrue(self.started(Played(("Set up job", "failure", both, 12, note(TIMEOUT)))))

    def test_when_nobody_can_say_whose_it_is_nothing_starts(self):
        silent = ("Hand the answer over", "failure", note(LATE))
        self.assertTrue(self.started(Played(SET_UP, (*silent[:2], 9, silent[2]))))
        # The step before it ended in the second when it wrote this, and could have written it.
        self.assertFalse(self.started(Played(SET_UP, (*silent, 9))))
        self.assertFalse(self.started(Played(SET_UP, (CHECKOUT, "success"), silent)))
        # Nor when the machine was lost at a step that began in that second, and has no end. The set-up ended before,
        # so without that step it is the one that failed.
        for after, starts in (([(f"Post {CHECKOUT}", None)], False), ([], True)):
            with self.subTest(after=after):
                cut = Played(SET_UP, silent, *after)
                for step, end in zip((cut.steps[0], *cut.steps[2:]), ("2026-12-20T00:40:00Z", None)):
                    step["completed_at"] = end
                self.assertIs(self.started(cut), starts)
        moved = Played(SET_UP, (*silent[:2], 9, silent[2]))
        others = {"start_line": 1}, {"start_line": 99}, {"path": "src/lib.rs"}, {"message": LATE + "."}
        for change in (*others, {"message": LATE[:-1]}):
            with self.subTest(change):
                moved.annotations[0] = {**Played(SET_UP, (*silent[:2], 9, silent[2])).annotations[0], **change}
                self.assertFalse(self.started(moved))

    def test_a_line_that_is_there_twice_in_the_step_starts_nothing(self):
        """Its number fits both, each from a line that begins a log, and nobody can say which is the annotation."""
        again = "##[group]Run actions/some-action@v1", f"##[error]{LATE}"
        for more, starts in ((again, False), (again[:1], True), (again[1:], True)):
            with self.subTest(more):
                job = Played(SET_UP, (CHECKOUT, "failure", 9, note(LATE), *more))
                self.assertIs(self.started(job), starts)

    def test_a_log_that_github_has_no_more_starts_nothing_and_stops_no_sweep(self):
        silent = Played(SET_UP, ("Hand the answer over", "failure", 9, note(LATE)))
        # One that it lost, and one that is past its time (the jobs 149208933733 and 105359430004).
        for says in (b"gh: HTTP 404\n", b"gh: Server Error (HTTP 410)\n"):
            with self.subTest(says):
                self.assertFalse(self.started(silent, log=says))
                self.assertEqual(reads_the_log(self.github), ["actions/jobs/410/logs"])

    def test_an_attempt_whose_own_lines_are_not_found_still_ends_the_one_before(self):
        """It had an answer, and nobody can read which: what one before it wrote does not say how the step did."""
        down, gone, git = note(DOWN, shows="fatal: "), note(GONE, shows="fatal: "), note(GIT)
        did = (3, down, GIT, WAITS, 16, gone, git)
        for what, change in {
            "not where their number says": lambda last: [{**one, "start_line": one["start_line"] + 1} for one in last],
            "not kept by GitHub": lambda last: [],
        }.items():
            with self.subTest(what):
                job = Played(SET_UP, (CHECKOUT, "failure", *did))
                # The last two are those of the last attempt.
                job.annotations[:2] = change(job.annotations[:2])
                self.assertFalse(self.started(job))
        # What another step writes on a new attempt, once this one has ended, says nothing of it.
        ends = (f"Post {CHECKOUT}", "success", 5, WAITS)
        self.assertTrue(self.started(Played(SET_UP, (CHECKOUT, "failure", down, GIT, WAITS, 16, down, git), ends)))

    def test_the_log_is_read_for_a_silence_alone(self):
        self.assertFalse(self.started(Played(SET_UP, ("Hand the answer over", "failure", 9, note(ABSENT)))))
        self.assertEqual(reads_the_log(self.github), [])

    def test_a_job_that_was_only_copied_has_the_log_of_its_original(self):
        job = RECORDED["155416347138 of cdeust/architect-os"]
        # A run that was started again already waits first, and says so.
        said = (True, "run 41: GitHub lost a job again: runs again after 2026-12-20T02:00:00Z")
        for listed in ((410, 408), (408, 409, 410), (410, 409, 408)):
            with self.subTest(listed):
                github = GitHub(job, listed=listed, original=408)
                now = datetime.fromisoformat("2026-12-20T01:00:09+00:00")
                [told] = of_the_runs(RETRY.sweep(github, REPO, now, ALONE))
                self.assertEqual((told, reads_the_log(github)), (said, ["actions/jobs/408/logs"]))

    def test_a_log_that_github_does_not_give_for_now_is_no_answer(self):
        """The run is named, and the next sweep reads it again."""
        github = GitHub(RECORDED["138688353540 of this repository"])

        def fails(arguments):
            if arguments[0].endswith("/logs"):
                raise subprocess.CalledProcessError(1, "gh", stderr=b"gh: HTTP 502\n")
            return github(arguments)

        told = of_the_runs(RETRY.sweep(fails, REPO, datetime.fromisoformat("2026-12-20T01:00:09+00:00"), ALONE))
        self.assertEqual(told, [(False, "::error title=Job retry::run 41: CalledProcessError")])


if __name__ == "__main__":
    unittest.main()
