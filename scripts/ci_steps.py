"""What the resolver says and does when a step on the way to a merge doesn't pass.

Which answer a step gets is in the proved tables (ci_decisions.py): `pass`, `refuse_...` or `hold_...`. This file has
the words for the others, and the difference between the two: a merge that is held waits for something that wakes the
resolver again, and a merge that is refused is an error of the run.
"""

from __future__ import annotations

from ci_decisions import decide
from ci_github import PostMergeError

PASS = "pass"
HOLD = "hold_"
# What a new head needs that is not said by "the run of its new head": an approval is of one head.
# source: docs/agent-guidance.md, "Review rounds", rules 2 and 3.
NEW_HEAD = (
    ". When the three reviews of this pull request are spent, its commits go to a new branch and a new pull request, "
    "or the label claude-rereview asks for one more review"
)
# `{about}` is what the caller names: a job, the threads that are open, files, or why there was no answer.
WORDS = {
    ("tested_run", "wake"): {
        "refuse_not_successful": "source run is no Pipeline of a pull request, and no review of one, that has ended",
        "hold_last_failed": "merge held: what ended did not succeed, so it lets no pull request in that was not let in "
        "before",
    },
    ("tested_run", "pipeline"): {
        "hold_no_pipeline": "merge held: no Pipeline of this pull request ran on this head",
        "hold_still_runs": "merge held: the last Pipeline of this pull request has not ended on this head. "
        "Its success starts the merge again",
        "hold_last_failed": "merge held: the last Pipeline of this pull request did not succeed on this head, and no "
        "older one stands in for it. Once it is started again and succeeds, the merge starts again",
        "hold_says_none": "merge held: GitHub does not say which pull request the Pipeline of this head tested, "
        "since that Pipeline called a workflow that is not of its own commit, or none. "
        "Push to the branch: the run of its new head and its review start the merge again" + NEW_HEAD,
        "hold_unnamed_runs": "merge held: a Pipeline of this head goes on, and GitHub does not say for which pull "
        "request it is (run {about}). It can be a newer one of this pull request. Its end, whatever it is, starts the "
        "merge again",
    },
    ("tested_run", "job"): {
        "refuse_not_once": "source merge gate requires exactly one {about} job",
        "refuse_not_successful": "source merge gate requires completed {about}",
    },
    ("tested_run", "coverage"): {
        "refuse_not_covered": "source merge gate requires the three systems: "
        "the pull request is not documentation only",
    },
    ("tested_run", "identity"): {
        "refuse_other_repository": "PR head repository differs",
        "refuse_other_branch": "PR base is not this main",
        "hold_head_advanced": "PR head advanced after testing",
    },
    ("tested_run", "admission"): {
        "refuse_not_green": "not green on this commit: {about}",
        "refuse_nothing_tested": "the job `contract` names no commit that was tested",
        "refuse_nothing_proved": "the job `proof` names no commit that it proved",
        "refuse_other_commit": "the proof is of another commit than the one that was tested",
    },
    ("merge_gate", "readiness"): {
        "hold_not_open": "merge held: this pull request is closed, or a draft. "
        "Its Pipeline runs again once it is reopened or marked as ready",
        "hold_title": "merge held: the title of this pull request says so. "
        "Once it no longer does, run its Claude review again",
        "hold_label": "merge held: a label of this pull request says so. "
        "Once it is taken off, run its Claude review again",
    },
    ("merge_gate", "settlement"): {
        "hold_open_thread": "merge held: {about}",
    },
    ("review_hold", "review_hold"): {
        "hold_awaited": "merge held: the last request for a Claude review of this head has no review yet, "
        "run it again if none starts",
        "hold_running": "merge held: a Claude review of this head has not ended",
        "hold_unmade": "merge held: no Claude review ran on this head. "
        "The run of its request (claude-review-request.yml) says why. A pull request that was turned to main after it "
        "was opened has none: merge main into the branch, or push to it" + NEW_HEAD,
        "hold_unanswered": "merge held: the last Claude review of this head gave no verdict, run it again",
        "hold_moved": "merge held: the last Claude review of this head read it from another base, run it again",
        "hold_blocked": "merge held: Claude review verdict is block",
        "hold_others": "merge held: a Claude review of another head of this pull request was made since the last one "
        "of this head and does not approve; the label claude-rereview asks for one that is given it",
    },
    ("merge_gate", "together"): {
        "hold_unread": "merge held: what this pull request would give main could not be read ({about}). "
        "Push to the branch: the run of its new head and its review start the merge again" + NEW_HEAD,
        "hold_conflict": "merge held: this pull request and main as it is now conflict. "
        "Merge main into the branch: the run of its new head and its review start the merge again" + NEW_HEAD,
        "hold_other_base": "merge held: the run of this head tested it with {about}, a commit that main was never at. "
        "The pull request went into another branch then, and a new base alone starts no run. "
        "Merge main into the branch, or push to it: the run of its new head tests it with main, and with its review "
        "it starts the merge again" + NEW_HEAD,
        "hold_owner": "merge held: merged into main as it is now, this pull request changes what judges pull requests "
        "({about}). The owner reads it and merges it by hand",
        "hold_other_judges": "merge held: the run of this head was judged by files that are not main's ({about}). "
        "Merge main into the branch: the run of its new head is judged by main's, and with its review it starts the "
        "merge again" + NEW_HEAD,
        "hold_stale": "merge held: merged into main as it is now, this pull request gives it decisions, or files that "
        "read, ask or prove them, which are neither those of main nor those that its run judged ({about}). "
        "Merge main into the branch: the run of its new head judges them together, and with its review it starts the "
        "merge again" + NEW_HEAD,
    },
}


class Held(PostMergeError):
    """The merge waits, and nothing is wrong with main.

    The review or the Pipeline of this head is not there yet, or a newer head has its own run, or a new head has to be
    judged with main, or a person holds the pull request: it is a draft, or its title or a label says so. The run that
    brings the missing part wakes the resolver again (ADR-1127), so this ends green with a notice (ADR-1128). What
    GitHub or git did not answer is no such wait: no run would bring it, and it ends red.
    """


def step(program, section, about="", **facts):
    """Go on, or raise what the table answers."""
    go_on(program, section, decide(program, section, **facts), about)


def go_on(program, section, answer, about=""):
    """Go on, or raise what the table answered."""
    if answer != PASS:
        kind = Held if answer.startswith(HOLD) else PostMergeError
        raise kind(WORDS[program, section][answer].replace("{about}", about))
