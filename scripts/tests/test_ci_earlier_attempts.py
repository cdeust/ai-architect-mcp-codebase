"""What a run that is started again takes for the merge of an earlier attempt (ADR-0062, point 15).

An attempt names the pull request whose merge it asks for. One whose machine was lost, or that was cut, can have named
none, and what a job merged while it ran can be the merge that another run asked for: GitHub makes one late whose
request it answered with a 502. Run 76 came for pull request 3 here, and run 77, the one that is played, for 7."""

import contextlib
import io
import re
import sys
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import test_ci_review_wakes_resolver as t  # noqa: E402
import ci_resolver  # noqa: E402
from ci_github import PostMergeError, Refused, Unanswered  # noqa: E402
from ci_steps import Held  # noqa: E402
from proved_commits import StillMain  # noqa: E402

THREE, THEIRS, LATE = "1" * 40, "e" * 40, "2026-12-24T10:00:20Z"
SPAN = ("2026-12-24T10:00:12Z", "2026-12-24T10:00:25Z")
# What an attempt writes that merged 7, and what GitHub makes of the lines of a job: a title and a message.
SAID_7, LINES = t.ASKED.format(7) + t.MADE.format(7), re.compile(r"^::notice title=(.*?)::(.*)$", re.MULTILINE)
UNSURE = (
    "nothing says what an attempt of this run merged, for it was cut or wrote more than GitHub keeps: a job merged #3 "
    "meanwhile, for this run or, late, for another one. Still open: #7. Start the last Pipeline of #7 again: its end "
    "judges it anew. The merge commit of #3 is tested by the run that asked for that merge; where there is none, start "
    "the last Pipeline of #3 again too"
)


def late_merge(**changes):
    """Pull request 3, which GitHub merged while run 77 had the group of the merges."""
    of = {"number": 3, "merged_at": LATE, "merge_commit_sha": THEIRS, "head": t.head_of("feat/y", THREE)}
    return t.merged(**{**of, **changes})


class Github(t.Github):
    """The same, which merges when it is asked to. `answer` is what it says of the merge."""

    def __init__(self, *args, answer=None):
        super().__init__(*args)
        self.answer = {"merged": True, "sha": t.MERGED} if answer is None else answer

    def request(self, method, path, body=None):
        if method != "PUT" or (method, path) in self.fails:
            return super().request(method, path, body)
        number = int(path.removeprefix(f"/repos/{t.REPO}/pulls/").removesuffix("/merge"))
        assert path == f"/repos/{t.REPO}/pulls/{number}/merge", path
        [pr] = [pr for pr in self.pulls if pr["number"] == number]
        assert body == {"sha": pr["head"]["sha"], "merge_method": "squash"}, body
        pr |= {**t.merged(), "number": number, "head": pr["head"]}
        self.merges.append(number)
        return self.answer


class Played(unittest.TestCase):
    def resolved(self, waker, api, number):
        """What the attempt of this number of run 77 gives the next jobs. Of what holds a merge, a draft alone is."""

        def let_in(pr, merge, *_):
            if pr.get("draft"):
                raise Held("a draft")
            StillMain.let_in(pr, merge)

        if waker["event"] == "pull_request" and waker["id"] not in [run["id"] for run in api.runs]:
            api.runs.append(waker)
        with mock.patch.multiple(ci_resolver, Git=StillMain, _let_in=let_in):
            event = {"repository": t.HERE, "workflow_run": waker}
            given = ci_resolver.resolve(event, t.REPO, api, t.attempt(number))
        return given["pr_number"], given["tested_sha"], given["run_tests"]

    def ends(self, waker, api, number=1):
        """How that attempt ends: the pull request that it gives the next jobs, or the error; and what it wrote on its
        job."""
        with contextlib.redirect_stdout(io.StringIO()) as out:
            try:
                return self.resolved(waker, api, number), out.getvalue()
            except PostMergeError as error:
                return error, out.getvalue()

    def is_red(self, error, said):
        """It ends red, and is not started again by itself: a person looks."""
        self.assertEqual((str(error), type(error)), (said, PostMergeError))


