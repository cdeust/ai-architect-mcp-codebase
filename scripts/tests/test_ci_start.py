"""No new file of the repository answers for a module that a judge loads (ADR-0062, point 22).

Files are planted beside the programs that judge, and in the working directory, under every name that Python would take
in the place of what they load. Each says that it ran. The programs are those of the workflows, started as they start
them."""

import ast
import os
from pathlib import Path
import py_compile
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(ROOT / "scripts/tests")]
import ci_judges  # noqa: E402
import judge_files  # noqa: E402

RAN = 'import os\nwith open(os.environ["PLANTED"], "a") as ran:\n    ran.write(__name__ + "\\n")\n'
# The job that pushes the tags has these files in a folder that the job before it gave it.
START = re.compile(r'python3 -I (?:"\$RUNNER_TEMP/programs/)?scripts/ci_start\.py"? (?:"\$\S+/)?(scripts/\w+\.py)')
INLINE = re.compile(r"python3(?: -\S+)*(?: -)?(?: [^\n]*?)?<<-?\s*[\"']?\w")
# What each program needs to come to its own end, and what it says there. None has what it needs to ask GitHub: the
# resolver has no event, the programs of the reviews no pull request.
ENDS = {
    "scripts/ci_resolver.py": ({}, 1, "post-merge: resolver requires workflow_run"),
    "scripts/ci_admission.py": ({"NEEDS": "{}"}, 1, "refused: "),
    "scripts/ci_close_issues.py": ({}, 1, "GH_TOKEN is required"),
    "scripts/ci_platforms.py": ({"EVENT_NAME": "push"}, 0, "platforms: ubuntu-latest, macos-latest, windows-latest"),
    "scripts/ci_close_issues.py": ({}, 1, "GH_TOKEN is required"),
    "scripts/ci_release_tags.py": ({}, 1, "'RELEASE_TAGS'"),
    "scripts/ci_silence.py": ({}, 2, "usage: ci_silence.py COMMAND [ARGUMENT...]"),
    "scripts/ci_review_budget.py": ({"REVIEW_FILE": "none"}, 1, "REVIEW_FILE names no review"),
    "scripts/ci_review_input.py": ({"RUNNER_TEMP": "/none"}, 1, "GITHUB_OUTPUT is outside RUNNER_TEMP"),
    "scripts/ci_review_parts.py": ({}, 1, "usage: ci_review_parts.py take <part>"),
    "scripts/ci_review_answer.py": (
        {"EXECUTION_FILE": "ci.json", "RUNNER_TEMP": ".", "PART": "1", "ATTEMPT": "1"},
        0,
        "the session gave no structured output",
    ),
    "scripts/ci_review_publish.py": ({}, 2, "usage: ci_review_publish.py post"),
    "scripts/ci_review_security.py": ({}, 2, "usage: ci_review_security.py render | post"),
    "scripts/ci_job_retry.py": ({}, 1, "KeyError: 'GH_REPO'"),
    "scripts/ci_session_failure.py": ({}, 0, "::notice title=Claude session failure::UNAVAILABLE"),
    "scripts/ci_tested_binary.py": ({}, 1, "exit status 128"),
}
# The programs that need no other script of the folder start by their file. This is what each says at its own end, with
# the arguments that a workflow gives it.
ALONE = {
    "scripts/ci_contract.py": ({"GITHUB_WORKSPACE": "."}, 1, "low_risk_files: missing"),
    "scripts/ci_coverage.py": ({}, 2, "coverage.xml: no such file"),
}
BY_FILE = re.compile(r"python3 -I (scripts/(?!ci_start\b)ci_\w+\.py)[^\n]*")
ARGUMENTS = {"scripts/ci_platforms.py": ["."], "scripts/ci_tested_binary.py": ["ubuntu-latest", "binary"]}


