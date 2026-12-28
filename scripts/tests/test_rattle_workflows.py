"""The two workflows of the proof: the job whose success is that of the proof, and the run of main that signs it.

A record of a proof is worth what its certificate says, and the certificate names a workflow file, a run and a commit
(ADR-0062). A change of these files that would let anything else be signed, or that would let the commit under judgement
speak, breaks a rule here.
"""

import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
from played_proof import RECORD, WORKFLOW, commit, git  # noqa: E402
import proof_inputs  # noqa: E402
import proof_record  # noqa: E402

FLOWS = ROOT / ".github/workflows"
CHECKOUT = {"persist-credentials": False}
READS = {"contents": "read", "attestations": "read"}


class Rules(unittest.TestCase):
    def broken(self, text):
        return [rule for rule, holds in self.rules(yaml.safe_load(text)).items() if not holds]

    def assert_each_rule_is_broken_alone(self, text, copies, also):
        """Each copy has one change, and breaks the rule that it is under, with those that `also` names for it."""
        self.assertEqual(self.broken(text), [])
        self.assertEqual({*copies}, {*self.rules(yaml.safe_load(text))})
        for rule, changes in copies.items():
            for old, new in changes:
                with self.subTest(rule, change=new):
                    self.assertEqual(text.count(old), 1)
                    self.assertEqual({*self.broken(text.replace(old, new))}, {rule, *also.get(new, [])})