class WhatAnAttemptSays(Played):
    def test_it_names_its_merge_before_anything_else_can_fail(self):
        for answer in ({"merged": True, "sha": t.MERGED}, {"merged": True, "sha": None}, {"merged": True}):
            # What GitHub is asked next has no answer.
            for path in ("pulls/7", "actions/workflows/pipeline.yml/runs"):
                with self.subTest(answer, next=path):
                    api = Github([t.pipeline(5)], None, answer=answer)
                    request = api.request

                    def silent(method, asked, body=None, api=api, request=request):
                        if api.merges:
                            raise Unanswered("GET: HTTP 502", 502)
                        return request(method, asked, body)

                    api.request = silent
                    error, said = self.ends(t.pipeline(5), api)
                    self.assertIsInstance(error, PostMergeError)
                    without_commit = answer != {"merged": True, "sha": t.MERGED}
                    self.assertEqual(said, SAID_7 + (t.NAMED.format(7) if without_commit else ""))

    def test_each_line_is_written_out_before_the_next_request(self):
        """The output of a step is no terminal, so Python keeps what it writes, and a process that is killed then has
        written nothing."""
        api, raw = Github([t.pipeline(5)], [t.pull(), t.pull(8, head=t.head_of("decoy"))]), io.BytesIO()
        api.runs.append(t.pipeline(9, 8, head_branch="decoy"))
        api.fails = {("PUT", f"/repos/{t.REPO}/pulls/8/merge"): Unanswered("PUT: HTTP 405", 405)}
        request, written = api.request, {}

        def asked(method, path, body=None):
            if raw.getvalue() or method == "PUT":
                written[raw.getvalue().decode()] = (method, path.removeprefix(f"/repos/{t.REPO}/"))
            return request(method, path, body)

        api.request, out = asked, io.TextIOWrapper(raw, encoding="utf-8")
        with contextlib.redirect_stdout(out):
            self.resolved(t.pipeline(9, 8, head_branch="decoy"), api, 1)
        refused = t.ASKED.format(8) + t.REFUSED.format(8)
        # By what was written, the last request before the next line.
        self.assertEqual(list(written), [t.ASKED.format(8), refused, refused + t.ASKED.format(7), refused + SAID_7])
        self.assertEqual(written[refused + t.ASKED.format(7)], ("PUT", "pulls/7/merge"))

    def test_a_merge_that_github_did_not_confirm_is_not_named_as_one(self):
        for answer in ({"merged": False}, {}):
            with self.subTest(answer):
                error, said = self.ends(t.pipeline(5), Github([t.pipeline(5)], None, answer=answer))
                self.is_red(error, "GitHub did not confirm a completed merge")
                self.assertEqual(said, t.ASKED.format(7) + t.NAMED.format(7))

    def test_one_that_github_refused_is_not_the_one_that_it_merged(self):
        """Another run can merge it since, and 7, which this run came for, is still open."""
        theirs = t.pipeline(9, 8, head_branch="decoy")
        for refusal in (Refused("PUT: HTTP 405", 405), Unanswered("PUT: HTTP 405", 405)):
            with self.subTest(refusal=type(refusal).__name__):
                api = Github([t.pipeline(5), theirs], [t.pull(), t.pull(8, head=t.head_of("decoy"))])
                api.fails = {("GET", f"/repos/{t.REPO}/pulls/7"): Unanswered("GET: HTTP 502", 502),
                             ("PUT", f"/repos/{t.REPO}/pulls/8/merge"): refusal}  # fmt: skip
                error, said = self.ends(t.pipeline(5), api)
                self.assertEqual((type(error), said), (Unanswered, t.ASKED.format(8) + t.REFUSED.format(8)))
                api.spans, api.notes, api.fails = [SPAN], {1: LINES.findall(said)}, {}
                api.pulls[1] = t.merged(number=8, merge_commit_sha=THEIRS, head=t.head_of("decoy"))
                self.assertEqual(self.ends(t.pipeline(5), api, number=2)[0], ("7", t.MERGED, "true"))
                self.assertEqual(api.merges, [7])
                # Nor is it that of a later attempt which says nothing of it.
                api.spans, api.notes = [SPAN] * 2, {1: LINES.findall(said), 2: []}
                self.assertEqual(self.ends(t.pipeline(5), api, number=3)[0][0], "7")
                # What one attempt was refused, another one may have merged.
                api.notes[2] = LINES.findall(t.ASKED.format(8))
                self.assertEqual(self.ends(t.pipeline(5), api, number=3)[0], ("8", THEIRS, "true"))

    def test_the_merge_that_it_named_is_its_own_whatever_else_there_is(self):
        """Its step ended, so nothing is asked about the time, nor when nine notices leave room for the tenth. The
        branch has moved on and has a new pull request, and GitHub made another merge meanwhile."""
        moved = t.pull(12, head=t.head_of(sha=t.NOW))
        nine = [*LINES.findall((t.ASKED.format(8) + t.REFUSED.format(8)) * 4), t.MADE_7]
        for notes in ([t.MADE_7], [t.NAMES_7], nine):
            for waker in (t.review(), t.review(head="2" * 40), t.pipeline(9, 12, head_sha=t.NOW)):
                for pulls in ([late_merge(), t.merged(), moved], [moved, t.merged(), late_merge()]):
                    with self.subTest(notes, waker=waker["name"], first=pulls[0]["number"]):
                        api = Github([t.pipeline(5), t.pipeline(9, 12, head_sha=t.NOW)], pulls)
                        api.spans, api.notes = [SPAN], {1: notes}
                        self.assertEqual(self.ends(waker, api, number=2), (("7", t.MERGED, "true"), ""))
                        self.assertEqual((api.merges, self.asked_main(api)), ([], []))

    def test_one_that_is_named_leaves_out_what_was_merged_while_another_attempt_was_cut(self):
        for named, cut in ((1, 2), (2, 1)):
            for open_ones in ([], [t.pull(12, head=t.head_of(sha=t.NOW))]):
                with self.subTest(named=named, still_open=len(open_ones)):
                    api = Github([t.pipeline(5)], [late_merge(), t.merged(), *open_ones])
                    api.spans = [("2026-12-24T09:00:00Z", "2026-12-24T09:00:09Z")] * 2
                    api.spans[cut - 1], api.notes = SPAN, {named: [t.MADE_7]}
                    self.assertEqual(self.ends(t.review(), api, number=3)[0], ("7", t.MERGED, "true"))

    def test_it_is_tested_before_one_of_the_same_commit_that_was_merged_meanwhile(self):
        """That one can be the merge of another run, which tests it."""
        theirs = late_merge(number=8, head=t.head_of("decoy"))
        for pulls in ([theirs, t.merged(merged_at=LATE)], [t.merged(merged_at=LATE), theirs]):
            with self.subTest(first=pulls[0]["number"]):
                api = Github([t.pipeline(5)], pulls)
                api.spans, api.notes, api.ends = [SPAN], {1: [("Merge asked for", "#7")]}, {1: "cancelled"}
                self.assertEqual(self.ends(t.review(), api, number=2)[0], ("7", t.MERGED, "true"))

    @staticmethod
    def asked_main(api):
        return [path for path in api.asked if "/commits?" in path]


