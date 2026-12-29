"""A merge that waits ends the resolver green, with a notice (ADR-1128)."""

import contextlib
import io
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
import unittest.mock

import yaml

ROOT = Path(__file__).resolve().parents[2]
ENGINE = ROOT / ".github/workflows/pipeline-post-merge.yml"
sys.path.insert(0, str(ROOT / "scripts"))
import ci_resolver  # noqa: E402
from ci_decisions import section_of  # noqa: E402
from ci_github import PostMergeError  # noqa: E402
from ci_steps import WORDS, Held, step  # noqa: E402


def run_main(outcome):
    """Exit code, stdout, stderr and outputs of main() when resolve() ends in outcome."""

    def resolve(*_):
        if isinstance(outcome, Exception):
            raise outcome
        return outcome

    with tempfile.TemporaryDirectory() as tmp:
        event, output = Path(tmp) / "event.json", Path(tmp) / "output"
        event.write_text(json.dumps({}))
        output.write_text("")
        env = {
            "GITHUB_EVENT_NAME": "workflow_run",
            "GITHUB_EVENT_PATH": str(event),
            "GITHUB_REPOSITORY": "o/r",
            "GITHUB_RUN_ID": "77",
            "GITHUB_RUN_ATTEMPT": "1",
            "GH_TOKEN": "t",
            "GITHUB_OUTPUT": str(output),
        }
        out, err = io.StringIO(), io.StringIO()
        with (
            unittest.mock.patch.dict(os.environ, env),
            unittest.mock.patch.object(ci_resolver, "resolve", resolve),
            contextlib.redirect_stdout(out),
            contextlib.redirect_stderr(err),
        ):
            code = ci_resolver.main()
        return code, out.getvalue(), err.getvalue(), output.read_text()


def stopped(program, section, answer, about=""):
    """What a step raises for the first line of its table that gives this answer."""
    facts, lines = section_of(program, section)
    cells = next(cells for cells, said in lines if said == answer)
    try:
        step(program, section, about=about, **dict(zip(facts, cells)))
    except PostMergeError as exc:
        return exc
    raise AssertionError(f"{program} {section}: {answer} stops nothing")


ANSWERS = [(*place, answer) for place in WORDS for answer in WORDS[place]]


class HeldMergeTests(unittest.TestCase):
    def test_a_waiting_merge_is_green_and_writes_no_output(self):
        waits = [place for place in ANSWERS if place[2].startswith("hold_")]
        # The merges that wait: for the Pipeline (three reasons), for one that says its pull request, for the end of one
        # that does not, for another end than one that failed, for a newer head, for a review and its verdict (seven
        # reasons), for a thread, for a merge without conflict, for a run with main and by its judges (four reasons),
        # for the owner, or for a pull request that is closed, a draft, or held by its title or a label (three reasons).
        self.assertEqual(len(waits), 24)
        for place in waits:
            with self.subTest(place=place):
                held = stopped(*place, about="x")
                code, out, err, outputs = run_main(held)
                self.assertEqual(code, 0)
                self.assertIn(f"::notice title=Merge not made::{held}", out)
                self.assertEqual((err, outputs), ("", ""))

    def test_a_refusal_is_red(self):
        for place in ANSWERS:
            if place[2].startswith("refuse_"):
                with self.subTest(place=place):
                    refused = stopped(*place, about="unit")
                    code, out, err, outputs = run_main(refused)
                    self.assertEqual((code, out, outputs), (1, "", ""))
                    self.assertIn(f"post-merge: {refused}", err)

    def test_every_answer_that_a_table_gives_a_step_has_its_words(self):
        for place, words in WORDS.items():
            with self.subTest(place=place):
                answers = {answer for _, answer in section_of(*place).lines}
                self.assertEqual(answers, {"pass", *words})

    def test_a_path_in_the_reason_cannot_start_a_workflow_command(self):
        about = "1 open review thread(s): a%\n::add-mask::b:3"
        code, out, _, _ = run_main(stopped("merge_gate", "settlement", "hold_open_thread", about))
        self.assertEqual((code, out.count("\n")), (0, 1))
        self.assertIn("a%25%0A::add-mask::b:3", out)

    def test_any_other_error_still_fails(self):
        for error in (PostMergeError("GitHub did not confirm a completed merge"), LookupError("no line"), OSError("x")):
            with self.subTest(error=error):
                self.assertNotIsInstance(error, Held)
                code, _, err, outputs = run_main(error)
                self.assertEqual((code, outputs), (1, ""))
                self.assertIn(f"post-merge: {error}", err)

    def test_a_reason_is_one_line_of_the_log_whatever_it_quotes(self):
        # A line that starts with `::` is a command of the runner, on either stream.
        quoted = "a\n::set-output name=run_tests::true\r\n::add-mask::b%0A"
        said = "a%0A::set-output name=run_tests::true%0D%0A::add-mask::b%250A"
        _, out, _, _ = run_main(Held(f"merge held: {quoted}"))
        self.assertEqual(out, f"::notice title=Merge not made::merge held: {said}\n")
        _, _, err, _ = run_main(PostMergeError(quoted))
        self.assertEqual(err, f"post-merge: {said}\n")

    def test_a_merge_still_writes_its_outputs(self):
        result = {
            "tested_sha": "c" * 40,
            "run_tests": "true",
            "pr_number": "7",
            "reason": "x",
        }
        code, _, _, outputs = run_main(result)
        self.assertEqual(code, 0)
        self.assertIn("pr_number=7\n", outputs)

    def test_no_job_runs_after_a_waiting_resolver(self):
        text = ENGINE.read_text()
        closer = text.split("\n  close-issues:\n", 1)[1].split("\n    runs-on:", 1)[0]
        self.assertIn("needs.resolve.outputs.pr_number != ''", closer)
        contract = text.split("\n  contract:\n", 1)[1].split("\n    runs-on:", 1)[0]
        self.assertIn("needs.resolve.outputs.run_tests == 'true'", contract)

    def test_one_merge_at_a_time_and_none_is_dropped(self):
        # Each completion starts a run of its own, so two can be ready to merge at once. A group without `queue: max`
        # keeps one that waits and cancels it when another comes.
        jobs = yaml.safe_load(ENGINE.read_text())["jobs"]
        self.assertEqual(jobs["resolve"]["concurrency"], {"group": "merge-into-main", "queue": "max"})
        merging = [name for name, job in jobs.items() if "ci_resolver" in json.dumps(job)]
        self.assertEqual(merging, ["resolve"])
        # A merge that waited reads the rules that the others gave main, not those of the event that started its run.
        self.assertEqual(jobs["resolve"]["steps"][0]["with"]["ref"], "refs/heads/main")


if __name__ == "__main__":
    unittest.main()