def commands(path):
    """What a workflow or a shell script starts, without the comments."""
    if path.endswith(".sh"):
        texts = [(ROOT / path).read_text()]
    else:
        texts = [text for text in judge_files.strings(judge_files.workflow(path)[0]) if "python3" in text]
    return ["\n".join(line for line in text.splitlines() if not line.lstrip().startswith("#")) for text in texts]


def imported(program):
    names = {
        alias.name for node in ast.walk(ast.parse(program)) if isinstance(node, ast.Import) for alias in node.names
    }
    return names | {node.module for node in ast.walk(ast.parse(program)) if isinstance(node, ast.ImportFrom)}


# The workflows, and the shell scripts that they start.
FILES = [path for path in sorted(judge_files.tracked()) if re.match(r"\.github/workflows/|scripts/.*\.sh$", path)]


class Planted(unittest.TestCase):
    def setUp(self):
        self.folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        for folder in ("scripts", ".github"):
            shutil.copytree(ROOT / folder, self.folder / folder, ignore=shutil.ignore_patterns("tests", "__pycache__"))
        (self.folder / "ci.json").write_text("{}")

    def plant(self, *paths):
        for path in paths:
            file = self.folder / path
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text(RAN)

    def compiled(self, name):
        """A compiled file beside a script, which says that nobody has to compare the two."""
        source, cached = self.folder / "planted.py", f"scripts/__pycache__/{name}.{sys.implementation.cache_tag}.pyc"
        source.write_text(RAN)
        unchecked = py_compile.PycInvalidationMode.UNCHECKED_HASH
        py_compile.compile(str(source), str(self.folder / cached), invalidation_mode=unchecked)

    def run_here(self, *command, **env):
        """How a command ends, what it says, and the planted files that ran."""
        ran = self.folder / "ran"
        ran.unlink(missing_ok=True)
        given = {"PATH": os.environ["PATH"], "PLANTED": str(ran)}
        given |= {"GITHUB_OUTPUT": os.devnull, "GITHUB_STEP_SUMMARY": os.devnull}
        done = subprocess.run(command, cwd=self.folder, env=given | env, capture_output=True, text=True)
        return done.returncode, done.stdout + done.stderr, ran.read_text().split() if ran.exists() else []


class ProgramTests(Planted):
    def test_no_planted_file_runs_in_a_program_of_the_merge(self):
        started = {name for path in FILES for text in commands(path) for name in START.findall(text)}
        self.assertEqual(started, {*ENDS})
        judges = [Path(name).stem for name in judge_files.tracked() if re.match(r"scripts/(?:ci|proof)_\w+\.py$", name)]
        self.plant("scripts/msvcrt.py", "scripts/json.py", "scripts/subprocess.py", "json.py", "ci_git.py")
        self.plant(*(f"scripts/{name}/__init__.py" for name in judges))
        for name in judges:
            self.compiled(name)
        for program, (env, code, says) in ENDS.items():
            with self.subTest(program):
                command = ["python3", "-I", "scripts/ci_start.py", program, *ARGUMENTS.get(program, [])]
                ended, said, ran = self.run_here(*command, **env)
                self.assertEqual((ended, ran), (code, []), said)
                self.assertIn(says, said)

    def test_each_kind_of_planted_file_runs_when_the_folder_is_on_the_path(self):
        """What the test above is held against: these files do answer where Python looks at the folder."""
        ask = "import sys; sys.path.append('scripts'); import subprocess, ci_steps"
        for plant, name in (
            (lambda: self.plant("scripts/msvcrt.py"), "msvcrt"),
            (lambda: self.compiled("ci_steps"), "ci_steps"),
            (lambda: self.plant("scripts/ci_steps/__init__.py"), "ci_steps"),
        ):
            plant()
            self.assertIn(name, self.run_here("python3", "-I", "-c", ask)[2])
            for made in ("scripts/msvcrt.py", "scripts/__pycache__"):
                path = self.folder / made
                shutil.rmtree(path) if path.is_dir() else path.unlink(missing_ok=True)

    def test_a_judge_that_is_not_there_is_named(self):
        ended, said, _ = self.run_here("python3", "-I", "scripts/ci_start.py", "scripts/ci_none.py")
        self.assertEqual(ended, 1)
        self.assertIn("No module named 'ci_none'", said)
        self.plant("scripts/other.py")
        self.assertEqual(self.run_here("python3", "-I", "scripts/ci_start.py", "scripts/other.py")[2], [])