class WhatIsLeftOfAnAttemptThatIsKilled(Played):
    """The process ends while GitHub makes the merge that it asked for: a signal, a job that is cancelled, a machine
    that has no memory left. Then it writes nothing more, and Python keeps what it had not written out."""

    IN_ITS_TIME, SINCE_ITS_END = "2026-12-24T10:00:24Z", "2026-12-24T10:00:27Z"

    def killed(self, waker, api, merged_at, ends):
        """The first attempt, which is killed so. The second one finds its job as GitHub gives it then."""
        request, raw = api.request, io.BytesIO()

        def asked(method, path, body=None):
            answer = request(method, path, body)
            if method == "PUT":
                raise KeyboardInterrupt
            return answer

        api.request, out = asked, io.TextIOWrapper(raw, encoding="utf-8")
        with contextlib.redirect_stdout(out), self.assertRaises(KeyboardInterrupt):
            self.resolved(waker, api, 1)
        # What `out` still has is lost with the process.
        said = LINES.findall(raw.getvalue().decode())
        [number] = api.merges
        next(pr for pr in api.pulls if pr["number"] == number)["merged_at"] = merged_at
        api.request, api.merges, api.spans = request, [], [SPAN]
        # GitHub got nothing of a machine that was lost.
        api.notes, api.ends = {} if ends == t.LOST else {1: said}, {1: ends}

    def test_the_next_one_tests_that_merge(self):
        """A run that merged one which is not its own, or whose branch has a new pull request since. A step that is
        killed ends as one that failed."""
        draft = t.pull(8, head=t.head_of("decoy"), draft=True)
        for name, waker, others, since in (
            ("a draft of the commit woke it", t.pipeline(9, 8, head_branch="decoy"), [draft], []),
            ("the branch has a new one", t.review(), [], [t.pull(12, head=t.head_of(sha=t.NOW), draft=True)]),
        ):
            for ends in ("failure", "cancelled", t.LOST):
                for merged_at in (self.IN_ITS_TIME, self.SINCE_ITS_END):
                    if (ends, merged_at) == (t.LOST, self.SINCE_ITS_END):
                        # GitHub ends the job of a lost machine long after it heard of it last.
                        continue
                    with self.subTest(name, ends=ends, merged_at=merged_at):
                        api = Github([t.pipeline(5)], [t.pull(), *others])
                        self.killed(waker, api, merged_at, ends)
                        api.pulls += since
                        self.assertEqual(self.ends(waker, api, number=2)[0], ("7", t.MERGED, "true"))
                        self.assertEqual(api.merges, [])

    def test_beside_the_late_merge_of_another_run_too(self):
        for merged_at in (self.IN_ITS_TIME, self.SINCE_ITS_END):
            with self.subTest(merged_at):
                api = Github([t.pipeline(5)])
                self.killed(t.pipeline(5), api, merged_at, "cancelled")
                api.pulls.insert(0, late_merge())
                self.assertEqual(self.ends(t.pipeline(5), api, number=2)[0], ("7", t.MERGED, "true"))

    def test_that_merge_is_found_when_it_wrote_more_than_github_keeps(self):
        """GitHub refuses to merge five others of the commit first, and each refusal is two lines of the ten."""
        others = {number: f"decoy-{number}" for number in range(8, 13)}
        runs = [t.pipeline(5), *(t.pipeline(run, run, head_branch=branch) for run, branch in others.items())]
        api = Github(runs, [*(t.pull(run, head=t.head_of(branch)) for run, branch in others.items()), t.pull()])
        refused = Refused("PUT: HTTP 405", 405)
        api.fails = {("PUT", f"/repos/{t.REPO}/pulls/{number}/merge"): refused for number in others}
        self.killed(runs[1], api, self.IN_ITS_TIME, "failure")
        self.assertEqual(len(api.notes[1]), 11)
        self.assertEqual(self.ends(runs[1], api, number=2)[0], ("7", t.MERGED, "true"))


