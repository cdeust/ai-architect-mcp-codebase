"""A pull request that only changes documentation runs environment and install on
Linux alone, and the resolver accepts that matrix only when it finds the same
thing from the default branch's ci.json (Cortex ADR-1133)."""

import base64
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest import mock

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts"), str(ROOT / "scripts/tests")]
import ci_merge_policy  # noqa: E402
import ci_platforms  # noqa: E402
import ci_resolver  # noqa: E402
from ci_pipeline_run import validate_jobs  # noqa: E402
from ci_steps import Held  # noqa: E402
from proved_commits import CODE, FILES, PAGE, Commits, StillMain, changed, git  # noqa: E402

WORKFLOWS = ROOT / ".github/workflows"
REPO = "owner/any-repository"
# source: the matrix of the environment and install jobs before ADR-1133.
ALL = ["ubuntu-latest", "macos-latest", "windows-latest"]
LINUX = ALL[:1]
FIRST = ci_resolver.Attempt("77", 1)
DOCS = ["docs/", "wiki/", "CHANGELOG.md"]


def select(event, docs, changed):
    systems, reason = ci_platforms.select(event, docs, changed)
    return list(systems), reason


class FakeApi:
    """document: what the default branch's ci.json parses to."""

    def __init__(self, document):
        self.document, self.gets = document, []

    def request(self, method, path, body=None):
        self.gets.append((method, path))
        content = base64.b64encode(json.dumps(self.document).encode()).decode()
        return {"type": "file", "encoding": "base64", "content": content}


class SelectionTests(unittest.TestCase):
    def systems(self, *names, event="pull_request", docs=DOCS):
        return select(event, docs, lambda: names)[0]

    def test_a_documentation_only_pull_request_runs_linux_alone(self):
        self.assertEqual(
            self.systems("docs/a.md", "wiki/x/y.md", "CHANGELOG.md"), LINUX
        )

    def test_any_path_outside_the_list_keeps_the_three_systems(self):
        for names in (
            ("docs/a.md", "mcp_server/core/x.py"),
            ("docsx/a.md",),
            ("x/CHANGELOG.md",),
            ("CHANGELOG.md.bak",),
            ("ci.json",),
            (".github/workflows/pipeline.yml",),
            ("docs/what?.md",),
            ("docs/NUL.md",),
            ("docs/a.md ",),
            ("docs/a\nb.md",),
        ):
            with self.subTest(names=names):
                self.assertEqual(self.systems(*names), ALL)

    def test_a_rename_counts_under_both_of_its_names(self):
        for old, systems in ((CODE, ALL), (PAGE, LINUX)):
            with self.subTest(old):
                self.assertEqual(self.checked_out(brings={old: None, "docs/b.md": FILES[old]}), systems)

    def test_another_event_or_an_empty_list_keeps_the_three_systems(self):
        self.assertEqual(select("push", DOCS, self.fail)[0], ALL)
        self.assertEqual(select("pull_request", [], self.fail)[0], ALL)
        self.assertEqual(self.systems(), ALL)

    def checked_out(self, depth=2, **history):
        """The systems of the merge of a pull request with these changes, checked out with this many commits."""
        commits = Commits(**history)
        with tempfile.TemporaryDirectory() as root:
            git(root, "init", "--quiet")
            git(root, "fetch", "--quiet", f"--depth={depth}", f"file://{commits.bare}", commits.judged)
            git(root, "checkout", "--quiet", "FETCH_HEAD")
            systems, self.reason = select("pull_request", ["docs/"], lambda: ci_platforms.changed_in(root))
        return systems

    def test_what_a_pull_request_changes_is_read_from_the_commit_that_is_tested(self):
        # Main moved since the pull request left it, and that is no change of the pull request.
        self.assertEqual(self.checked_out(brings=changed(PAGE), before=[changed(CODE)]), LINUX)
        self.assertEqual(self.checked_out(brings=changed(PAGE, CODE)), ALL)

    def test_every_path_is_read_however_many_there_are(self):
        # source: "Responses include a maximum of 3000 files", the list of GitHub that this does not read.
        many = {f"docs/{index % 60}/{index}.md": "a\n" for index in range(3001)}
        self.assertEqual(self.checked_out(brings=many), LINUX)
        self.assertIn("3001 changed paths", self.reason)
        self.assertEqual(self.checked_out(brings={**many, "src/main.rs": "a\n"}), ALL)

    def test_a_checkout_without_the_parents_keeps_the_three_systems(self):
        self.assertEqual(self.checked_out(depth=1, brings=changed(PAGE)), ALL)
        self.assertEqual(self.reason, ci_platforms.NOT_SAID)

    def test_the_reason_never_quotes_a_path(self):
        # A file name can hold a line break followed by a workflow command.
        evil = "src/x\n::add-mask::y"
        reason = select("pull_request", DOCS, lambda: [evil])[1]
        self.assertNotIn("add-mask", reason)

    def test_the_step_exports_the_matrix_as_json(self):
        with tempfile.TemporaryDirectory() as root:
            Path(root, "ci.json").write_text(json.dumps({"docs_paths": DOCS}))
            output = Path(root, "out")
            env = {"EVENT_NAME": "push", "GITHUB_OUTPUT": str(output)}
            with mock.patch.dict(os.environ, env):
                self.assertEqual(ci_platforms.main(root), 0)
            self.assertEqual(output.read_text(), f"platforms={json.dumps(ALL)}\n")


