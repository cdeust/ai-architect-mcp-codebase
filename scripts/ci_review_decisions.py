#!/usr/bin/env python3
"""The decisions of the Claude reviews of a pull request, each a function of named facts and of nothing else (ADR-0065).

The scripts that call them find the facts; nothing here reads anything but the table, asks GitHub or keeps a state.
Every fact is a boolean, so each decision is a finite table: rattle/review_request is proved to print the first three,
rattle/pull_review the others, and `decisions/` has what they printed (ADR-0064). A function here says what its facts
mean; what it answers is said by the table alone.

  author        whether a pull request of this author can start a model    (ci_review_runs.py)
  candidate     whether a review can be asked for a pull request           (ci_review_runs.py)
  found         whether the head of a request has one to review            (ci_review_runs.py)
  admission     whether a request for a review calls the model             (ci_review_budget.py)
  standing      what the result of an earlier review is to a later one     (ci_review_later.py)
  scope         whether a later review starts from the last one            (ci_review_later.py)
  reading       what a later review reads of one file                      (ci_review_later.py)
  seen          whether the lines of one file are recorded as shown        (ci_review_later.py)
  display       what the diff shows of a file git takes for binary         (ci_review_shown.py)
  complete      whether the input is the whole pull request                (ci_review_input.py)
  verdict       what the answers of the sessions say together              (ci_review_publish.py)
  explained     whether the answer about one part names what it blocks on  (ci_review_publish.py)
  resumable     whether the next review may start from this one            (ci_review_publish.py)
  loss_carried  whether the next review is told of a result that is lost   (ci_review_publish.py)
  leaves        whether a run leaves an artifact by which it is found      (ci_review_budget.py)
  attempt       what an attempt of a run is to the reviews after it        (ci_review_budget.py)

Only the standard library.
"""

from __future__ import annotations

import inspect
from collections.abc import Callable, Iterator
from itertools import product

from ci_decisions import decide

ADMITTED = "admitted"

REVIEW = "review"
NO_PULL = "no pull request"
UNREAD = "merges unread"
SPENT = "budget spent"
REVIEWED = "head reviewed"

TAKEN = "taken"
OPEN = "open"
LOST = "lost"

SINCE = "since"
WHOLE = "whole"
READ = "read"
PUSHED = "pushed"

SHOWN = "shown"
NAMED = "named"
CUT = "cut"

NOTHING = "nothing"

APPROVE = "approve"
BLOCK = "block"
NONE = "none"


# A fact, or how it is found: one that costs a request to GitHub is asked only when the others leave the answer open.
Fact = bool | Callable[[], bool]


def _says(name: str, **facts: Fact) -> str:
    return decide("pull_review", name, **facts)


def author(*, trusted: bool, its_app: bool, dependabot: bool) -> str:
    """`admitted` may start a model by opening a pull request, a `stranger` may not. GitHub says each fact, and no text
    of the pull request does.

    trusted     the owner, a member or a collaborator of the repository
    its_app     the app that opens the pull request asked for with `@claude`
    dependabot  the account of Dependabot, which works on what the default branch tells it
    """
    return decide("review_request", "author", **locals())


def candidate(
    *, is_open: bool, this_head: bool, from_here: bool, into_default: bool, into_here: bool, admitted: bool
) -> bool:
    """Whether a review can be asked for this pull request. One that is no candidate is as if it were not there.

    is_open       it is neither merged nor closed
    this_head     its head is the commit of the request
    from_here     its branch is in this repository, and in no fork
    into_default  it goes to a branch of the name of the default one
    into_here     that branch is in this repository
    admitted      its author is `admitted` (`author`)
    """
    return decide("review_request", "candidate", **locals()) == "candidate"


def found(*, some: bool, several: bool, ready: bool) -> bool:
    """Whether the head of a request has one pull request to review. With two candidates, the review would not know of
    which one it speaks. The pull request of a stranger is none, so it can neither get a review nor take one away.

    some     a pull request on this head is a `candidate`
    several  more than one is
    ready    one of them is no draft
    """
    return decide("review_request", "found", **locals()) == "one"


def admission(
    *, pull_found: bool, asked_again: bool, merges_unread: Fact, budget_left: bool, head_reviewed: bool
) -> str:
    """`review` calls the model; every other word says why no model is called.

    pull_found     the head has one pull request to review (`found`)
    asked_again    the pull request has the label that asks for one more review
    merges_unread  it is an update of the dependencies that the resolver merges on its tests alone
    budget_left    fewer reviews were made than the budget allows, the one more of the label included, or nothing
                   bounds them
    head_reviewed  a review of this very head was made
    """
    return _says("admission", **locals())


def standing(*, taken_up: bool, readable: bool, loss_told: bool) -> str:
    """What the result of an earlier review is to a later one. `open`: the Blockers it leaves are given to the later
    one. `lost`: nobody knows them, and the later review blocks. `taken`: a review between them has answered for it.

    taken_up   the result of another review says that it was given this one's: it settled each Blocker or kept it open
    readable   the result can be read
    loss_told  a review whose result can be read has said, in a published comment, that this one is lost
    """
    return _says("standing", **locals())


def scope(
    *, result_whole: bool, results_known: bool, pushed_known: bool, pushed_shown: bool, head_moved: bool
) -> str:
    """What a review reads: `since`, what the last review has not read (`reading`, for each file), or `whole`, the
    pull request again.

    result_whole   every result that is `open` (`standing`) is of a review that had read the whole pull request, itself
                   or with those before it, and there is one
    results_known  no result is `lost` (`standing`)
    pushed_known   git gives the diff from the commit it read to the head
    pushed_shown   that diff can be shown: no terminal control, and no `cut` (`display`) of a file the pull request
                   does not change any more, whose whole change nobody would be given instead
    head_moved     the head is another commit than the one it read
    """
    return _says("scope", **locals())


