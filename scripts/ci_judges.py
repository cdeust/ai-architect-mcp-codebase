"""What judges pull requests, and whether a merge changes it (ADR-0065).

The reviews and the resolver run from the files of the default branch, so no pull request changes its own verdict. What
is held here is a merge that would change where every later verdict comes from: the owner makes it, by hand.
"""

from __future__ import annotations

import json

from ci_merge_policy import DOCS_KEY, LOW_RISK_KEY
from ci_steps import step

# What judges a pull request: the two reviews with every file they load or name, what Claude Code reads in its working
# directory, the merge chain with the tables that it reads, and what asks for their proof and makes it. A name that ends
# in "/" is a folder; each other one is the start of a name. ADR-0065 says why each is here, and
# scripts/tests/test_ci_review_judge_list.py finds the files in the workflows and fails when one is not held.
JUDGES = (
    ".github/claude/",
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
    "scripts/ci_decisions.py",
    "scripts/ci_git.py",
    "scripts/ci_github.py",
    "scripts/ci_judges.py",
    "scripts/ci_merge_policy.py",
    "scripts/ci_rattle.sh",
    "scripts/ci_resolver.py",
    "scripts/ci_review_",
    "scripts/ci_steps.py",
    "scripts/decisions/",
    "scripts/lib/pinned-fetch.sh",
    "scripts/proof_inputs.py",
    "scripts/proof_record.py",
    "scripts/rattle-tools.json",
)
# Claude Code reads the files of these names, and the folder of this one, in its working
# directory and in the folders below it.
# source: https://code.claude.com/docs/en/memory and .../settings; the texts of its version
# 2.1.357: "CLAUDE.md, CLAUDE.local.md and AGENTS.md in the project root and its ancestor and
# nested directories".
MEMORY = ("CLAUDE.md", "CLAUDE.local.md", "AGENTS.md")
SETTINGS = ".claude"


def _judging(path):
    """Whether a file judges pull requests, by its path in the repository."""
    parts = path.split("/")
    return path.startswith(JUDGES) or parts[-1] in MEMORY or SETTINGS in parts


def _told(content):
    """What a ci.json says, by key; nothing when it is not there, or is no JSON object."""
    try:
        told = json.loads(content or "")
    except ValueError:
        return {}
    return told if isinstance(told, dict) else {}


def _judges_changed(git, tree):
    """The name of each thing that judges pull requests and differs between main and a tree: the
    files, and what ci.json tells this program. The rest of ci.json is what the tests run, which a
    pull request may change for itself."""
    paths = git.changed(tree)
    names = [path for path in paths if _judging(path)]
    if "ci.json" in paths:
        before, after = (_told(git.content(side, "ci.json")) for side in (git.TIP, tree))
        names += [f"ci.json, {key}" for key in (LOW_RISK_KEY, DOCS_KEY) if before.get(key) != after.get(key)]
    return sorted(names)


def judges_unchanged(git, head):
    """Hold the merge when it would change what judges pull requests.

    What a merge changes is read from the merge itself, made here with main as it is now. The list
    of the files of the pull request stops at 3000, and does not show what a merge takes back or
    moves. The merge GitHub makes to test a head stays when main moves, so it may show another
    change. Nothing asks the branch to follow main: a late pull request merges.
    """
    tree = git.merged(head)
    names = _judges_changed(git, tree) if tree else []
    # A name is a text of the pull request: written as JSON, no byte of it ends the line.
    about = ", ".join(json.dumps(name) for name in names)
    step("review_hold", "judge_hold", about=about, merges=tree is not None, brings_judges=bool(names))