def jobs(environment, install, conclusion="success"):
    names = ["contract", "unit", "regression", "proof / proof", "e2e", "merge"]
    names += [f"environment ({runner})" for runner in environment]
    names += [f"install ({runner})" for runner in install]
    return [
        {"name": name, "status": "completed", "conclusion": conclusion}
        for name in names
    ]


class ResolverTests(unittest.TestCase):
    def setUp(self):
        self.ns = vars(ci_resolver)
        self.pr = {"number": 7, "merged": False, "head": {"ref": "feat/x", "sha": "a" * 40}, "base": {"ref": "main"}}

    def only_docs(self, document, *files):
        return self.ns["_documentation_only"](files, REPO, FakeApi(document))

    def test_the_three_systems_are_all_systems(self):
        self.assertIs(validate_jobs(jobs(ALL, ALL)), True)

    def test_linux_alone_on_both_jobs_is_not_all_systems(self):
        self.assertIs(validate_jobs(jobs(LINUX, LINUX)), False)

    def test_any_other_matrix_is_refused(self):
        two, mac, why = ALL[:2], ALL[1:2], "source merge gate requires the exact {} matrix"
        unlike = "source merge gate requires the same environment and install matrices"
        for environment, install, said in (
            (two, two, why.format("environment")), (mac, mac, why.format("environment")),
            ([], [], why.format("environment")), (two, ALL, why.format("environment")),
            (ALL, two, why.format("install")), (LINUX, ALL, unlike), (ALL, LINUX, unlike),
        ):  # fmt: skip
            with self.subTest(environment=environment, install=install):
                with self.assertRaisesRegex(self.ns["PostMergeError"], f"^{said}$"):
                    validate_jobs(jobs(environment, install))

    def test_the_linux_leg_of_a_reduced_matrix_must_have_succeeded(self):
        with self.assertRaises(self.ns["PostMergeError"]):
            validate_jobs(jobs(LINUX, LINUX, conclusion="failure"))

    def test_the_paths_come_from_the_default_branch_ci_json(self):
        api = FakeApi({"docs_paths": DOCS})
        self.assertTrue(self.ns["_documentation_only"](("docs/a.md",), REPO, api))
        # No `ref`: the contents API then reads the default branch.
        self.assertEqual(api.gets, [("GET", f"/repos/{REPO}/contents/ci.json")])

    def test_a_code_change_or_a_missing_key_is_not_documentation_only(self):
        self.assertFalse(self.only_docs({"docs_paths": DOCS}, "docs/a.md", "ci.json"))
        self.assertFalse(self.only_docs({"docs_paths": DOCS}))
        self.assertFalse(self.only_docs({}, "docs/a.md"))
        self.assertFalse(self.only_docs({"docs_paths": DOCS}, "docs/what?.md"))

    def test_a_malformed_list_fails_the_resolver(self):
        for listed in (
            "docs/",
            [".github/"],
            ["/x/"],
            ["a/../b/"],
            ["ci.json"],
            [""],
            [7],
        ):
            with self.subTest(listed=listed):
                with self.assertRaises(self.ns["PostMergeError"]) as caught:
                    self.only_docs({"docs_paths": listed}, "docs/a.md")
                self.assertIn("must be a list of paths", str(caught.exception))

    def resolve(self, all_systems, documentation):
        """resolve() with its GitHub reads replaced; merged records a merge."""
        merged = []
        source = {"head_sha": "a" * 40, "id": 5, "run_attempt": 1}
        woken = (source["head_sha"],), lambda _: True, False
        tested = mock.patch.object(ci_resolver.MergeResult, "was_tested", return_value=[])
        reads = mock.patch.multiple(
            ci_resolver,
            _woken_by=lambda event, repository, api: ci_resolver.Woken(*woken, api),
            _pull_requests=lambda *_: [{"number": 7, "merged_at": None, "head": {"sha": "a" * 40}}],
            _pr_identity=lambda *_: None,
            pipeline_of=lambda *_: (source, all_systems),
            _documentation_only=lambda *_: documentation,
            Git=StillMain,
            _let_in=StillMain.let_in,
            _no_open_thread=lambda *_: None,
            _open_for_merge=lambda _: None,
            _merge=lambda *_: merged.append(True) or (False, "b" * 40),
            _confirm_pr_merge=lambda *_: None,
        )
        with reads, tested:
            return ci_resolver.resolve({}, REPO, mock.Mock(request=lambda *_: self.pr), FIRST), merged

    def test_a_reduced_matrix_merges_only_a_documentation_only_pull_request(self):
        result, merged = self.resolve(all_systems=False, documentation=True)
        self.assertEqual((result["run_tests"], merged), ("true", [True]))
        with self.assertRaises(self.ns["PostMergeError"]) as caught:
            self.resolve(all_systems=False, documentation=False)
        self.assertIn("requires the three systems", str(caught.exception))
        # ADR-1128: only a merge that is held ends green; this refusal ends red.
        self.assertNotIsInstance(caught.exception, Held)

    def test_the_three_systems_never_ask_whether_the_change_is_documentation(self):
        result, merged = self.resolve(all_systems=True, documentation=None)
        self.assertEqual((result["run_tests"], merged), ("true", [True]))


