"""What judges pull requests, and whether one changes it (ADR-0062, point 22).

A run of the Pipeline judges a pull request with its own copy of these files, and every later pull request is judged by
the copy that main has. So the resolver, which runs from main, asks both whether the run had main's own files and
whether the merge would change them. The update of an action that these files run is told apart from any other change
(ci_action_pins.py).
"""

from __future__ import annotations

import json

from ci_merge_policy import DOCS_KEY, LOW_RISK_KEY

# What judges a pull request: its two reviews with every file that they load or name, what Claude Code reads in its
# working directory, the merge chain with the tables that it reads and the program that it closes issues with, what asks
# for the proof and makes it, and what the Pipeline starts beside the commands of ci.json. A name that ends in "/" is a
# folder. Each other one is the start of a name, without the end of a script: Python takes a folder of the same name, or
# a compiled file, before the script.
# scripts/tests/test_ci_judges.py finds the files in the workflows and in the programs that they start, and fails when
# one is not held.
JUDGES = (
    ".github/claude-review/",
    ".github/claude-security-review/",
    ".github/workflows/claude-",
    ".github/workflows/pipeline-after-merge.yml",
    ".github/workflows/pipeline-post-merge.yml",
    ".github/workflows/pipeline.yml",
    ".github/workflows/rattle-proof.yml",
    ".github/workflows/rattle-record.yml",
    "CONTRIBUTING.md",
    "SECURITY.md",
    "benches/README.md",
    "docs/ASSURANCE-CASE.md",
    "docs/agent-guidance.md",
    "docs/security.md",
    "rattle/surface.json",
    "scripts/ci_action_pins",
    "scripts/ci_admission",
    "scripts/ci_close_issues",
    "scripts/ci_contract",
    "scripts/ci_coverage",
    "scripts/ci_decisions",
    "scripts/ci_earlier_attempts",
    "scripts/ci_git",
    "scripts/ci_github",
    "scripts/ci_judges",
    "scripts/ci_merge_policy",
    "scripts/ci_merge_result",
    "scripts/ci_merged_commit",
    "scripts/ci_no_answer",
    "scripts/ci_pipeline_run",
    "scripts/ci_platforms",
    "scripts/ci_rattle.sh",
    "scripts/ci_release_tags",
    "scripts/ci_resolver",
    "scripts/ci_review_",
    "scripts/ci_session_failure",
    "scripts/ci_silence",
    "scripts/ci_start",
    "scripts/ci_steps",
    "scripts/decisions/",
    "scripts/lib/pinned-fetch.sh",
    "scripts/proof_inputs",
    "scripts/proof_record",
    "scripts/rattle-tools.json",
    "scripts/tests/test_no_main_comparison.py",
)
# Claude Code reads the files of these names, and the folder of this one, in its working directory and in the folders
# below it.
# source: https://code.claude.com/docs/en/memory and .../settings; the texts of its version 2.1.357: "CLAUDE.md,
# CLAUDE.local.md and AGENTS.md in the project root and its ancestor and nested directories".
MEMORY = ("CLAUDE.md", "CLAUDE.local.md", "AGENTS.md")
SETTINGS = ".claude"
# Python runs a compiled file of this folder in place of the source beside it, and can be told not to compare the two.
# source: https://docs.python.org/3/reference/import.html#cached-bytecode-invalidation, "unchecked hash-based .pycs"
COMPILED = "__pycache__"


def is_a_judge(path):
    """Whether a file judges pull requests, by its path in the repository."""
    parts = path.split("/")
    return path.startswith(JUDGES) or parts[-1] in MEMORY or SETTINGS in parts or COMPILED in parts


def _told(content):
    """What a ci.json says, by key; nothing when it is not there, or is no JSON object."""
    try:
        told = json.loads(content or "")
    except ValueError:
        return {}
    return told if isinstance(told, dict) else {}


def judges_changed(git, before, after):
    """The name of each thing that judges pull requests and differs between two commits, or trees: the files, and what
    ci.json tells the resolver. The rest of ci.json is what the tests run, which a pull request may change for itself.
    """
    paths = git.changed(before, after)
    names = [path for path in paths if is_a_judge(path)]
    if "ci.json" in paths:
        one, other = (_told(git.content(side, "ci.json")) for side in (before, after))
        names += [f"ci.json, {key}" for key in (LOW_RISK_KEY, DOCS_KEY) if one.get(key) != other.get(key)]
    return sorted(names)