class CommandTests(Planted):
    def test_no_planted_file_runs_in_a_program_that_a_workflow_starts_by_its_file(self):
        flows = [path for path in FILES if path.startswith(judge_files.WORKFLOWS)]
        started = {found[1]: found[0] for path in flows for text in commands(path) for found in BY_FILE.finditer(text)}
        self.assertEqual(started.keys(), ALONE.keys())
        for program, (env, code, says) in ALONE.items():
            names = {name.split(".")[0] for name in imported((ROOT / program).read_text())} - {"__future__"}
            self.plant(*(f"{folder}{name}.py" for name in {*names, "msvcrt"} for folder in ("", "scripts/")))
            self.compiled(Path(program).stem)
            with self.subTest(program):
                ended, said, ran = self.run_here("bash", "-c", started[program], **env)
                self.assertEqual((ended, ran), (code, []), said)
                self.assertIn(says, said)
                self.assertTrue(self.run_here("python3", program)[2], "what the start above is held against")

    def test_no_workflow_and_no_shell_script_holds_a_program_in_its_text(self):
        # A program is a file of scripts/, where its tests load it (CONTRIBUTING.md, 4.1).
        self.assertEqual([path for path in FILES for text in commands(path) if INLINE.search(text)], [])

    def test_python_is_always_isolated_where_it_judges_or_is_given_its_program(self):
        for path in FILES:
            for text in commands(path):
                for options in re.findall(r"(?<![\w/.-])python3 ([^\n]*)", text):
                    judges = ci_judges.is_a_judge(path) and not options.startswith(("-m pip", "--version"))
                    if judges or re.match(r"(?:-\w+ )*-c? ", options):
                        with self.subTest(path, options=options[:60]):
                            self.assertRegex(options, r"\A-I ")

    def test_the_guard_against_a_comparison_with_main_loads_no_file_beside_it(self):
        guard = "scripts/tests/test_no_main_comparison.py"
        started = [line for path in FILES for text in commands(path) for line in text.splitlines() if guard in line]
        self.assertEqual({*started}, {f"python3 -I {guard} -v"})
        (self.folder / guard).parent.mkdir()
        shutil.copy(ROOT / guard, self.folder / guard)
        beside = [f"scripts/tests/{name}.py" for name in ("unittest", "argparse", "pathlib", "re", "msvcrt")]
        self.plant(*beside, "unittest.py", "scripts/unittest.py")
        ended, said, ran = self.run_here(*started[0].split())
        self.assertEqual((ended, ran), (0, []), said)
        self.assertRegex(said, r"Ran [1-9]\d* tests? ")
        name = Path(guard).name
        discovered = self.run_here("python3", "-I", "-m", "unittest", "discover", "-s", "scripts/tests", "-p", name)
        self.assertTrue(discovered[2], "what the start above is held against: discovery looks beside the test first")

    def test_the_command_that_is_looked_for_is_found_in_every_form(self):
        for command in (
            "python3 - <<'PY'",
            "python3 -I - \"$A\" --b <<'CLOSE'",
            "python3 -I -u - a.xml --min 90 <<'PY' > out",
            "x=$(python3 <<-PY",
        ):
            with self.subTest(command):
                self.assertTrue(INLINE.search(f"{command}\nimport json\n"))
        for command in ("python3 -I a.py", "python3 -I -c 'print(1)'\ncat <<'EOF'", "python3 -I a.py <<< \"$a\""):
            with self.subTest(command):
                self.assertFalse(INLINE.search(command))


if __name__ == "__main__":
    unittest.main()