class WorkflowTests(unittest.TestCase):
    def test_the_selection_and_the_resolver_ask_one_rule(self):
        text = (WORKFLOWS / "pipeline.yml").read_text()
        self.assertIn('run: python3 -I scripts/ci_start.py scripts/ci_platforms.py "$GITHUB_WORKSPACE"\n', text)
        self.assertIs(ci_platforms.linux_is_enough, ci_merge_policy.linux_is_enough)

    def test_the_checkout_that_the_selection_reads_has_the_parents_of_the_tested_commit(self):
        jobs = yaml.safe_load((WORKFLOWS / "pipeline.yml").read_text())["jobs"]
        steps = jobs["contract"]["steps"]
        self.assertEqual(steps[0]["with"], {"ref": "${{ github.sha }}", "fetch-depth": 2, "persist-credentials": False})
        # It asks GitHub nothing, so its job has no other right than to read the files.
        self.assertEqual(jobs["contract"]["permissions"], {"contents": "read"})

    def test_the_two_jobs_take_their_matrix_from_the_selection(self):
        text = (WORKFLOWS / "pipeline.yml").read_text()
        matrix = "os: ${{ fromJSON(needs.contract.outputs.platforms) }}"
        self.assertEqual(text.count(matrix), 2)
        self.assertIn("platforms: ${{ steps.platforms.outputs.platforms }}", text)
        self.assertNotIn("os: [", text)

    def test_the_pipeline_after_merge_keeps_the_three_systems(self):
        text = (WORKFLOWS / "pipeline-post-merge.yml").read_text()
        self.assertEqual(text.count(f"os: [{', '.join(ALL)}]"), 2)
        self.assertNotIn("fromJSON(needs.contract.outputs.platforms)", text)


if __name__ == "__main__":
    unittest.main()
