"""What the merge of a pull request gives main, and what its run judged, both read by git (ADR-0062).

GitHub makes a test merge when it likes, and lists 3000 files of a pull request at most. Here the merge is made with
main as main is now, the commit that the run judged is the one that GitHub keeps with the run, and the files that a
change touches are all of them, however many: git compares two trees.
source: https://docs.github.com/en/rest/pulls/pulls#list-pull-requests-files, "a maximum of 3000 files"
"""

from __future__ import annotations

from functools import cache
import json
import re

from ci_action_pins import Change, updates_alone
from ci_decisions import decide
from ci_git import GitFailed
from ci_github import PostMergeError, Refused, Unanswered, require
from ci_judges import judges_changed
from ci_steps import go_on
from proof_inputs import LIST, WORKFLOW as PROOF, surface_of


def ran_on(run, repository):
    """What a run of a pull request ran on: the number of its pull request, and the merge that GitHub made of the head
    into the base of that moment. None when GitHub does not say it.

    GitHub keeps with a run each workflow that it called and the commit that it took it from. The Pipeline calls the
    proof with `./`, so from its own commit: GitHub then writes that commit in `path`, and in `ref` the merge of the
    pull request, which has its number. Any step can leave an artifact, and none can write this. The Pipeline of another
    branch, though, can call the proof of a commit that it chooses. A call of a digest has no `ref`, and one of a
    branch, or of the merge of another pull request, has its name in `path`. So one call that is not of the run's own
    commit, and nothing says what the run tested.
    source: https://docs.github.com/en/rest/actions/workflow-runs#get-a-workflow-run, `referenced_workflows`, with
    the example `workflow-run` of the same description (npm @octokit/openapi 24.0.0), and runs 51566678002 and
    51566064895 of this repository, which the list of the runs gives with it too"""
    ours = re.compile(re.escape(f"{repository}/.github/workflows/") + r"[^/@]+@([0-9a-f]{40})")
    said = set()
    for call in run.get("referenced_workflows") or ():
        commit = ours.fullmatch(call.get("path") or "")
        merge = re.fullmatch(r"refs/pull/([0-9]+)/merge", call.get("ref") or "")
        if commit is None or merge is None or commit[1] != call.get("sha"):
            return None
        said.add((int(merge[1]), commit[1]))
    return said.pop() if len(said) == 1 else None


class MergeResult:
    """The merge of the head that a run tested, into main. `clone` makes the repository of git once one is needed."""

    def __init__(self, run, repository, clone):
        self.run, self.repository = run, repository
        self.git, self.judged = cache(clone), cache(self._judged)

    def make(self):
        """The commit of main that the merge is made with, which is where main is when this is asked, and the tree of
        the merge, None when the two conflict."""
        self.main = self.git().fetch(self.run["head_sha"])
        self.tree = self.git().merged(self.main, self.run["head_sha"])
        return self.main, self.tree

    def gives_main(self):
        """The path of each file that the merge made last changes in main."""
        return self.git().changed(self.main, self.tree)

    def was_tested(self):
        """The path of each file that the run tested a change of: what the merge that it judged changes in its base."""
        commit, base = self.judged()
        return self.git().changed(base, commit)

    def surface(self, of):
        """What turns a fact into a decision in a commit or a tree (rattle/surface.json)."""
        return surface_of(lambda *command: self.git().run(*command).stdout, of)

    def _tested(self):
        """The commit that the run tested, as GitHub keeps it, whatever the jobs of the run say (`ran_on`). The run
        called the proof of it too."""
        told = ran_on(self.run, self.repository)
        require(
            told is not None
            and any(row["path"].startswith(f"{self.repository}/{PROOF}@") for row in self.run["referenced_workflows"]),
            "GitHub names no commit for the proof of this run",
        )
        return told[1]

    def _judged(self):
        """The commit that the run judged, brought here, and its base: it is the merge of the tested head into the
        branch that the pull request went into then. The event of the run names the base of today, not the one of then.
        """
        commit, git = self._tested(), self.git()
        git.run("fetch", "--quiet", "--no-tags", "--filter=blob:none", "origin", commit)
        parents = git.run("rev-parse", f"{commit}^@").stdout.decode().split()
        head = self.run["head_sha"]
        require(parents[1:] == [head], f"{commit}, which this run judged, is not the merge of its head")
        return commit, parents[0]


