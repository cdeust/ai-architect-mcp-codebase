#!/usr/bin/env python3
"""The signed record of a proof of rattle/: whether main has made this one, and what its run signs (ADR-0062).

    proof_record.py ask REPOSITORY       prints `run=NUMBER` when a kept record says that this run proved these files
    proof_record.py sign COMMIT FOLDER   writes there the manifest of the proof that this run made, and its record

A record is an attestation that GitHub keeps. What it is about is the manifest of a proof (scripts/proof_inputs.py), and
it says which run, which attempt and which job proved it, at which commit, and which commit's files judged. The job that
signs it is a job of rattle-record.yml, which no other workflow can call and which only the schedule of main starts, and
it runs no program of rattle/. The certificate that GitHub gives that job says the workflow file, the run and the two
commits too. `gh` verifies the signature and the certificate. What is signed has to say the same as the certificate and
to be about the files of this commit, which is a decision of decisions/proof_record.tsv, printed by a proved program.

The workflow of the proof starts the copy of this file that main holds, and nothing of the commit under judgement runs
beside it. It answers only when the commit has the files of main that would say so: a change of what judges is judged by
a proof. Whatever goes wrong, no run is named, and the proof is made.

Sources: https://cli.github.com/manual/gh_attestation_verify
https://docs.github.com/en/actions/concepts/security/artifact-attestations
https://github.com/sigstore/fulcio/blob/main/docs/oid-info.md
"""

from __future__ import annotations

import json
import os
import re
import runpy
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
# By their paths: an import would first take a folder or a compiled file of the same name.
decide = runpy.run_path(str(HERE / "ci_decisions.py"))["decide"]
canonical, git, manifest_of = map(
    runpy.run_path(str(HERE / "proof_inputs.py")).get, ("canonical", "git", "manifest_of")
)

KIND = "https://github.com/cdeust/ai-architect-mcp-codebase/rattle-proof/v1"
SIGNER = ".github/workflows/rattle-record.yml@refs/heads/main"
# The job of the proof, as GitHub names one of a called workflow: the job that calls, then the one that is called.
JOB = "proof / proof"
COMMIT = re.compile(r"[0-9a-f]{40}")


def at(value: Any, *names: str) -> Any:
    """A field of an answer, None where there is none."""
    for name in names:
        value = value.get(name) if isinstance(value, dict) else None
    return value


def verified(manifest: str, repository: str) -> list[Any]:
    """The records about these bytes that GitHub has and that `gh` verified, none when it has none or does not answer.

    It reads the first 30 about them, and a proof of files that have a kept record signs no other. Past those, or with
    one that it cannot read, the proof is made.
    source: `gh attestation verify --help`, --limit; pkg/cmd/attestation/verification of cli/cli v2.89.0.
    """
    options = {
        "--repo": repository,
        "--cert-identity": f"https://github.com/{repository}/{SIGNER}",
        "--predicate-type": KIND,
        "--format": "json",
    }
    with tempfile.TemporaryDirectory() as folder:
        file = Path(folder) / "manifest.json"
        file.write_text(manifest, encoding="utf-8")
        command = ["gh", "attestation", "verify", str(file), "--deny-self-hosted-runners"]
        command += [word for option in options.items() for word in option]
        ended = subprocess.run(command, stdout=subprocess.PIPE, check=False)
    return json.loads(ended.stdout) if ended.returncode == 0 else []


def is_kept(record: Any, manifest: Any, repository: str) -> bool:
    """Whether what was signed is a proof of this manifest by the run that its certificate names."""
    statement = at(record, "verificationResult", "statement")
    certificate = at(record, "verificationResult", "signature", "certificate")
    said, home = at(statement, "predicate"), f"https://github.com/{repository}"
    invocation = rf"{re.escape(home)}/actions/runs/([1-9][0-9]*)/attempts/([1-9][0-9]*)"
    signed = re.fullmatch(invocation, at(certificate, "runInvocationURI") or "")
    run, attempt = map(int, signed.groups()) if signed else (0, 0)
    proved = at(said, "attempt")
    # The commit that the run was started on, and that of the workflow file whose job signed.
    commits = {"commit": "sourceRepositoryDigest", "judge": "buildSignerDigest"}
    answer = decide(
        "proof_record",
        "receipt",
        this_kind=at(statement, "predicateType") == KIND,
        this_signer=at(certificate, "subjectAlternativeName") == f"{home}/{SIGNER}"
        and at(certificate, "runnerEnvironment") == "github-hosted",
        # The job that signs can be started again alone: the proof is then the one of an attempt before.
        this_run=at(said, "job") == JOB
        and at(said, "run") == run
        and type(proved) is int
        and 1 <= proved <= attempt,
        these_commits=all(
            COMMIT.fullmatch(at(said, name) or "") is not None and at(said, name) == at(certificate, digest)
            for name, digest in commits.items()
        ),
        same_files=at(said, "manifest") == manifest,
    )
    return answer == "kept"


def ask(judged: Path, repository: str) -> int | None:
    """The run of main that spares this proof."""
    manifest = manifest_of(judged)
    if manifest["judging"] != manifest_of(HERE.parent)["judging"]:
        raise ValueError("the commit changes what would say so")
    kept = next((it for it in verified(canonical(manifest), repository) if is_kept(it, manifest, repository)), None)
    # A table alone spares nothing: without a record that was kept there is a proof to make, whatever it says.
    done = decide("proof_record", "proof", kept=kept is not None) == "done"
    return at(kept, "verificationResult", "statement", "predicate", "run") if done else None


def sign(proved: str, folder: Path) -> None:
    """What the job that signs gives GitHub to sign. It reads the files of its own commit, and takes from the job of the
    proof what that one said before it ran any program: the commit, and its attempt."""
    commit = git(HERE.parent, "rev-parse", "HEAD").decode().strip()
    if proved != commit:
        sys.exit(f"rattle: the proof is of {proved or 'no commit'}, and this run is of {commit}")
    manifest = manifest_of(HERE.parent)
    said = {
        "manifest": manifest,
        # Main judges itself: the files that prove and those that are proved are of one commit.
        "commit": commit,
        "judge": commit,
        "run": int(os.environ["GITHUB_RUN_ID"]),
        "attempt": int(os.environ["PROOF_ATTEMPT"]),
        "job": JOB,
    }
    folder.mkdir()
    (folder / "manifest.json").write_text(canonical(manifest), encoding="utf-8")
    (folder / "predicate.json").write_text(canonical(said), encoding="utf-8")


def main(arguments: list[str]) -> None:
    match arguments:
        case ["ask", judged]:
            try:
                run = ask(Path(judged), os.environ["GITHUB_REPOSITORY"])
            except Exception as error:  # noqa: BLE001  (no failure of this question may stand for its answer)
                why = f"{type(error).__name__}: {error}"
                print(f"rattle: whether main has proved these files is not known, so they are ({why})", file=sys.stderr)
                return
            if run is not None:
                print(f"rattle: the run {run} of main has proved these very files", file=sys.stderr)
                print(f"run={run:d}")
        case ["sign", proved, folder]:
            sign(proved, Path(folder))
        case _:
            sys.exit(__doc__)


if __name__ == "__main__":
    main(sys.argv[1:])