class WhatAJobMergedMeanwhile(Played):
    def github(self, *pulls, ends=t.LOST):
        api = Github([t.pipeline(4, 3, head_branch="feat/y", head_sha=THREE), t.pipeline(5)], list(pulls))
        api.spans, api.ends = [SPAN], {1: ends}
        return api

    def test_an_attempt_that_ended_did_not_make_the_merge_that_it_does_not_name(self):
        """Run 76 asks for the merge of 3 and gets a 502. So does run 77 when it reads 7, and GitHub merges 3 while its
        job runs. Both are started again, and nobody else comes for 7."""
        api = self.github(t.pull(3, head=t.head_of("feat/y", THREE)), t.pull())
        theirs = t.pipeline(4, 3, head_branch="feat/y", head_sha=THREE)
        api.fails = {("PUT", f"/repos/{t.REPO}/pulls/3/merge"): Unanswered("PUT: HTTP 502", 502)}
        error, said = self.ends(theirs, api)
        self.assertEqual((type(error), said), (Unanswered, t.ASKED.format(3) + t.NAMED.format(3)))
        api.fails = {("GET", f"/repos/{t.REPO}/pulls/7"): Unanswered("GET: HTTP 502", 502)}
        self.assertEqual(type(self.ends(t.review(), api)[0]), Unanswered)
        api.pulls[0], api.fails, api.ends = late_merge(), {}, {1: "failure"}
        for waker in (t.review(), t.pipeline(5)):
            with self.subTest(waker["name"]):
                api.pulls[1], api.merges = t.pull(), []
                self.assertEqual(self.ends(waker, api, number=2)[0], ("7", t.MERGED, "true"))
                self.assertEqual(api.merges, [7])

    def test_the_time_is_asked_about_for_the_attempts_that_were_cut_alone(self):
        for ends, cut in {t.LOST: True, "cancelled": True, "timed_out": True, "success": False, "failure": False,
                          "skipped": False, t.NEVER: False}.items():  # fmt: skip
            with self.subTest(ends):
                api = self.github(late_merge(), t.pull(), ends=ends)
                error, _ = self.ends(t.review(), api, number=2)
                asked = f"/repos/{t.REPO}/commits?sha=main&since={SPAN[0]}" in api.asked
                self.assertEqual((asked, api.merges), (cut, [] if cut else [7]))
                self.assertEqual(isinstance(error, PostMergeError), cut)

    def test_a_commit_of_another_time_costs_no_request(self):
        """`since` has no end, so main gives every commit until now, and each has its pull requests to ask for."""
        later = late_merge(number=4, merge_commit_sha="d" * 40, merged_at="2026-12-24T10:09:00Z")
        api = self.github(t.merged(merged_at=LATE), later)
        self.assertEqual(self.ends(t.review(), api, number=2)[0], ("7", t.MERGED, "true"))
        asked = [path for path in api.asked if re.fullmatch(r".*/commits/[0-9a-f]{40}/pulls", path)]
        self.assertIn(f"/repos/{t.REPO}/commits/{t.MERGED}/pulls", asked)
        self.assertNotIn(f"/repos/{t.REPO}/commits/{'d' * 40}/pulls", asked)

    @staticmethod
    def without_steps(api, **change):
        """`steps` is optional in the answer of GitHub, which gives the jobs of the run so."""
        records = api.records

        def listed(path, key=None):
            rows = records(path, key)
            if not path.endswith("/actions/runs/77/jobs?filter=all"):
                return rows
            return [{**{name: row[name] for name in row if name != "steps"}, **change} for row in rows]

        api.records = listed

    def test_a_job_that_no_machine_took_merged_nothing_and_said_nothing(self):
        for change in ({"steps": []}, {"steps": None}, {}):
            for machine in (0, None):
                with self.subTest(change, machine=machine):
                    api = self.github(late_merge(), t.pull())
                    self.without_steps(api, runner_id=machine, **change)
                    self.assertEqual((self.ends(t.review(), api, number=2)[0][0], api.merges), ("7", [7]))
                    self.assertFalse([path for path in api.asked if "/check-runs/" in path])

    def test_of_one_whose_steps_are_missing_nobody_knows_where_it_stopped(self):
        """A machine took it, so it can have merged. What it said is asked for, and then the time."""
        draft = t.pull(8, head=t.head_of("decoy"), draft=True)
        newer = t.pull(12, head=t.head_of(sha=t.NOW), draft=True)
        for change in ({"steps": []}, {"steps": None}, {}):
            for waker, other in ((t.pipeline(9, 8, head_branch="decoy"), draft), (t.review(), newer)):
                for merge, notes in ((LATE, {}), ("2026-12-24T10:00:27Z", {1: [("Merge asked for", "#7")]})):
                    with self.subTest(change, waker=waker["name"], named=bool(notes)):
                        api = self.github(t.merged(merged_at=merge), other)
                        api.notes = notes
                        self.without_steps(api, **change)
                        self.assertEqual(self.ends(waker, api, number=2)[0], ("7", t.MERGED, "true"))

    def test_the_span_is_that_of_the_attempt_that_was_cut(self):
        """The one that spoke ran as 3 was merged, and the one that was cut ran later."""
        api = self.github(late_merge(), t.pull(), ends="failure")
        api.spans.append(("2026-12-24T10:10:00Z", "2026-12-24T10:20:00Z"))
        self.assertEqual((self.ends(t.review(), api, number=3)[0][0], api.merges), ("7", [7]))
        self.assertIn(f"/repos/{t.REPO}/commits?sha=main&since=2026-12-24T10:10:00Z", api.asked)

    def test_when_one_is_still_open_nothing_says_which_of_them_the_run_was_merging(self):
        for waker in (t.review(), t.pipeline(5), t.review(head="2" * 40)):
            for pulls in ((late_merge(), t.pull()), (t.pull(), late_merge())):
                for ends in (t.LOST, "cancelled"):
                    with self.subTest(waker=waker["name"], first=pulls[0]["number"], ends=ends):
                        api = self.github(*pulls, ends=ends)
                        error, said = self.ends(waker, api, number=2)
                        self.is_red(error, UNSURE)
                        self.assertEqual((api.merges, said), ([], ""))

    def test_each_of_several_is_named(self):
        another = late_merge(number=4, merge_commit_sha="d" * 40, merged_at="2026-12-24T10:00:22Z")
        api = self.github(late_merge(), another, t.pull(), t.pull(8, head=t.head_of("decoy")))
        error, _ = self.ends(t.review(), api, number=2)
        self.assertIn("a job merged #4, #3 meanwhile", str(error))
        self.assertIn("Still open: #7, #8. Start the last Pipeline of #7, #8 again", str(error))
        # One of the commit that was merged before the attempt is not open, and is none that it was merging.
        decoy = t.head_of("decoy")
        before = t.merged(number=8, merged_at="2026-12-24T09:00:00Z", merge_commit_sha="d" * 40, head=decoy)
        self.is_red(self.ends(t.review(), self.github(late_merge(), before, t.pull()), number=2)[0], UNSURE)

    def test_one_that_the_run_came_for_is_its_own_beside_the_late_merge_of_another(self):
        """By its head, or, for a review, by its branch, which has moved on since the review read it."""
        for name, waker in {
            "the Pipeline of its head": t.pipeline(5),
            "the review of its head": t.review(),
            "the review of an older head": t.review(head="2" * 40),
            "the review of another branch at its head": t.review("decoy"),
            "the Pipeline of another pull request at its head": t.pipeline(9, 8, head_branch="decoy"),
        }.items():
            for at in ("2026-12-24T10:00:18Z", "2026-12-24T10:00:22Z"):
                for still_open in ([], [t.pull(8, head=t.head_of("decoy"))]):
                    with self.subTest(name, at=at, still_open=len(still_open)):
                        api = self.github(late_merge(), t.merged(merged_at=at), *still_open)
                        self.assertEqual(self.ends(waker, api, number=2)[0], ("7", t.MERGED, "true"))
                        self.assertEqual(api.merges, [])

    def test_the_older_head_of_a_review_tells_nothing_while_its_pull_request_is_open(self):
        """The branch moved on since the review read it, and 8 has the head of before. The run judges 7 first, at the
        head of now, so the merge of 8 can be that of another run."""
        old = "1" * 40
        theirs = t.merged(number=8, merged_at=LATE, merge_commit_sha=THEIRS, head=t.head_of("decoy", old))
        now = t.pull(head=t.head_of(sha=t.NOW))
        for pulls in ([now, theirs], [theirs, now]):
            with self.subTest(first=pulls[0]["number"]):
                api = self.github(*pulls)
                error, _ = self.ends(t.review(head=old), api, number=2)
                self.is_red(error, UNSURE.replace("#3", "#8"))
                self.assertEqual(api.merges, [])
        # Nothing is open at another head than its own: then it came for that head, which can be the one of now.
        at_now = {**theirs, "head": t.head_of("decoy", t.NOW)}
        for pulls in ([theirs], [theirs, t.pull(9, head=t.head_of("third", old))], [now, at_now]):
            with self.subTest([(pr["number"], pr["head"]["sha"][:1]) for pr in pulls]):
                api = self.github(*pulls)
                self.assertEqual(self.ends(t.review(head=old), api, number=2)[0], ("8", THEIRS, "true"))

    def test_the_branch_tells_nothing_of_a_run_that_a_pipeline_woke(self):
        """That run merges the head that its Pipeline tested and no other. A later head of its pull request was merged
        by the run which that head woke."""
        later = t.merged(merged_at=LATE, head=t.head_of(sha=t.NOW))
        api = self.github(later, t.pull(8, head=t.head_of("decoy")))
        self.assertIn("a job merged #7 meanwhile", str(self.ends(t.pipeline(5), api, number=2)[0]))

    def test_when_none_is_open_it_is_tested(self):
        """The run can have merged it, and a commit that is tested twice does no harm."""
        for name, pulls, waker in (
            ("its branch is gone", [late_merge()], t.review("gone")),
            ("the one that it came for was closed", [late_merge(), t.pull(state="closed")], t.review()),
            ("another run had merged it before", [late_merge(), t.merged()], t.review()),
        ):
            with self.subTest(name):
                self.assertEqual(self.ends(waker, self.github(*pulls), number=2)[0], ("3", THEIRS, "true"))


