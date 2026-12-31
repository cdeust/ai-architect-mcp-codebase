"""A code file has 500 lines at most, wherever it is, and nothing but a test may have more (CONTRIBUTING.md §4.1)."""

import contextlib
import io
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import check_file_lengths as check  # noqa: E402

FULL = "a\n" * 500
LONG = FULL + "a\n"


class FileLengthTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.repository = Path(folder.name)
        subprocess.run(["git", "init", "-q", folder.name], check=True)

    def write(self, name, text):
        path = self.repository / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)

    def add(self, files):
        for name, text in files.items():
            self.write(name, text)
            subprocess.run(["git", "-C", str(self.repository), "add", "-f", "--", name], check=True)

    def check(self):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = check.main([str(self.repository)])
        return code, out.getvalue(), err.getvalue()

    def refused(self, *names):
        """The check fails, and names these files with nothing else."""
        code, out, err = self.check()
        self.assertEqual((code, out), (1, ""))
        self.assertEqual([line.split("'")[1] for line in err.splitlines()], sorted(names))
        return err

    def passes(self, count):
        code, out, err = self.check()
        self.assertEqual((code, err), (0, ""))
        self.assertIn(f"each of the {count} code files ", out)

    def test_the_limit_itself_is_allowed_and_one_line_more_is_not(self):
        self.add({f"src/full{end}": FULL for end in check.CODE})
        self.passes(len(check.CODE))
        self.add({f"src/long{end}": LONG for end in check.CODE})
        said = self.refused(*(f"src/long{end}" for end in check.CODE))
        self.assertIn("'src/long.rs' has 501 lines, a code file 500 at most (CONTRIBUTING.md §4.1)\n", said)

    def test_a_last_line_without_its_end_counts(self):
        self.add({"a.py": FULL.removesuffix("\n")})
        self.passes(1)
        self.add({"a.py": FULL + "a"})
        self.refused("a.py")

    def test_a_file_is_found_in_a_folder_that_nobody_named(self):
        scripts = ("new/deep/er/a.py", ".github/run.sh", "tool.mjs", "a.CBL", "a.cs")
        names = ("top.rs", "a folder/é.rs", "specs/a.antt", "a/main.rt", "BUILD.bazel", "a.go", "a.ts", *scripts)
        self.add(dict.fromkeys(names, LONG))
        err = self.check()[2]
        self.assertEqual(len(err.splitlines()), len(names))
        self.assertIn("'a folder/\\xe9.rs'", err)

    def test_a_test_and_a_fixture_have_no_limit(self):
        names = ("tests/a.rs", "scripts/tests/b.py", "crates/x/tests/deep/c.rs", "src/d_tests.rs", "src/d/tests.rs")
        fixtures = ("tests/fixtures/e.java", "scripts/fixtures/f/g.py", "fixtures/h.unknown", "fuzz/corpus/i/2f76b08c")
        self.add(dict.fromkeys((*names, *fixtures), LONG) | {"src/a.rs": "a\n"})
        self.passes(1)

    def test_what_only_sounds_like_a_test_has_the_limit(self):
        names = ("src/contests.rs", "src/tests_of.rs", "src/latests/a.rs", "test_shards/b.py", "fixtures.rs", "tests")
        names += ("corpus/a", "src/fuzz/corpus/b.rs", "fuzz/c.rs")
        self.add(dict.fromkeys(names, "#!/bin/sh\n" + LONG))
        self.refused(*names)

    def test_what_no_module_divides_has_no_limit(self):
        names = [f"docs/a{kind}" if kind[0] == "." else f"docs/{kind}" for kind in check.OTHER]
        names += ["LICENSE", ".gitignore", "deep/er/.gitkeep"]
        self.add(dict.fromkeys(names, LONG) | {"src/a.rs": "a\n"})
        self.passes(1)

    def test_what_begins_as_a_script_is_code_whatever_its_name(self):
        names = ("bin/run", "LICENSE", "docs/a.txt", ".gitignore")
        self.add(dict.fromkeys(names, "#!/usr/bin/env bash\n"))
        self.passes(len(names))
        self.add(dict.fromkeys(names, "#!/usr/bin/env bash\n" + FULL))
        self.assertIn("'bin/run' has 501 lines", self.refused(*names))

    def test_a_kind_that_nobody_classified_is_refused_however_short_the_file(self):
        kinds = {"src/a.zig": ".zig", "Makefile": "Makefile", "src/Dockerfile": "Dockerfile", "home/.bashrc": ".bashrc"}
        self.add(dict.fromkeys(kinds, "a\n") | {"src/a.rs": "a\n"})
        said = self.refused(*kinds)
        for kind in kinds.values():
            self.assertIn(f"say in check_file_lengths.py whether '{kind}' is code\n", said)

    def test_a_script_that_does_not_begin_as_one_is_refused_and_not_passed_over(self):
        # The system would not start these two as scripts either: `#!` has to be its first two bytes.
        self.add({"src/a.rs": "a\n", "bin/marked": "\ufeff#!/bin/sh\n" + LONG, "bin/late": "\n#!/bin/sh\n" + LONG})
        self.refused("bin/marked", "bin/late")

    def workflow(self, *lengths, name=".github/workflows/w.yml", key="run"):
        """A file whose steps run programs of these lengths."""
        steps = []
        for number, length in enumerate(lengths):
            program = "true\n" * length
            given = {"run": program} if key == "run" else {"uses": "actions/github-script@v1", "with": {key: program}}
            steps.append({"name": f"Step {number}", **given})
        self.add({name: yaml.safe_dump({"jobs": {"a": {"steps": steps}, "b": {"steps": []}}}), "src/a.rs": "a\n"})

    def test_a_step_has_the_length_of_a_function_at_most(self):
        flow = ".github/workflows/w"
        for key, name in (("run", f"{flow}.yml"), ("run", "any/action.yaml"), ("script", f"{flow}.yaml")):
            with self.subTest(key, name=name):
                self.workflow(50, 1, name=name, key=key)
                self.passes(1)
                self.workflow(1, 51, name=name, key=key)
                said = f"'{name}': the step 'Step 1' runs 51 lines, 50 at most (CONTRIBUTING.md §4.2)"
                self.assertIn(said, self.refused(name))
                self.workflow(1, name=name)

    def test_the_steps_of_a_file_have_the_length_of_a_code_file_at_most(self):
        self.workflow(*[50] * 10)
        self.passes(1)
        self.workflow(*[50] * 10, 1)
        said = self.refused(".github/workflows/w.yml")
        self.assertIn("its steps run 501 lines, 500 at most (CONTRIBUTING.md §4.1)", said)

    def test_what_a_workflow_sets_has_no_limit_and_what_no_workflow_is_runs_nothing(self):
        settings = "".join(f"  job{number}:\n    runs-on: x\n" for number in range(400))
        shell = "defaults:\n  run:\n    shell: bash\n"
        self.add({".github/workflows/w.yml": f"{shell}jobs:\n{settings}", ".github/ISSUE_TEMPLATE/empty.yml": ""})
        self.workflow(501, name="docs/run.yml")
        self.passes(1)

    def test_only_what_git_tracks_and_what_is_there_is_read(self):
        self.add({"src/a.rs": "a\n", "src/gone.rs": LONG, "src/b_tests.rs": LONG})
        (self.repository / "src/gone.rs").unlink()
        self.write("target/generated.rs", LONG)
        # A link has the length of a path. What it leads to is looked at by its own name.
        (self.repository / "src/link.rs").symlink_to("b_tests.rs")
        subprocess.run(["git", "-C", str(self.repository), "add", "src/link.rs"], check=True)
        self.passes(1)

    def test_a_check_that_looks_at_nothing_does_not_pass(self):
        self.add({"README.md": "a\n"})
        self.assertEqual(self.check(), (1, "", "no code file is tracked there, so nothing was looked at\n"))

    def test_a_folder_that_is_no_repository_and_a_wrong_call_do_not_pass(self):
        with tempfile.TemporaryDirectory() as folder, self.assertRaises(subprocess.CalledProcessError):
            check.look(Path(folder))
        with contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(check.main(["a", "b"]), 2)

    def test_no_kind_of_file_is_both(self):
        self.assertEqual(check.CODE & check.OTHER, set())


if __name__ == "__main__":
    unittest.main()