class ProofTests(Rules):
    """rattle-proof.yml, which a caller starts."""

    TAKE = """\
# As scripts/ci_merged_commit.sh does, which says why: the limits, and the token that gh gives git when the
# server asks for one. The program is main's, for the checkout here is of the commit to judge: after a silence
# the job starts again (scripts/ci_silence.py).
python3 -I main/scripts/ci_start.py main/scripts/ci_silence.py \\
  git -C judged -c credential.helper= -c 'credential.helper=!gh auth git-credential' \\
  -c http.lowSpeedLimit=1 -c http.lowSpeedTime=60 \\
  fetch --quiet --no-tags --unshallow origin refs/heads/main
git -C judged checkout --quiet --detach "$MERGE"
"""

    GIVEN = {"MERGE": "${{ inputs.merge }}", "GH_TOKEN": "${{ github.token }}"}

    ASK = """\
echo "commit=$(git -C judged rev-parse HEAD)" >> "$GITHUB_OUTPUT"
echo "attempt=$GITHUB_RUN_ATTEMPT" >> "$GITHUB_OUTPUT"
python3 -I main/scripts/proof_record.py ask judged >> "$GITHUB_OUTPUT" ||
  echo "::notice::Main has no answer on this proof, so it is made."
"""

    def rules(self, workflow):
        # `on` is a boolean in YAML 1.1.
        events, job = workflow[True], workflow["jobs"].get("proof", {})
        steps = job.get("steps", [])
        judged, main, merge, record, proof = steps if len(steps) == 5 else [{"with": {}}] * 5
        asked = events.get("workflow_call", {}).get("inputs", {})
        given = {name: value["value"] for name, value in events.get("workflow_call", {}).get("outputs", {}).items()}
        with_token = [it for it in (workflow, job, *steps) if "token" in json.dumps(it.get("env")).lower()]
        made = (list(workflow["jobs"]), job.get("name"), len(steps))
        return {
            "a caller starts it and nothing else": list(events) == ["workflow_call"],
            "it has one job of five steps": made == (["proof"], "proof", 5) and "if" not in job,
            "nothing lets a failure pass": "continue-on-error" not in json.dumps(job),
            "it judges the commit of the run": judged["with"] == {"path": "judged", **CHECKOUT} and "if" not in judged,
            "a caller names a merge and nothing else": [*asked] == ["merge"] and "required" not in asked["merge"],
            "that merge comes from the history of main": {**merge, "name": ""}
            == {"name": "", "if": "inputs.merge != ''", "env": self.GIVEN, "run": self.TAKE},
            "it asks the files of main": main["with"]
            == {"ref": "refs/heads/main", "path": "main", "sparse-checkout": "scripts", **CHECKOUT},
            "it reads and does not write": (workflow["permissions"], job.get("permissions")) == ({}, READS),
            "git has the token, and one step more": with_token == [merge, record],
            "that step starts no file of the commit": record.get("run") == self.ASK and "if" not in record,
            "a proof is left out only for a run of main": proof.get("if") == "steps.record.outputs.run == ''",
            "it runs the proof and nothing else": proof.get("run") == "bash judged/scripts/ci_rattle.sh",
            "the proof is given nothing": set(proof) == {"name", "id", "if", "run"},
            "all that it gives was written before the proof, but how that ended": job.get("outputs")
            == {
                "commit": "${{ steps.record.outputs.commit }}",
                "attempt": "${{ steps.record.outputs.attempt }}",
                "proved": "${{ steps.proof.outcome == 'success' }}",
            },
            "it gives it to its caller": given
            == {name: f"${{{{ jobs.proof.outputs.{name} }}}}" for name in ("commit", "attempt", "proved")},
        }

    def test_the_workflow_of_the_proof_follows_its_rules(self):
        run = "        run: bash judged/scripts/ci_rattle.sh\n"
        token = "        env:\n          GH_TOKEN: ${{ github.token }}\n"
        named = "    name: proof\n"
        copies = {
            "a caller starts it and nothing else": [("  workflow_call:\n", "  push:\n  workflow_call:\n")],
            "it has one job of five steps": [
                (named, "    name: another\n"),
                (named, f"{named}    if: false\n"),
            ],
            "nothing lets a failure pass": [(named, f"{named}    continue-on-error: true\n")],
            "it judges the commit of the run": [
                ("          path: judged\n", "          ref: ${{ inputs.merge }}\n          path: judged\n"),
            ],
            "a caller names a merge and nothing else": [
                ("      merge:\n", "      commit:\n        type: string\n      merge:\n"),
                ("        type: string\n", "        type: string\n        required: true\n"),
            ],
            "that merge comes from the history of main": [
                ("origin refs/heads/main\n", 'origin "$MERGE"\n'),
                ("        if: inputs.merge != ''\n", ""),
                ("-c http.lowSpeedTime=60 ", ""),
                ("-c credential.helper= ", ""),
                ("main/scripts/ci_silence.py", "judged/scripts/ci_silence.py"),
            ],
            "it asks the files of main": [("ref: refs/heads/main", "ref: ${{ github.head_ref }}")],
            "it reads and does not write": [("      attestations: read\n", "      attestations: write\n")],
            "git has the token, and one step more": [
                (run, token + run),
                ("    steps:\n", "    env:\n      GH_TOKEN: ${{ github.token }}\n    steps:\n"),
                ("permissions: {}\n", "permissions: {}\nenv:\n  GH_TOKEN: ${{ secrets.GITHUB_TOKEN }}\n"),
            ],
            "that step starts no file of the commit": [
                ("python3 -I main/scripts/proof", "python3 -I judged/scripts/proof"),
                ("python3 -I main/scripts/proof", "python3 main/scripts/proof"),
            ],
            "a proof is left out only for a run of main": [("steps.record.outputs.run == ''", "github.actor != ''")],
            "it runs the proof and nothing else": [(run, run.replace("bash", "echo"))],
            "the proof is given nothing": [(run, f"        shell: sh\n{run}")],
            "all that it gives was written before the proof, but how that ended": [
                ("commit: ${{ steps.record.outputs.commit }}", "commit: ${{ steps.proof.outputs.commit }}"),
                ("attempt: ${{ steps.record.outputs.attempt }}", "attempt: ${{ steps.proof.outputs.attempt }}"),
                ("proved: ${{ steps.proof.outcome == 'success' }}", "proved: ${{ steps.proof.outputs.proved }}"),
            ],
            "it gives it to its caller": [("${{ jobs.proof.outputs.proved }}", "true")],
        }
        # A token that is given to the proof breaks the rule of the proof as well.
        self.assert_each_rule_is_broken_alone(WORKFLOW, copies, {token + run: ["the proof is given nothing"]})

    def test_a_step_more_breaks_the_rule_of_the_five_steps(self):
        more = WORKFLOW.replace("    steps:\n", "    steps:\n      - run: bash judged/scripts/other.sh\n")
        self.assertIn("it has one job of five steps", self.broken(more))

    def take(self, script, merge):
        """What the step takes in a checkout of the commit that main had before `merge`, from a server that gives any
        commit by its name, as GitHub does: the subject of the commit, or nothing when the step fails."""
        with tempfile.TemporaryDirectory() as directory:
            server, judged = Path(directory, "server"), Path(directory, "judged")
            Path(directory, "main").symlink_to(ROOT)
            server.mkdir()
            git(server, "init", "--quiet", "--initial-branch=main")
            git(server, "config", "uploadpack.allowAnySHA1InWant", "true")
            for subject in ("The first", "The one before"):
                commit(server, subject)
            before = git(server, "rev-parse", "HEAD").strip()
            for subject in ("The merge", "The one after"):
                commit(server, subject)
            git(server, "checkout", "--quiet", "-b", "topic", before)
            commit(server, "The pull request")
            named = git(server, "log", "--all", "--format=%H", f"--grep=^{merge}$").strip()
            self.assertRegex(named, "^[0-9a-f]{40}$")
            # As actions/checkout makes it: one commit, and no more.
            git(server, "init", "--quiet", str(judged))
            git(judged, "remote", "add", "origin", f"file://{server}")
            git(judged, "fetch", "--quiet", "--depth=1", "origin", before)
            git(judged, "checkout", "--quiet", "--detach", before)
            environment = {**os.environ, "MERGE": named}
            done = subprocess.run(["bash", "-e", "-c", script], cwd=directory, env=environment, capture_output=True)
            return None if done.returncode else git(judged, "log", "-1", "--format=%s").strip()

    def test_a_commit_that_main_does_not_have_is_not_taken(self):
        for merge, taken in {
            "The merge": "The merge",
            "The one after": "The one after",
            "The first": "The first",
            "The pull request": None,
        }.items():
            with self.subTest(merge):
                self.assertEqual(self.take(self.TAKE, merge), taken)
        # The copy that asks the server for the commit by its name would have it from any branch.
        by_name = self.TAKE.replace("refs/heads/main", '"$MERGE"')
        self.assertEqual(self.take(by_name, "The pull request"), "The pull request")


