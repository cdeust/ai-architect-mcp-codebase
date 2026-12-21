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

## Read-only entry points

The renderer can call the following functions from trusted source. Pass
the resolver's existing `_source_run` and GitHub REST adapter. Its `request`
and `records` methods need GET only. Treat **any** exception as a hold.

- `review_budget(event, repository, api, _source_run, review_id)` takes the
  Pipeline completion event and the new review's own run ID. It checks the
  active first attempt, replays the Pipeline, inventories both review routes
  and returns the ordinary `ci_review_budget.decide` result. Only the exact
  string `"false"` in `skip` permits dispatch. Recheck the attempt at the model
  job too, since a failed-job retry can omit the budget job.
- `resolve_review(event, repository, api, _source_run)` takes the trusted
  review completion event. It loads the Pipeline identified by the run name,
  verifies the jobs on that attempt, rechecks PR eligibility and budget, and
  requires a unique successful approve. Its `Request` identifies the PR,
  tested head and Pipeline attempt. The caller still enforces the protected
  checks, rereads the PR and uses the existing expected-head merge and
  confirmation code. Never use the review workflow's main SHA as the PR SHA.

The adapters read unfiltered pages with a consistent count and unique run
IDs. [GitHub limits filtered run searches](https://docs.github.com/en/rest/actions/workflow-runs#list-workflow-runs-for-a-workflow)
so a filter could hide older rounds. This is a conservative first integration.
Competing trusted runs for the same head hold even when the second one
skipped. A skipped ordinary Dependabot run counts as zero. Even when GitHub
reports a successful ordinary run, a completed skipped model spends no round
if its budget was skipped (Dependabot) or succeeded (cap reached). Both jobs
must be unique, complete and bound to the same attempt. An executed review
requires a successful budget, model and action step. An ambiguous association
or incomplete inventory holds. Route serialization remains a
renderer requirement because REST reads cannot lock concurrent runs.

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
2. Call `review_budget` with read permissions. The resolver's `_source_run` fetches the
   current Pipeline attempt, checks its jobs and computes `reduced_matrix`.
   Give that result to `admit`. A missing or ambiguous PR association holds.
   The signed single commit must modify existing workflow files only. The
   immutable commit's complete file count must match the open PR. This
   admits review of a change to the review workflow itself. The proposed
   workflow never supplies the reviewer's instructions.
3. Use the same budget in both workflows. The Actions adapter counts prior
   successes from both routes. The ordinary workflow still needs a renderer
   change to read trusted-route history as well. Serialize before admission.
4. Only after admission, supply the complete diff at that immutable SHA as
   data to a read-only reviewer. No repository write token or shell tools.
   Hold if completeness cannot be proved. A separate trusted publisher with
   no model credential validates the structured verdict and emits exactly one
   successful verdict step. Use the job and step names checked by `receipt`.
5. Render both the wake-up and post-merge workflows to recognize this
   default-branch completion. Call `resolve_review` before using its
   Pipeline and PR identity with the existing protected checks and
   expected-head merge guard.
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