def reading(
    *, before_shown: bool, same_change: bool, same_base: bool, modified_since: bool, pushed_shown: bool
) -> str:
    """What a review that starts from the last one reads of a file the pull request changes: nothing more when it was
    `read`, what was `pushed` after that review, or its `whole` change.

    Every line of the pull request is so read once. Nothing counts as read that no reader was shown: of an image, a
    session is given the name, so when one line of it changes, or its mode, and makes it a script, nobody has read the
    others. What was pushed adds to a change that was read; it says nothing of a side that moved under it, by a merge
    of the base or by one that kept the files of the branch. Nor does it say anything when its lines are not shown, as
    when a script is pushed over an image: git takes the file for binary between the two heads.

    before_shown    the result of the last review records that the lines of its change of this file were shown (`seen`)
    same_change     that change is this very one: the same two versions, under the same two names
    same_base       that change starts from the same version, under the same name
    modified_since  the file is there at both heads, and what was pushed modified it
    pushed_shown    the diff of what was pushed shows its lines: it is neither `named` nor a `cut` (`display`)
    """
    return _says("reading", **locals())


def seen(*, given_whole: bool, lines_shown: bool) -> bool:
    """Whether the result of a review records that the lines of a file were shown, by it or by those it started from.

    given_whole  its sessions were given the whole change of the file; a file they were given less of, or nothing, is
                 one whose lines the last review recorded as shown (`reading`)
    lines_shown  the diff of the whole change shows its lines: it is neither `named` nor a `cut` (`display`)
    """
    return _says("seen", **locals()) == "yes"


def loss_carried(*, results_known: bool, loss_said: bool) -> bool:
    """Whether the next review is to block on the earlier ones whose result is lost, since this one told nobody.

    results_known  no earlier review lost its result: the Blockers it left open are known
    loss_said      this review was published, and so said which results are lost and what to do
    """
    return _says("loss_carried", **locals()) == "yes"


def display(*, known_type: bool, readable: bool, removed: bool) -> str:
    """What the diff shows of a file git takes for binary, which git itself shows nothing of: its lines are `shown`, or
    it is `named` to the sessions, or it is a `cut`, a file nobody read, which blocks.

    known_type  each of its versions is an image or a font, by its first bytes and by its name, in a plain file: what
                the mode makes a program or a link is none, whatever it holds
    readable    its lines, shown as text, hold no terminal control character
    removed     the pull request removes it: the default branch, where the sessions work, has its content
    """
    return _says("display", **locals())


def complete(*, lists_agree: bool, files_shown: bool, controls_found: bool) -> bool:
    """Whether the sessions are given the whole pull request.

    lists_agree     the diff and the list of files of GitHub name the same files
    files_shown     no file is a `cut` (`display`)
    controls_found  the pull request holds terminal control characters, and nothing of it is given
    """
    return _says("complete", **locals()) == "yes"


def verdict(
    *, input_complete: bool, results_known: bool, all_answered: bool, all_approve: bool, blocker_open: bool
) -> str:
    """The verdict of a review: `none` gives none, and the merge waits for one.

    input_complete  the sessions were given the whole pull request (`complete`)
    results_known   no earlier review lost its result: the Blockers it left open are known
    all_answered    the session of every part, the last time it was started, gave an answer that satisfies the schema
    all_approve     every part was approved
    blocker_open    a Blocker was found, or one of an earlier review is not settled
    """
    return _says("verdict", **locals())


def explained(*, approves: bool, names_blocker: bool, earlier_open: bool) -> bool:
    """Whether the answer about one part says all that it holds against it. Asked of each part by itself: a Blocker of
    another part explains nothing here.

    approves       the session approves its part
    names_blocker  it names a Blocker
    earlier_open   it was given an earlier Blocker and did not settle it
    """
    return _says("explained", **locals()) == "yes"


def resumable(*, input_complete: bool, all_answered: bool, all_explained: bool) -> bool:
    """Whether the next review may start from this one: all was read, and all that was found is in its result.

    input_complete  the sessions were given the whole pull request, themselves or with the reviews before (`complete`)
    all_answered    every part has an answer that satisfies the schema
    all_explained   every part says all that it holds against it (`explained`)
    """
    return _says("resumable", **locals()) == "yes"


def leaves(*, looked_for: bool, left_before: bool) -> bool:
    """Whether a run leaves an artifact of a name, by which the next reader finds it.

    looked_for   the run is to be found by this name: that of the request it answers, or that of the pull request it
                 goes on to review
    left_before  an earlier attempt of the run left it: an upload in its place takes it away first, and nothing would
                 name the run if it then failed
    """
    return _says("leaves", **locals()) == "yes"


def attempt(*, answered_now: bool, every_part: bool) -> str:
    """What an attempt of a run is to the reviews after it. `review`: it counts in the budget, and its result is read.
    `in part`: a part has no answer, so it is no review and nothing counts, but what the others found is in its result,
    which is read. `nothing`: it gave no answer.

    answered_now  the answer of a session that ran in this attempt was heard
    every_part    the session of every part handed its answer over and ended well, in this attempt or in one before it
    """
    return _says("attempt", **locals())


def rows(decision: Callable[..., object]) -> Iterator[tuple[dict[str, bool], object]]:
    """The whole table of a decision: every combination of its facts, with what it says."""
    names = list(inspect.signature(decision).parameters)
    for values in product((False, True), repeat=len(names)):
        facts = dict(zip(names, values))
        yield facts, decision(**facts)