class RecordTests(Rules):
    """rattle-record.yml, whose certificate a record needs."""

    SIGN = 'python3 -I scripts/proof_record.py sign "$PROOF_COMMIT" "$RUNNER_TEMP/record"'
    # source: https://github.com/actions/attest/blob/v4.2.2/action.yml
    ACTION = "actions/attest@1e69f48acb82d1966a394da916b4c1698aa569d6"

    def rules(self, workflow):
        proof, sign = (workflow["jobs"].get(name, {}) for name in ("proof", "sign"))
        steps = sign.get("steps", [])
        checkout, says, signs = steps if len(steps) == 3 else [{}] * 3
        said = {f"PROOF_{name.upper()}": f"${{{{ needs.proof.outputs.{name} }}}}" for name in ("commit", "attempt")}
        return {
            "the schedule of main starts it and nothing else": list(workflow[True]) == ["schedule"],
            "it has the job that proves and the one that signs": list(workflow["jobs"]) == ["proof", "sign"],
            "one run proves at a time, and none is stopped": workflow.get("concurrency") == {"group": "rattle-record"},
            "it proves its own commit": proof
            == {
                "name": "proof",
                "permissions": READS,
                "uses": f"./{proof_inputs.WORKFLOW}",
            },
            "it signs only what it proved": (sign.get("needs"), sign.get("if"))
            == ("proof", "needs.proof.outputs.proved == 'true'"),
            "only the job that signs can sign": (workflow["permissions"], sign.get("permissions"))
            == ({}, {"contents": "read", "id-token": "write", "attestations": "write"}),
            "a machine of GitHub signs": sign.get("runs-on") == "ubuntu-latest",
            "nothing lets a failure pass": "continue-on-error" not in json.dumps(sign),
            "it has the files of its own commit": checkout.get("with")
            == {"ref": "${{ github.sha }}", "sparse-checkout": "scripts", **CHECKOUT},
            "it starts one file, and takes what the proof said before any program ran": says.get("run") == self.SIGN
            and says.get("env") == said,
            "it signs what that file wrote, as this kind": (signs.get("uses"), signs.get("with"))
            == (
                self.ACTION,
                {
                    "subject-path": "${{ runner.temp }}/record/manifest.json",
                    "predicate-type": proof_record.KIND,
                    "predicate-path": "${{ runner.temp }}/record/predicate.json",
                },
            ),
        }

    def test_the_workflow_of_the_record_follows_its_rules(self):
        starts = "  schedule:\n"
        proves = "          PROOF_COMMIT: ${{ needs.proof.outputs.commit }}\n"
        copies = {
            "the schedule of main starts it and nothing else": [
                (starts, f"  {event}:\n{starts}") for event in ("workflow_call", "workflow_dispatch", "push")
            ],
            "it has the job that proves and the one that signs": [("jobs:\n", "jobs:\n  a:\n    uses: ./a.yml\n")],
            "one run proves at a time, and none is stopped": [
                ("  group: rattle-record\n", "  group: rattle-record\n  cancel-in-progress: true\n")
            ],
            "it proves its own commit": [
                (f"    uses: ./{proof_inputs.WORKFLOW}\n", f"    uses: ./{proof_inputs.WORKFLOW}\n    with:\n      merge: main\n")
            ],
            "it signs only what it proved": [("needs.proof.outputs.proved == 'true'", "always()")],
            "only the job that signs can sign": [
                ("permissions: {}\n", "permissions:\n  id-token: write\n"),
                ("      attestations: write\n", "      attestations: write\n      actions: write\n"),
            ],
            "a machine of GitHub signs": [("runs-on: ubuntu-latest", "runs-on: self-hosted")],
            "nothing lets a failure pass": [("    name: sign\n", "    name: sign\n    continue-on-error: true\n")],
            "it has the files of its own commit": [("          ref: ${{ github.sha }}\n", "          ref: main\n")],
            "it starts one file, and takes what the proof said before any program ran": [
                (proves, proves.replace("needs.proof.outputs.commit", "github.sha")),
                ("run: python3 -I", "run: python3"),
            ],
            "it signs what that file wrote, as this kind": [
                ("/record/manifest.json", "/record/predicate.json"),
                ("rattle-proof/v1", "rattle-proof/v2"),
            ],
        }
        self.assert_each_rule_is_broken_alone(RECORD, copies, {})

    def test_the_name_of_the_file_is_the_one_that_a_record_needs(self):
        self.assertEqual(proof_record.SIGNER, ".github/workflows/rattle-record.yml@refs/heads/main")
        self.assertEqual((FLOWS / "rattle-record.yml").read_text(), RECORD)
        # GitHub names a job of a called workflow after the two jobs.
        names = [yaml.safe_load(text)["jobs"]["proof"]["name"] for text in (RECORD, WORKFLOW)]
        self.assertEqual(proof_record.JOB, " / ".join(names))

    def test_no_other_workflow_signs_a_record(self):
        says = re.compile(r"proof_record\.py sign|rattle-proof/v")
        found = [path.name for path in FLOWS.glob("*.yml") if says.search(path.read_text())]
        self.assertEqual(found, ["rattle-record.yml"])


if __name__ == "__main__":
    unittest.main()
