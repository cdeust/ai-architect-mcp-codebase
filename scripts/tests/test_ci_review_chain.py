"""Two reviews of one pull request, end to end without a model: what each step writes is what the next one reads.

The input, the parts, the answer of a session, the publisher and the result for the next review run as the jobs of
claude-review.yml run them, in directories laid out as their artifacts are (ADR-0064). The answers of the sessions are
the only thing made here.
"""

from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
import json
import os
import runpy
import shutil
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import review_input_fixture as fixture  # noqa: E402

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

    def review(self, head, answer, last=None):
        """One run of the workflow. `answer` is given the directory a session reads, and returns its review."""
        work = Path(tempfile.mkdtemp(dir=self.tmp))
        env = {
            "RUNNER_TEMP": str(work), "GITHUB_OUTPUT": str(work / "output"), "GITHUB_STEP_SUMMARY": str(work / "summary"),
            "GH_REPO": fixture.REPO, "PR": str(fixture.PR), "HEAD_SHA": head, "HEAD_FILES": "1", "GH_TOKEN": "t",
            "GITHUB_SERVER_URL": self.origin.server, "REVIEWED_SHA": last["head"] if last else "",
            "REVIEWED_RUN": str(fixture.REVIEW_RUN) if last else "",
        }
        gh = fixture.FakeGh(self.origin, self.base, head)
        gh.result = last
        os.chdir(work)
        with mock.patch.dict(os.environ, env), mock.patch.object(self.ns, "gh_api", gh), redirect_stdout(StringIO()):
            self.assertEqual(self.ns.main(), 0)
            told = self.outputs(work)
            answers = work / "model-answer"
            for part in json.loads(told["parts"]):
                self.session(work, part, answer)
            shutil.copy(work / "review-earlier/earlier.json", answers)
            return self.publish(work, told, answers)

    def session(self, work, part, answer):
        """The job `review` of one part, on its own runner."""
        runner = Path(tempfile.mkdtemp(dir=self.tmp))
        shutil.copytree(work / "review-input", runner / "review-input")
        self.ns.parts_module.take(runner / "review-input", str(part))
        messages = [{"type": "result", "structured_output": answer(runner / "review-input")}]
        (runner / "session.json").write_text(json.dumps(messages))
        env = {
            "EXECUTION_FILE": str(runner / "session.json"), "RUNNER_TEMP": str(runner), "PART": str(part),
            "GITHUB_OUTPUT": str(runner / "output"),
        }
        runpy.run_path(str(ROOT / ".github/claude/answer.py"), run_name="answer_chain")["main"](env)
        (work / "model-answer").mkdir(exist_ok=True)
        shutil.copy(runner / f"model-answer/{part}.json", work / "model-answer")

    def publish(self, work, told, answers):
        publisher = runpy.run_path(str(ROOT / ".github/claude-review/publish.py"), run_name="publish_chain")
        posted = []
        publisher["shared"].post = lambda *bodies: posted.extend(bodies) or 0
        env = {
            "PARTS": told["parts"], "INPUT_COMPLETE": told["complete"], "INPUT_CUT": told["cut"],
            "INPUT_REFUSED": told["refused"], "ANSWERS": str(answers), "RESULT": str(work / "result.json"),
            "RUN_URL": "https://github.com/o/r/actions/runs/7",
        }
        with mock.patch.dict(os.environ, env):
            self.assertEqual(publisher["main"](["post"]), 0)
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

        verdict, text, result = self.review(second, settles, last=result)
        self.assertEqual((verdict, result), ("approve", {"head": second, "complete": True, "blockers": []}))
        self.assertIn("- `it panics`: `the call is gone`", text)

        def silent(given):
            return {"verdict": "approve", "summary": "read", "settled": [], "blockers": [], "notes": []}

        verdict, _, _ = self.review(second, silent, last={**result, "head": first, "blockers": [
            {"file": "src/lib.rs", "line": 1, "title": "it panics", "description": "traced"}]})
        self.assertEqual(verdict, "block", "a Blocker nobody answers for stays open")


if __name__ == "__main__":
    unittest.main()