class WhatIsOlderThanTheEvent(Played):
    """The event says that a run ended, at this attempt. GitHub can still give that run as it was before."""

    def asked_twice(self, waker, now):
        """The run that woke the resolver as GitHub gives it, first as it ended, then so."""
        api, path = Github([waker]), f"/repos/{t.REPO}/actions/runs/{waker['id']}"
        t.ReviewWakesResolverTests.reads(self, api, path, [waker, {**waker, **now}])
        return api

    def test_an_answer_that_is_older_than_the_event_is_none(self):
        started = {"status": "in_progress", "conclusion": None}
        for attempt, now in (
            (1, started),
            (1, {"status": "queued", "conclusion": None}),
            (2, started),
            (2, {**started, "run_attempt": 1}),
            (2, {"run_attempt": 1, "conclusion": "failure"}),
        ):
            ended = t.pipeline(5, run_attempt=attempt)
            said = f"GitHub GET /repos/{t.REPO}/actions/runs/5: the run as it was before it ended"
            for name, api in (
                ("from the first request on", Github([{**ended, **now}])),
                ("once it is judged", self.asked_twice(ended, now)),
            ):
                with self.subTest(name, attempt=attempt, now=now):
                    error, out = self.ends(ended, api)
                    self.assertEqual((type(error), str(error), api.merges, out), (Unanswered, said, [], ""))
                    # Nothing is asked for what such an answer says.
                    self.assertEqual(len(api.asked) == 1, name == "from the first request on")

    def test_a_list_of_the_runs_without_the_one_that_ended_is_no_answer(self):
        """What it gives as the last one is another, or none. To wait for a run of this head would be to wait for the
        end that is here."""
        ended, failed = t.pipeline(59), t.pipeline(9, conclusion="failure")
        listed = f"/repos/{t.REPO}/actions/workflows/pipeline.yml/runs?head_sha={t.HEAD}&event=pull_request"
        for before in ([], [failed], [t.pipeline(9)]):
            for waker in (ended, t.review()):
                with self.subTest(before=[run["conclusion"] for run in before], waker=waker["name"]):
                    api = Github([*before, ended])
                    records = api.records
                    api.records = lambda path, key=None, records=records: [
                        row for row in records(path, key) if path != listed or row["id"] != 59
                    ]
                    end, _ = self.ends(waker, api)
                    if waker is ended:
                        said = f"GitHub GET {listed}: as it was before the run ended"
                        self.assertEqual((type(end), str(end), api.merges), (Unanswered, said, []))
                    else:
                        # A review knows of no Pipeline: the end of that one asks again.
                        self.assertEqual(isinstance(end, Held), before != [t.pipeline(9)])

    def test_a_later_attempt_is_waited_for(self):
        ended = t.pipeline(5)
        for now, said in (
            ({"run_attempt": 2, "status": "in_progress", "conclusion": None}, t.STILL_RUNS),
            ({"run_attempt": 2, "conclusion": "failure"}, t.LAST_FAILED),
        ):
            with self.subTest(now):
                error, _ = self.ends(ended, Github([{**ended, **now}]))
                self.assertEqual((type(error), str(error)[: len(said)]), (Held, said))

    def test_another_run_that_goes_on_is_waited_for(self):
        """The one that ended is not the last of the pull request, whose number begins as its own does."""
        goes_on = t.pipeline(51, status="in_progress", conclusion=None)
        error, _ = self.ends(t.pipeline(5), Github([t.pipeline(5), goes_on]))
        self.assertEqual((type(error), str(error)[: len(t.STILL_RUNS)]), (Held, t.STILL_RUNS))

    def test_the_run_as_it_ended_merges(self):
        self.assertEqual(self.ends(t.pipeline(5), Github([t.pipeline(5)]))[0], ("7", t.MERGED, "true"))

    def test_an_event_without_its_attempt_is_refused(self):
        for waker in (t.review(), t.pipeline(5)):
            for attempt in (0, None, True, "1"):
                with self.subTest(waker["name"], attempt=attempt):
                    error, _ = self.ends({**waker, "run_attempt": attempt}, Github([t.pipeline(5)]))
                    self.is_red(error, "invalid source run attempt")


if __name__ == "__main__":
    unittest.main()
