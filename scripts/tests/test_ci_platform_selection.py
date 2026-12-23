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

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import ci_merge_policy  # noqa: E402
import ci_platforms  # noqa: E402
import ci_resolver  # noqa: E402
from ci_github import PostMergeError  # noqa: E402
from ci_steps import Held  # noqa: E402

WORKFLOWS = ROOT / ".github/workflows"
REPO = "owner/any-repository"
# source: the matrix of the environment and install jobs before ADR-1133.
ALL = ["ubuntu-latest", "macos-latest", "windows-latest"]
LINUX = ALL[:1]
DOCS = ["docs/", "wiki/", "CHANGELOG.md"]
# source: GitHub REST, "List pull requests files": 100 a page, 3000 in all.
LISTED_AT_MOST = 3000
RENAMES = [
    {"filename": f"docs/b{index}.md", "previous_filename": f"docs/a{index}.md"}
    for index in range(LISTED_AT_MOST // 2)
]


def rows(*names):
    return [name if isinstance(name, dict) else {"filename": name} for name in names]


def select(event, docs, records):
    systems, reason = ci_platforms.select(event, docs, records)
    return list(systems), reason


class FakeApi:
    """document: what the default branch's ci.json parses to; files: the PR's."""

    def __init__(self, document, files=()):
        self.document, self.files, self.gets = document, files, []

    def records(self, path, key=None):
        return rows(*self.files)

    def request(self, method, path, body=None):
        self.gets.append((method, path))
        content = base64.b64encode(json.dumps(self.document).encode()).decode()
        return {"type": "file", "encoding": "base64", "content": content}


class SelectionTests(unittest.TestCase):
    def systems(self, *names, event="pull_request", docs=DOCS):
        return select(event, docs, lambda: rows(*names))[0]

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
        moved = {"filename": "docs/a.md", "previous_filename": "mcp_server/a.py"}
        self.assertEqual(self.systems(moved), ALL)
        inside = {"filename": "docs/b.md", "previous_filename": "docs/a.md"}
        self.assertEqual(self.systems(inside), LINUX)

    def test_another_event_or_an_empty_list_keeps_the_three_systems(self):
        def never():
            raise AssertionError("the file list must not be read")

        self.assertEqual(select("push", DOCS, never)[0], ALL)
        self.assertEqual(select("pull_request", [], never)[0], ALL)
        self.assertEqual(self.systems(), ALL)

    def test_an_unreadable_file_list_keeps_the_three_systems(self):
        def broken():
            yield {"filename": "docs/a.md"}
            raise PostMergeError("GitHub GET: unreadable response")

        self.assertEqual(select("pull_request", DOCS, broken)[0], ALL)
        for row in ({"status": "added"}, {"filename": 7}, {"filename": ""}):
            with self.subTest(row=row):
                self.assertEqual(select("pull_request", DOCS, lambda: [row])[0], ALL)

    def test_a_list_at_github_s_limit_keeps_the_three_systems(self):
        full = [f"docs/{index}.md" for index in range(LISTED_AT_MOST)]
        self.assertEqual(self.systems(*full), ALL)
        self.assertEqual(self.systems(*full[:-1]), LINUX)
        # Paths are counted, as the resolver counts them: a rename is two.
        self.assertEqual(self.systems(*RENAMES), ALL)

    def test_the_reason_never_quotes_a_path(self):
        # A file name can hold a line break followed by a workflow command.
        evil = "src/x\n::add-mask::y"
        reason = select("pull_request", DOCS, lambda: rows(evil))[1]
        self.assertNotIn("add-mask", reason)

    def test_the_step_exports_the_matrix_as_json(self):
        with tempfile.TemporaryDirectory() as root:
            Path(root, "ci.json").write_text(json.dumps({"docs_paths": DOCS}))
            output = Path(root, "out")
            env = {"EVENT_NAME": "push", "GITHUB_OUTPUT": str(output)}
            with mock.patch.dict(os.environ, env):
                self.assertEqual(ci_platforms.main([root]), 0)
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
        self.pr = {"number": 7, "merged": False}

    def only_docs(self, document, *files):
        return self.ns["_documentation_only"](self.pr, REPO, FakeApi(document, files))

    def test_the_three_systems_are_all_systems(self):
        self.assertIs(self.ns["_validate_jobs"](jobs(ALL, ALL)), True)

    def test_linux_alone_on_both_jobs_is_not_all_systems(self):
        self.assertIs(self.ns["_validate_jobs"](jobs(LINUX, LINUX)), False)

    def test_any_other_matrix_is_refused(self):
        two, mac = ALL[:2], ALL[1:2]
        for environment, install in (
            (two, two), (mac, mac), ([], []), (LINUX, ALL), (ALL, LINUX),
        ):  # fmt: skip
            with self.subTest(environment=environment, install=install):
                with self.assertRaises(self.ns["PostMergeError"]):
                    self.ns["_validate_jobs"](jobs(environment, install))

    def test_the_linux_leg_of_a_reduced_matrix_must_have_succeeded(self):
        with self.assertRaises(self.ns["PostMergeError"]):
            self.ns["_validate_jobs"](jobs(LINUX, LINUX, conclusion="failure"))

    def test_the_paths_come_from_the_default_branch_ci_json(self):
        api = FakeApi({"docs_paths": DOCS}, ("docs/a.md",))
        self.assertTrue(self.ns["_documentation_only"](self.pr, REPO, api))
        # No `ref`: the contents API then reads the default branch.
        self.assertEqual(api.gets, [("GET", f"/repos/{REPO}/contents/ci.json")])

    def test_a_code_change_or_a_missing_key_is_not_documentation_only(self):
        self.assertFalse(self.only_docs({"docs_paths": DOCS}, "docs/a.md", "ci.json"))
        self.assertFalse(self.only_docs({"docs_paths": DOCS}))
        self.assertFalse(self.only_docs({}, "docs/a.md"))
        moved = {"filename": "docs/a.md", "previous_filename": "scripts/a.py"}
        for row in (moved, "docs/what?.md", {"status": "added"}, {"filename": 7}):
            with self.subTest(row=row):
                self.assertFalse(self.only_docs({"docs_paths": DOCS}, row))

    def test_a_file_list_at_github_s_limit_is_not_documentation_only(self):
        full = [f"docs/{index}.md" for index in range(LISTED_AT_MOST)]
        self.assertFalse(self.only_docs({"docs_paths": DOCS}, *full))
        self.assertTrue(self.only_docs({"docs_paths": DOCS}, *full[:-1]))
        self.assertFalse(self.only_docs({"docs_paths": DOCS}, *RENAMES))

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
        source = {"head_sha": "a" * 40, "all_systems": all_systems, "woken_by_review": False}
        reads = mock.patch.multiple(
            ci_resolver,
            _source_run=lambda *_: source,
            _pull_request=lambda *_: (7, self.pr),
            _documentation_only=lambda *_: documentation,
            _merge_open_pr=lambda *_: merged.append(True) or "b" * 40,
            _confirm_pr_merge=lambda *_: None,
        )
        with reads:
            return ci_resolver.resolve({}, REPO, None, False), merged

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
        self.assertIn('run: python3 scripts/ci_platforms.py "$GITHUB_WORKSPACE"\n', text)
        self.assertIs(ci_platforms.linux_is_enough, ci_merge_policy.linux_is_enough)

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
