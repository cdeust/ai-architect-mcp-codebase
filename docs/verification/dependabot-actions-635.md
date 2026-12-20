# Dependabot Actions review admission · #635

**Local contract, awaiting integration in the shared CI renderer.** Nothing in
this change starts a model, changes a credential, grants approval or enables a
merge. In [#629](https://github.com/cdeust/ai-architect-mcp-codebase/pull/629),
[Pipeline passed](https://github.com/cdeust/ai-architect-mcp-codebase/actions/runs/50289600481)
and [both review jobs skipped](https://github.com/cdeust/ai-architect-mcp-codebase/actions/runs/50289600490).
[GitHub preserves the original Dependabot restrictions on reruns](https://docs.github.com/en/code-security/reference/supply-chain-security/troubleshoot-dependabot/dependabot-on-actions).
The ordinary review reads a PR event. The resolver also searches for a review
whose workflow head is the PR head. A default-branch review has a different
workflow head, so changing only the trigger would leave the PR on hold.

## Proposed renderer contract

Update the shared `zetetic-team-subagents` review assets and
`templates/ci/pipeline.yml` together. The generated workflows here tell
maintainers to edit the template. The portable checks in
`scripts/ci_review_actions.py` separate admission from the verdict.

1. Trigger a separate `claude-actions-review.yml` on completed Pipeline runs
   using [workflow_run](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows#workflow_run).
   Serialize by repository and PR across both review routes. Use trusted
   default-branch files at the review run's `github.sha` only. Never restore
   PR caches, load artifacts, check out a PR or execute a changed action.
   Bind the run name to the triggering Pipeline's GitHub metadata in the
   exact form `Actions review #<PR> <head SHA> <Pipeline ID>.<attempt>`.
2. Run the resolver's `_source_run` with read permissions. It fetches the
   current Pipeline attempt, checks its jobs and computes `reduced_matrix`.
   Give that result to `admit`. A missing or ambiguous PR association holds.
   The signed single commit must modify existing workflow files only. The
   immutable commit's complete file count must match the open PR. This
   admits review of a change to the review workflow itself. The proposed
   workflow never supplies the reviewer's instructions.
3. Before any model call, combine successful review records for the same PR
   across both routes, deduplicate by run ID and call `ci_review_budget.decide`
   once. Preserve the three-round cap and owner label. Account for older
   heads using their original run identities. Refuse an incomplete history,
   a pending review or an already reviewed head. Block review reruns at the
   model job itself, including retries of failed jobs that skip budget setup.
4. Only after admission, supply the complete diff at that immutable SHA as
   data to a read-only reviewer. No repository write token or shell tools.
   Hold if completeness cannot be proved. A separate trusted publisher with
   no model credential validates the structured verdict and emits exactly one
   successful verdict step. Use the job and step names checked by `receipt`.
5. Render both the wake-up and post-merge workflows to recognize this
   default-branch completion. Re-read the exact triggering Pipeline through
   `_source_run`, repeat `admit`, and read the review by its numeric ID with
   `receipt`. Require the most recent review of this head, a unique approve,
   the existing protected checks and the usual expected-head merge guard.
   A block, missing field, API failure or mismatch holds the merge. Never
   fall back to an older approve. Keep `.github/` excluded from low risk.

## Evidence still required

Run `python3 -B -m unittest discover -s scripts/tests -p 'test_ci_review*.py'`
and the same command with `test_ci_low_risk*.py`. The #635 tests execute
the repository's actual Pipeline verifier and budget with synthetic GitHub
responses. They cannot establish GitHub event delivery, model availability,
review history completeness, or resolver activation. Before enabling the
route, verify the generated assets together and observe a native signed
Dependabot update, a skipped or failed model, and a head change between
admission and resolution. A failed review must leave the merge on hold.
