"""Two reviews of one pull request, end to end without a model: what each step writes is what the next one reads.

The input, the parts, the answer of a session, the publisher and the result for the next review run as the jobs of
claude-review.yml run them, in directories laid out as their artifacts are (ADR-0065). The answers of the sessions are
the only thing made here.
"""

from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
import json
import os
import shutil
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import review_input_fixture as fixture  # noqa: E402
import ci_review_answer  # noqa: E402
import ci_review_publish  # noqa: E402
import test_ci_review_budget as github  # noqa: E402

ROOT = fixture.ROOT


@unittest.skipUnless(shutil.which("jq"), "jq is not installed")
class ChainTests(unittest.TestCase):
    def setUp(self):
        self.ns = fixture.load()
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.tmp = Path(scratch.name)
        self.addCleanup(os.chdir, Path.cwd())
        self.origin = fixture.Origin(self.tmp)
        self.base = self.origin.commit({"src/lib.rs": "pub fn a() {}\n"})

    def outputs(self, work):
        text = (work / "output").read_text() if (work / "output").exists() else ""
        (work / "output").unlink(missing_ok=True)
        return dict(line.split("=", 1) for line in text.splitlines())

    def review(self, head, answer, *before, failed=(), reviews=None):
        """One run of the workflow, after those before it: each a result, or the head of a run that kept none. `answer`
        is given the directory a session reads, and returns its review. The jobs of the parts of `failed` hand nothing
        over. `reviews` is what the budget says of the runs before, when it is asked."""
        work = Path(tempfile.mkdtemp(dir=self.tmp))
        env = {
            "RUNNER_TEMP": str(work), "GITHUB_OUTPUT": str(work / "output"), "GITHUB_STEP_SUMMARY": str(work / "summary"),
            "GH_REPO": fixture.REPO, "PR": str(fixture.PR), "HEAD_SHA": head, "HEAD_FILES": "1", "GH_TOKEN": "t",
            "GITHUB_SERVER_URL": self.origin.server,
            "REVIEWS": reviews
            or fixture.reviews(*zip((one if isinstance(one, str) else one["head"] for one in before), range(41, 99))),
        }
        gh = fixture.FakeGh(self.origin, self.base, head)
        gh.kept = {run: one for run, one in enumerate(before, 41) if not isinstance(one, str)}
        os.chdir(work)
        with mock.patch.dict(os.environ, env), mock.patch.object(self.ns, "gh_api", gh), redirect_stdout(StringIO()):
            self.assertEqual(self.ns.main(), 0)
            told = self.outputs(work)
            answers = work / "model-answer"
            for part in json.loads(told["parts"]):
                if part not in failed:
                    self.session(work, part, answer)
            shutil.copytree(work / "review-earlier", answers, dirs_exist_ok=True)
            return self.publish(work, told, answers, failed)

    def session(self, work, part, answer):
        """The job `review` of one part, on its own runner."""
        runner = Path(tempfile.mkdtemp(dir=self.tmp))
        shutil.copytree(work / "review-input", runner / "review-input")
        self.ns.parts_module.take(runner / "review-input", str(part))
        messages = [{"type": "result", "structured_output": answer(runner / "review-input")}]
        (runner / "session.json").write_text(json.dumps(messages))
        env = {
            "EXECUTION_FILE": str(runner / "session.json"), "RUNNER_TEMP": str(runner), "PART": str(part), "ATTEMPT": "1",
            "GITHUB_OUTPUT": str(runner / "output"),
        }
        with mock.patch.dict(os.environ, env):
            ci_review_answer.main()
        (work / "model-answer").mkdir(exist_ok=True)
        shutil.copy(runner / f"model-answer/{part}-1.json", work / "model-answer")

    def publish(self, work, told, answers, failed):
        posted = []
        post = mock.patch.object(ci_review_publish.shared, "post", lambda *bodies: posted.extend(bodies) or 0)
        env = {
            "PARTS": told["parts"], "INPUT_COMPLETE": told["complete"], "INPUT_CUT": told["cut"],
            "INPUT_REFUSED": told["refused"],
            "INPUT": "success", "SESSIONS": "failure" if failed else "success", "ATTEMPT": "1",
            "ANSWERS": str(answers), "RESULT": str(work / "result.json"),
            "RUN_URL": "https://github.com/o/r/actions/runs/7",
        }
        with mock.patch.dict(os.environ, env), post:
            self.assertEqual(ci_review_publish.main("post"), 0)
        return self.outputs(work).get("verdict"), "".join(posted), json.loads((work / "result.json").read_text())

    def test_a_blocker_of_the_first_review_is_answered_for_by_the_second(self):
        first = self.origin.commit({
            "src/lib.rs": "pub fn a() { panic!() }\n",
            "data.sql": "".join(f"insert {number:06d};\n" for number in range(60_000)),
        })

        def finds(given):
            names = (given / "part.txt").read_text().split()
            self.assertEqual(json.loads((given / "earlier.json").read_text()), [])
            blockers = [{"file": "src/lib.rs", "line": 1, "title": "it panics", "description": "traced"}]
            here = blockers if "src/lib.rs" in names else []
            return {"verdict": "block" if here else "approve", "summary": "read", "settled": [], "blockers": here, "notes": []}

        verdict, text, result = self.review(first, finds)
        self.assertEqual((verdict, len(result["blockers"])), ("block", 1))
        self.assertIn("- Part 2 of ", text)

        second = self.origin.commit({"src/lib.rs": "pub fn a() {}\n"})

        def settles(given):
            self.assertEqual((given / "part.txt").read_text(), "src/lib.rs\n")
            self.assertNotIn("+insert", (given / "part.diff").read_text())
            self.assertIn("+insert", (given / "pr.diff").read_text())
            earlier = json.loads((given / "earlier.json").read_text())
            self.assertEqual([one["title"] for one in earlier], ["it panics"])
            settled = [{"id": one["id"], "why": "the call is gone"} for one in earlier]
            return {"verdict": "approve", "summary": "read", "settled": settled, "blockers": [], "notes": []}

        verdict, text, result = self.review(second, settles, result)
        self.assertEqual({one["path"]: one["shown"] for one in result["files"]}, {"data.sql": True})
        left = {**result, "files": []}
        names = {"taken": fixture.named(41), "told": []}
        self.assertEqual((verdict, left), ("approve", {"attempts": [1], "head": second, "complete": True, "blockers": [], **names, "files": []}))
        self.assertIn("- `it panics`: `the call is gone`", text)

        verdict, _, _ = self.review(second, self.silent, {**result, "head": first, "blockers": [self.PANICS], "taken": []})
        self.assertEqual(verdict, "block", "a Blocker nobody answers for stays open")

    PANICS = {"file": "src/lib.rs", "line": 1, "title": "it panics", "description": "traced"}

    @staticmethod
    def silent(given):
        """The answer of a session that found nothing and settles nothing."""
        return {"verdict": "approve", "summary": "read", "settled": [], "blockers": [], "notes": []}

    def test_a_review_whose_answers_were_refused_hands_the_open_blockers_on(self):
        first = self.origin.commit({"src/lib.rs": "pub fn a() { panic!() }\n"})
        found = {"verdict": "block", "summary": "read", "settled": [], "blockers": [self.PANICS], "notes": []}
        _, _, result = self.review(first, lambda given: found)
        second = self.origin.commit({"src/other.rs": "pub fn b() {}\n"})
        verdict, _, again = self.review(second, lambda given: {"verdict": "maybe"}, result)
        self.assertEqual((verdict, again["complete"], again["blockers"]), (None, False, [self.PANICS]))
        third = self.origin.commit({"src/other.rs": "pub fn b() { a() }\n"})
        verdict, text, _ = self.review(third, self.silent, result, again)
        self.assertEqual(verdict, "block")
        self.assertIn("still open**\n\n1. `src/lib.rs:1` `it panics`", text)

    def test_a_part_whose_job_failed_loses_nothing_that_the_others_found(self):
        """Part 1 finds a Blocker and the job of part 2 fails: no verdict, no review counted, and the next one is given
        the Blocker."""
        first = self.origin.commit({
            "src/lib.rs": "pub fn a() { panic!() }\n",
            "zdata.sql": "".join(f"insert {number:06d};\n" for number in range(60_000)),
        })
        found = {"verdict": "block", "summary": "read", "settled": [], "blockers": [self.PANICS], "notes": []}
        verdict, text, result = self.review(first, lambda given: found, failed=(2,))
        self.assertEqual((verdict, result["complete"], result["blockers"]), (None, False, [self.PANICS]))
        self.assertIn("this review approves nothing", text)
        self.assertIn("1. `src/lib.rs:1` `it panics`", text)

        second = self.origin.commit({"src/other.rs": "pub fn b() {}\n"})
        head = {"sha": second, "ref": github.BRANCH, "repo": {"full_name": "o/r"}}
        jobs = {41: [github.session(1, 2), github.session(2, 2, "failure")]}
        budget = github.ci_review_budget
        said = budget.budget(
            github.FakeGitHub([github.pull(head=head)], [github.run(41, first)], jobs),
            budget.Asked("o/r", github.FILE, github.BRANCH, second, 99, 1),
        )
        self.assertEqual((said["skip"], said["round"]), ("false", 1), "it spends no round")
        verdict, text, result = self.review(second, self.silent, result, reviews=said["reviews"])
        self.assertEqual(verdict, "block")
        self.assertIn("still open**\n\n1. `src/lib.rs:1` `it panics`", text)
        self.assertEqual((result["complete"], result["taken"]), (True, fixture.named(41)))

    def test_a_review_that_kept_no_result_blocks_the_next_one_and_not_the_one_after(self):
        first = self.origin.commit({"src/lib.rs": "pub fn a() { 1 }\n"})
        second = self.origin.commit({"src/lib.rs": "pub fn a() { 2 }\n"})
        verdict, text, result = self.review(second, self.silent, first)
        self.assertEqual((verdict, result["complete"]), ("block", True))
        self.assertIn("actions/runs/41)", text)
        third = self.origin.commit({"src/lib.rs": "pub fn a() { 3 }\n"})
        verdict, _, _ = self.review(third, self.silent, first, result)
        self.assertEqual(verdict, "approve")

    def test_a_loss_blocks_until_a_review_that_is_published_says_it(self):
        heads = [self.origin.commit({"src/lib.rs": f"pub fn a() {{ {number} }}\n"}) for number in range(4)]
        # The result of run 41 is lost. The answers of run 42, which was told so, are refused.
        _, text, refused = self.review(heads[1], lambda given: {"verdict": "maybe"}, heads[0])
        self.assertNotIn("actions/runs/41", text)
        verdict, text, result = self.review(heads[2], self.silent, heads[0], refused)
        self.assertEqual(verdict, "block")
        self.assertIn("actions/runs/41)", text)
        verdict, _, _ = self.review(heads[3], self.silent, heads[0], refused, result)
        self.assertEqual(verdict, "approve")

    def test_what_main_brought_and_the_branch_reverts_reaches_a_session(self):
        first = self.origin.commit({"src/lib.rs": "pub fn a() { 1 }\n"})
        verdict, _, result = self.review(first, self.silent)
        self.assertEqual(verdict, "approve")
        self.origin.git("branch", "feature")
        self.origin.git("checkout", "--quiet", "--detach", self.base)
        self.base = self.origin.commit({"src/check.rs": "deny();\n"})
        self.origin.git("checkout", "--quiet", "feature")
        self.origin.git("merge", "--quiet", "--no-edit", "--strategy=ours", self.base)
        head = self.origin.publish()
        seen = []

        def reads(given):
            seen.append((given / "part.diff").read_text())
            return self.silent(given)

        self.review(head, reads, result)
        self.assertIn("-deny();\n", "".join(seen))


if __name__ == "__main__":
    unittest.main()
