#!/usr/bin/env python3
"""The decisions of the Claude reviews of a pull request, each a function of named facts and of nothing else (ADR-0064).

The scripts that call them find the facts; nothing here reads a file, asks GitHub or keeps a state. Every fact is a
boolean, so each decision is a finite table: `rows` gives all of it, and a table that a proved program prints can take
the place of the function without a change to its callers (ADR-0059 did so for the verdict of `codebase_verify`).

  admission   whether a request for a review calls the model                          (ci_review_budget.py)
  scope       whether a later review reads what was pushed since, or the whole again  (ci_review_input.py)
  complete    whether the input is the whole pull request                             (ci_review_input.py)
  verdict     what the answers of the sessions say together                           (.github/claude-review/publish.py)

Only the standard library.
"""

from __future__ import annotations

import inspect
from collections.abc import Callable, Iterator
from itertools import product

REVIEW = "review"
NO_PULL = "no pull request"
SPENT = "budget spent"
REVIEWED = "head reviewed"

SINCE = "since"
WHOLE = "whole"

APPROVE = "approve"
BLOCK = "block"
NONE = "none"


def admission(*, pull_found: bool, budget_left: bool, asked_again: bool, head_reviewed: bool) -> str:
    """`review` calls the model; every other word says why no model is called.

    pull_found     one open pull request of an author the repository trusts has this head
    budget_left    fewer reviews were made than the budget allows, the one more of the label included
    asked_again    the pull request has the label that asks for one more review
    head_reviewed  a review of this very head was made
    """
    if not pull_found:
        return NO_PULL
    if not budget_left:
        return SPENT
    return REVIEWED if head_reviewed and not asked_again else REVIEW


def scope(*, result_whole: bool, pushed_known: bool, head_moved: bool) -> str:
    """What a review reads: `since`, what was pushed after the last review, or `whole`, the pull request again.

    result_whole  the last review gave its result, and it had read the whole pull request, itself or with those before
    pushed_known  git gives the diff from the commit it reviewed to the head
    head_moved    the head is another commit than the one it reviewed
    """
    return SINCE if result_whole and pushed_known and head_moved else WHOLE


def complete(*, lists_agree: bool, controls_found: bool) -> bool:
    """Whether the sessions are given the whole pull request.

    lists_agree     the diff and the list of files of GitHub name the same files
    controls_found  the pull request holds terminal control characters, and nothing of it is given
    """
    return lists_agree and not controls_found


def verdict(*, input_complete: bool, all_answered: bool, all_approve: bool, blocker_open: bool) -> str:
    """The verdict of a review: `none` gives none, and the merge waits for one.

    input_complete  the sessions were given the whole pull request (`complete`)
    all_answered    every part has an answer that satisfies the schema
    all_approve     every part was approved
    blocker_open    a Blocker was found, or one of an earlier review is not settled
    """
    if not input_complete:
        return BLOCK
    if not all_answered:
        return NONE
    return APPROVE if all_approve and not blocker_open else BLOCK


def rows(decision: Callable[..., object]) -> Iterator[tuple[dict[str, bool], object]]:
    """The whole table of a decision: every combination of its facts, with what it says."""
    names = list(inspect.signature(decision).parameters)
    for values in product((False, True), repeat=len(names)):
        facts = dict(zip(names, values))
        yield facts, decision(**facts)