# What is known of the merge when nothing was read.
FACTS = (
    "read",
    "merges",
    "of_main",
    "keeps_judges",
    "updates_alone",
    "by_mains_judges",
    "by_updated_judges",
    "is_mains",
    "is_judged",
)
NOTHING = dict.fromkeys(FACTS, False)


def _named(names):
    """A name is a text of the pull request: written as JSON, no byte of it ends the line."""
    return ", ".join(json.dumps(name) for name in names)


def _judges(merge, api, sides):
    """What judges pull requests and differs between the two sides that `sides` gives, and what the update of an action
    is there (ADR-0063), each read once it is asked."""

    @cache
    def changed():
        return judges_changed(merge.git(), *sides())

    return changed, cache(lambda: updates_alone(Change(merge.git(), *sides(), changed()), api))


def _facts(merge, api):
    """The facts of the decision, each read when it is asked; what a merge that waits is about; and what is said of one
    that goes on."""
    main, tree = merge.make()
    if tree is None:
        return {**NOTHING, "read": True}, {}, tuple
    git, surface = merge.git(), cache(merge.surface)
    given, given_updates = _judges(merge, api, lambda: (main, tree))
    # The run took them from the commit that it judged. That commit has its base's when it changes none.
    had, had_updates = _judges(merge, api, lambda: tuple(reversed(merge.judged())))
    require(surface(tree), f"the merge has no {LIST}")

    def apart():
        both = surface(tree).items() ^ surface(merge.judged()[0]).items()
        return _named(sorted({path for path, _ in both}))

    def judged_by():
        commit, base = merge.judged()
        but = ", but for the actions that it updates" if had() else ""
        yield f"the merge is the tree {tree}; {commit} was judged, by the judges of main's {base}{but}"
        yield from (f"what judges runs a later version of an action: {one}" for one in given_updates().told)

    facts = {
        "read": True,
        "merges": True,
        # The unit, end-to-end and install jobs have no digest to compare. They ran with this base.
        "of_main": lambda: git.was_at(main, merge.judged()[1]),
        "keeps_judges": lambda: not given(),
        "updates_alone": lambda: given_updates().alone,
        "by_mains_judges": lambda: not had(),
        "by_updated_judges": lambda: had_updates().alone,
        "is_mains": lambda: surface(tree) == surface(main),
        "is_judged": lambda: surface(tree) == surface(merge.judged()[0]),
    }
    abouts = {
        "hold_other_base": lambda: merge.judged()[1],
        "hold_owner": lambda: given_updates().about,
        "hold_other_judges": lambda: had_updates().about,
        "hold_stale": apart,
    }
    return facts, abouts, judged_by


def is_proved(merge, api):
    """Go on when the run tested the head with a commit of main, by main's own judges, and what the merge gives main
    was judged (ADR-0062). The update of an action that these judges run makes no other judge of them (ADR-0063): `api`
    asks GitHub for the commit of its version. Every merge asks this, one that needs no review as well. Each time it is
    asked the merge is made anew, with main as it is then. GitHub pins the head of a merge, and not the main that it
    goes into: the resolver compares `merge.main` with main before it asks for the merge."""
    about = ""
    try:
        facts, abouts, judged_by = _facts(merge, api)
        answer = decide("merge_gate", "together", **facts)
        about = abouts[answer]() if answer in abouts else ""
    except (Unanswered, Refused, GitFailed, OSError):
        # Nothing is known of the pull request, and no push to it would change that.
        raise
    except (PostMergeError, ValueError, TypeError, AttributeError, KeyError) as exc:
        about = str(exc) if isinstance(exc, PostMergeError) else repr(exc)
        answer = decide("merge_gate", "together", **NOTHING)
    go_on("merge_gate", "together", answer, about)
    for line in judged_by():
        print(f"post-merge: {line}")
