"""No committed file stands where a workflow writes.

A job writes some folders in its checkout: the input of a review, what the next job takes. The program that makes
one fails when it is there already. A pull request that commits a file at such a path is judged by the files of
main, where the folder is not there yet, and would stop every job after its merge. Here it fails before it.
"""

import subprocess
import unittest
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[2]
WORKFLOWS = ROOT / ".github/workflows"


def written(document):
    """The folders of the checkout that the jobs hand on or take: each path of an artifact that is a folder."""
    for job in document["jobs"].values():
        for step in job.get("steps", []):
            uses, paths = step.get("uses", ""), step.get("with", {}).get("path", "")
            takes = uses.startswith("actions/download-artifact@")
            if not takes and not uses.startswith("actions/upload-artifact@"):
                continue
            for path in paths.splitlines():
                # A path that a step or the runner gives is no name that a commit can choose.
                if (takes or path.endswith("/")) and not path.startswith(("/", "${{")):
                    yield path.rstrip("/")


def standing(files, folder):
    """The files at this path, in it, or in the place of a folder above it."""
    return [file for file in files if f"{file}/".startswith(f"{folder}/") or f"{folder}/".startswith(f"{file}/")]


class WrittenFolders(unittest.TestCase):
    def test_no_committed_file_stands_where_a_job_writes(self):
        listed = subprocess.run(["git", "ls-files", "-z"], cwd=ROOT, capture_output=True, check=True).stdout
        files = listed.decode("utf-8", "surrogateescape").split("\0")[:-1]
        found = {
            (path.name, folder): standing(files, folder)
            for path in sorted(WORKFLOWS.glob("*.yml"))
            for folder in written(yaml.safe_load(path.read_text(encoding="utf-8")))
        }
        self.assertLessEqual(FOLDERS, {folder for _, folder in found})
        self.assertEqual({where: files for where, files in found.items() if files}, {})

    def test_a_file_in_the_folder_in_its_place_or_above_it_is_found(self):
        for file, stands in (
            ("review-input/pull.md", True), ("review-input", True), ("a/b", True), ("a", True), ("a/b/c/d", True),
            ("review-inputs/pull.md", False), ("docs/review-input", False), ("a/c", False), ("ab", False),
        ):
            with self.subTest(file):
                self.assertEqual(standing([file], "review-input") + standing([file], "a/b"), [file] if stands else [])

    def test_only_the_folders_of_the_checkout_are_read(self):
        def step(uses, path=None):
            return {"uses": f"actions/{uses}@v0", **({} if path is None else {"with": {"path": path}})}

        document = {"jobs": {
            "called": {"uses": "./.github/workflows/other.yml"},
            "one": {"steps": [
                {"run": "true"}, step("checkout", "kept/"), step("upload-artifact", "given/\none.txt\nlast/of/it/\n"),
                step("upload-artifact", "${{ runner.temp }}/x/"), step("upload-artifact", "/tmp/x/"),
                step("download-artifact", "taken"), step("download-artifact", "${{ steps.a.outputs.path }}"),
                step("download-artifact"),
            ]},
        }}
        self.assertEqual(list(written(document)), ["given", "last/of/it", "taken"])


# The folders of the reviews: the one that the sessions read, and what the publisher is given apart from it.
FOLDERS = {"review-input", "review-earlier"}


if __name__ == "__main__":
    unittest.main()
