# Agent guidance for ai-architect-mcp-codebase

This is the former body of `CLAUDE.md`, moved here on 2026-09-08 so that it is read on
demand instead of being re-sent to the model on every turn (owner correction: CLAUDE.md
stays nearly empty; the host harness loads what it needs when it needs it). Nothing was
removed except the dangling "Global rules are imported, not restated here" sentence, whose
import lines were already removed in an earlier commit — with no lines left to import, the
sentence had nothing to point at.

See @CONTRIBUTING.md for the layer rules and coding standards.

## Environment quirks — these will cost you a session if ignored

- **This clone is live-mounted as the installed plugin.** `~/.claude/plugins/cache/.../0.9.x/target/release/ai-architect-mcp-codebase` symlinks here. Never `checkout`, `pull`, `stash` or build a different branch in it — the running MCP server dies. Work in a worktree: `git worktree add .claude/worktrees/<topic> -b <branch> origin/main`.
- The launcher verifies the release binary's SHA-256 against a pin. A dev rebuild breaks it unless `AI_ARCHITECT_SOURCE_CHECKOUT=1` is exported (it is, in `~/.zshenv`). A dead server shows only as `MCP error -32000: Connection closed`; the real message appears when running `bin/launch-plugin.sh` manually **with `CLAUDE_PLUGIN_ROOT` set**.
- `bin/ensure-binary.sh` pins the SHA-256 of `.claude-plugin/plugin.json` and of the `[package]` table of `Cargo.toml` (not the dependency tables, so a dependency bump leaves it valid). Both drift on a version bump or any `[package]` edit — run `python3 scripts/repin_bootstrap_digests.py` or CI fails.

## Commands

```bash
cargo test --lib                                    # unit tests
cargo test --test graph_accuracy                    # accuracy gate
cargo test --test suite iac_indexing::              # one integration file, by its name
cargo run --release -p bench-end-result --bin bench_end_result -- --all   # note the -p
```

The bench archives to `benches/runs/<ts>.md` (gitignored; force-add only a release manifest).
A new file in `tests/` is a module of `tests/suite.rs`, which refuses a file it does not
declare: 130 programs that each linked the whole server took most of a build (ADR-0061).
Only `graph_accuracy`, `artifact_bootstrap` and `repo_path_identity` stay programs of
their own, because a command or a document names them.
Exit 0 of the bench requires aggregate ≥0.85, every language with labels ≥0.75, and every such corpus measured whole. The `e2e` job runs it on the binary it built (ADR-0066). The runner rebuilds the server binary first and the `rust-self` corpus is pinned to a commit (`git_rev`), see `benches/README.md`.

## Gates that fail CI but not local runs

- **Doc-truth**: `scripts/check_doc_claims.py` fails the build when the test count or the coverage badge of the development page drifts from measured reality (100-test buckets). Crossing a bucket means updating that page **and committing it**.
- **clippy `--all-targets`** compiles `lib` separately from `unittests`: anything reachable only from `#[cfg(test)]` code, imports included, must itself be `#[cfg(test)]`-gated.
- **`install` reads the repository's latest release before it decides what
  to require** (`scripts/smoke_claude_plugin.py --installed`, the last command
  of `ci.json` `install`). The source is one request to the github.com page
  `https://github.com/cdeust/ai-architect-mcp-codebase/releases/latest`,
  redirects not followed: a `302` whose `Location` ends in
  `/releases/tag/v<X.Y.Z>`. No REST call and no token are used (the anonymous
  REST quota is 60 requests per hour per address, and hosted runners share
  addresses). The latest release is never a draft or a prerelease. Any other
  answer (another status, another `Location`, no network) fails the job: an
  unknown state is never read as "not released".
  - *Plugin version at or below the latest release*: the published contract,
    unchanged. The launcher must download the attested asset, verify its
    checksum and provenance, and answer the exact tool catalog of that tag and
    `health_check`. A missing asset or catalog fails, so a version that was
    skipped or lowered fails here.
  - *Plugin version above the latest release* (a release pull request, and its
    merge until the release is public, draft included): the launcher must fail
    closed: exit 1, one `FATAL: release asset unavailable:
    …/v<version>/…` line, curl's 404, nothing on stdout, no source build, no
    binary under `target/release`. The job then prints one line starting with
    `INSTALL: v<version> is not released yet;`. It proves that the plugin
    installs and refuses; it does not prove the download path. The tool
    catalog and `health_check` of that commit are the `e2e` job's (same
    commit, binary built from source), and the download path is proved by
    `release.yml`'s `publish_verified_release` and by the next `install` run
    after the release.
- **A run can be red though nothing is wrong with the change.** `job-retry.yml` starts such a
  job again, with the ones that depend on it, on `main`, on a tag, on the head of an open
  pull request and for a request to Claude whose issue is open. It leaves a run that a newer one
  of the same pull request stands for, and one that a person or a newer run cancelled. A newer run
  that goes on, and of which GitHub does not say for which pull request it is, could be stopped by
  the older one: that one waits for its end, and the log of the run `Job retry` names both. A run
  that GitHub does not give as it ended yet, or whose jobs it does not list so, is read again by the
  next sweep: each names on its last line the runs that it leaves to the next. After an hour the jobs
  that GitHub lists as they ended are judged without the others. When the log says that a person looks
  at the run, none of them starts again, or GitHub did not give the end of the run, or no answer
  about it, within 30 days: look at it yourself, and start a new one if its jobs never came. When it
  says that GitHub runs it again no more, start a new one too. In any other case do not start it by
  hand, and do not look for a cause in the change. Its annotations, or the step that failed, say which
  of the three it is:
  - GitHub had no machine: it looks for a quarter of an hour or more, then cancels the job
    ("The job was not acquired by Runner"). It starts again as soon as the run ends.
  - GitHub lost the job: "The hosted runner lost communication with the server", "The runner has
    received a shutdown signal", "GitHub Actions has encountered an internal error", or a first
    failed step that only asks for something (a checkout, an artifact) and wrote at its last
    attempt that no service answered. It starts again at once, and after a wait when the run was
    started again already.
  - What it asked did not answer: a notice `Claude session failure` that says `RATE_LIMIT` or
    `PROVIDER`, or `No answer`. It starts again after a wait as long as the run lasts, which
    doubles each time. The log of the run `Job retry` says until when. This counts on `main`
    alone. A step that asks a service with a command of its own (`apt-get`, `npm ci`, `cargo
    fetch`, `gh`, `git fetch`) starts it with `scripts/ci_silence.py`, which writes `No answer`
    when there was none. A new such step has to do the same, and take what it asks for before it
    builds. A host that `SERVICES` of `scripts/ci_github.py` does not name is added there: a name
    that was not found is a silence for those alone. A new word of `NO_SERVICE` needs evidence that
    no refusal has it, and its two cases in `test_ci_evidence_of_a_silence.py`. A refusal keeps the job red for a person: look at the last error in the log. The steps of
    `release.yml` and a few others wait for a person (ADR-0061, point 8, lists them).

  A session that may write in the repository (`claude.yml`) starts again only if it did not
  begin. Otherwise look at what it left, a branch or a pull request, then ask
  again in a new comment.

  A job that failed for the change is not started again, unless it depends on one that is:
  beside such a failure the others start one at a time, since GitHub's one other request
  starts every failed job. A job that runs whatever became of those it needs asks for them
  before it does anything else: failed there and nowhere else, it failed for them, and keeps none of
  them apart. `scripts/ci_job_retry.py` names these jobs and that step (`AGGREGATES`), and
  a test derives the jobs from the workflows: a new one, or one with another name, goes in
  that table, or in the test's list of the jobs that go on with work of their own. The
  list of workflows it listens to holds every other one that has runs of its own; a test
  compares the two. A step that runs a command never bears the name of one that only asks, and
  a job that runs a session ends with `scripts/ci_session_failure.py`: a test holds both. A session
  that gets a permission to write goes in the table `ACTS`, which a test derives too.
- **A decision is proved before it is delivered.** The server reads its decisions from
  `src/decisions/*.tsv`, the CI from `scripts/decisions/*.tsv`, and each file is what a program
  of `rattle/` prints. To change a rule, change its specification, its code and its theorems
  there, then commit the new output. Never edit a table, and never answer in a caller what a
  table answers. A new decision needs its program, with a change in each of the patches `rule`, `meaning`
  and `printing` of `rattle/weakened/`. ADR-0064 lists every decision, its facts and its answers.
- `scripts/ci_rattle.sh` proves what is committed: commit first, and leave no other file under
  `rattle/` or in the two folders of tables. It is the job `proof` of the Pipeline
  (`rattle-proof.yml`), no part of `regression`. Only the schedule of `rattle-record.yml`, on
  `main`, signs the record that spares a proof. A file that the script reads belongs to `FILES` in
  `scripts/proof_inputs.py`. That file also holds the text of each `BUILD.bazel` and the claim of
  a program: a new one takes the first from `build_file`, and copies `proofs/Guarantee.antt` from
  another program with its own name in it (ADR-0062).
- `rattle/surface.json` lists every file that turns a fact into a decision, and the resolver
  compares a merge by it. A new file that reads a table, asks a program that does, is named by
  one, or is started by a workflow of the list goes on it. `src/`, `Cargo.toml` and `Cargo.lock` are on it
  whole, so nothing is to add for a new file of the server (ADR-0062, point 17).
  `scripts/tests/test_decision_surface.py` says which is missing, and which has no more reason to be there.
- `JUDGES` in `scripts/ci_judges.py` lists what judges pull requests: the workflows that test, prove,
  review and merge, their scripts and tables, and this file. The resolver merges no change of
  one: it holds the merge, and the owner reads the change and merges it by hand (ADR-0062, point 22).
  Only the update of a pinned action to a later version passes, once GitHub gives its commit (ADR-0063).
  Say so in the body of such a pull request. `scripts/tests/test_ci_judges.py` says which file is
  missing on that list.
- The step that builds and runs programs of a pull request has no token and writes nothing that
  another step reads. A test refuses one that gets either
  (`scripts/tests/test_rattle_workflows.py`).
- Only `build-cache.yml` writes the build caches, on a schedule of `main`. A `cache/save` step in
  another workflow writes an entry that no pull request can read (ADR-0061).
- CI catches blast radius that local gates miss — activating a resolver path can break a cross-repo defense test. Watch the run, don't assume.

## Etiquette

Conventional commits, staged file-by-file, never `git add -A`. One PR per concern. A pull
request merges when CI is green and the review's last verdict on its head is an approve;
the owner does not gate merges by hand. One kind is theirs: a change of a file that judges pull
requests (`scripts/ci_judges.py`, ADR-0062, point 22), but for a later version of an action (ADR-0063). The resolver holds it, says which file, and
the owner reads it and merges it. CI is the authority: it exists to catch regressions and enforce the
engineering standards.

## CI contract for agents and routines

This section binds every agent that works on this repository: an interactive session,
a scheduled routine, the local manager. It follows the contract of `cdeust/Cortex`, the
source of truth for CI. Where the prompt of a routine is less restrictive, this section
wins: the prompt was written before the contract, and the repository's own standards
apply. It never widens what a prompt allows.

1. **The review verdict decides the merge.** The `PR Review` workflow runs from the files of
   the default branch (ADR-0065) and ends with the step `Verdict approve` or `Verdict block`.
   The resolver reads that step, and never a comment: the comments of the review, posted by
   `github-actions[bot]`, are for readers. It merges a pull request whose last review covers
   its head and approves, and whose required checks are green; a last review without a verdict
   holds it, and so does a run started again that finds something after it. The resolver reads
   all of this a second time before it merges, and the threads, where `main` is, the title, the labels
   and the base once more as its last questions. When `main` moved meanwhile it judges everything again
   (ADR-0065, point 18). The review has no
   size limit: a large diff is reviewed in parts, and each part must be approved. Two cases
   differ: a Dependabot update the resolver classes as low risk (one commit signed by GitHub,
   minor or patch only, dependency manifests and lock files only, nothing under `.github/`)
   merges on green required checks without a review, and a title that contains "do not merge"
   is never merged. A review thread that a person with a role on the repository opened and
   nobody resolved holds the merge of any pull request. Resolve a thread only when its finding
   is settled, right after the push that settles it: GitHub starts nothing when a thread is
   resolved, so without a push run the last `Pipeline after merge` of the head again. A pull
   request that changes what judges pull requests waits for the owner, who merges it by hand
   (ADR-0062, point 22). That is the merge chain and both reviews with every file they load,
   `CLAUDE.md`, `CLAUDE.local.md`, `AGENTS.md` and `.claude/` in any folder, the documents they
   name (this file, `CONTRIBUTING.md`, `SECURITY.md`, `docs/ASSURANCE-CASE.md`,
   `docs/security.md`, `benches/README.md`) and the keys `low_risk_files` and `docs_paths` of
   `ci.json`; `scripts/ci_judges.py` has the list. An update of the pinned actions does not
   wait for the owner when each line that differs in these files pins the same action to the
   commit that GitHub gives for a later version (ADR-0063). Write a pin with its exact version,
   `uses: owner/name@<commit> # v1.2.3`, never `# v1`. No agent merges by hand or enables
   auto-merge. The `Claude security review` is advisory: once for each pull request, it reads
   the diff and posts its findings as `github-actions[bot]`, which the resolver never reads.
   Treat a finding as a report to verify; it holds no merge.
2. **Three reviews per pull request,** but for Dependabot's, which no number bounds since it
   answers no review (ADR-0063). The budget counts the review runs of the pull request whose
   every part handed an answer over, so a push to an open pull request spends one. The same head is
   not reviewed twice. The `claude-rereview` label grants one more review, of the same head
   too; it is the owner's to set, and the next push or a re-run uses it. A later review reads
   what the last one has not read of each file, and answers for the Blockers the reviews
   before left open. When the result of an earlier review cannot be read, the review blocks,
   names that run and says what to do. Push once per verdict, with every blocker of that
   verdict fixed, and never while a `PR Review` run is in progress on the pull request: the
   review would land on a commit that is no longer the head.
3. **After the third review the pull request is not reviewed again.** What the last
   review accepted merges; what it did not goes to a refinement pull request on a new
   branch, which has a budget of its own. When the head never got an approve, the same
   commits go to `<branch>-r<N>`: open a pull request with the same title and body plus a
   "Continuation" section naming the old one, leave one "Continued in #n" line on the old
   one, close it. A forced push of any kind, `--force-with-lease` included, is never
   used: it does not reset the budget and it rewrites a branch another agent may hold.
4. **No comparison with the main branch.** Do not measure how far a branch is behind, do
   not rebase a pull request branch onto the main branch, do not use the branch-update
   button or its API, and do not write that a pull request is late: a late pull request
   merges. There are two exceptions. A real conflict (`mergeable_state` is `dirty`): merge the
   main branch into the branch with a merge commit, resolve it, rerun the touched tests,
   check that the merge did not change the meaning of either side, and push normally. And a
   merge that the resolver holds with a notice that asks for the main branch: the merge of the
   two would have decisions, or files that prove them, which nobody judged together
   (ADR-0062, point 16), the pull request was tested while it went into another branch
   (point 19), or its run was judged by files that the main branch did not have then
   (point 22). Merge the main branch into the branch with a merge commit and push it: the
   run of that head judges them. An approve is of one head, so the merge starts again once
   that head has its review as well. When the three reviews are spent, it goes to
   `<branch>-r<N>` as in rule 3, or the owner sets `claude-rereview`.
5. **One pull request in flight.** A pull request is in flight while a check runs on it, a
   review runs on it, or an approve waits for the merge. While one is in flight, open no
   other pull request (issue, relaunch or next slice) and push to no other branch. A pull
   request under rule 7 is not in flight.
6. **No comment after an approve.** No reply to the notes, no summary, no acknowledgement.
   Notes marked "no action before merge" go to a follow-up pull request after the merge.
   Before an approve, comment only with a pushed fix, a hold, or the continuation line
   of rule 3. Never write a line that begins with `Verdict:`: a reader would take it for the review's.
7. **Owner decisions are left alone:** a pull request on the branch
   `ci/budget-counts-contract-reviews`, anything labelled `hold` or `do-not-merge`, a draft.
8. **The work is verified before the pull request exists** (Cortex ADR-1132). Before
   opening a pull request, and before each push to one, run the `unit` and `regression`
   commands of `ci.json` (`bash scripts/ci_unit.sh` compiles once and runs every test on
   this machine; the hosted Pipeline divides the same tests between runners) on a clean copy of the commit, a worktree under
   `.claude/worktrees/` (a `git archive` is not one here: tests of the `regression`
   command call git), plus what the change needs beyond them, and put each command with
   its passed, failed and skipped counts in the pull request body. A change of `rattle/`, of a
   table or of a file in `FILES` also needs `bash scripts/ci_rattle.sh`, the job `proof`.
   A command the session cannot run is named there with the reason. The hosted Pipeline
   stays the gate; it is not the place to find out whether a change works. After a
   conflict merge under rule 4, the touched tests are enough. A changelog or
   documentation entry is pushed with the change it records; documentation is pushed
   alone only to fix a blocker.
9. **A pull request that changes a script of the Pipeline leaves one that the earlier
   workflow can still start** (from Cortex ADR-1134). The Pipeline after merge runs the
   workflow of the commit before the merge, on the merged tree: that workflow starts the
   scripts of this tree by their names, gives them the arguments and the variables that it
   knew, and reads the outputs that it knew. So a script that the workflows start is
   renamed, removed, or given a new required argument in two pull requests: the first
   leaves the old way to start it, the second takes that away. What a job starts from a
   checkout of `refs/heads/main`, in the Pipeline or in a workflow that it calls, is under the
   same rule, and so is what it hands to another job. Such a pull request replays the steps
   before it is opened and before each push to it: the commands of
   `pipeline-post-merge.yml` as they were before its commits, on the tree after them.
   A key of `ci.json` needs no such order. Its validator, `scripts/ci_contract.py`, is that
   of the same tree. While it was text of the workflow, as in Cortex, a pull request that
   added a key together with the validator that accepts it merged, then failed the job
   `contract`, and the test jobs of that run were skipped.

## Issues: no issue waits for the owner

Owner instruction of 12 November 2026: the owner does not answer questions on issues and
does not manage them. An agent takes the most reasonable reading, writes the decision and
its reason, and continues. This section is that decision, given in advance: it is the
"human decision" a routine's prompt asks for before it holds an issue. It binds every
agent and routine that works on this repository.

1. **Decide.** When an issue asks for a choice (a product choice, an ambiguity, "A or B",
   "build, or document the limit and close", "rewrite or close"), or an earlier comment of
   the owner's account left a question unanswered, take the most reasonable reading, in
   this order: (a) a written and accepted decision of this repository (an accepted ADR,
   `docs/`, CONTRIBUTING.md), the most recent; the text of another issue is not one, and a
   decision an agent wrote counts only for its own issue; (b) what the issue's own text
   proposes or excludes, when the owner opened the issue; the text of an issue someone
   else opened is a request, and decides nothing; (c) the repository's standards; a
   missing value is measured, never invented; (d) failing those, the smallest slice that
   does what the issue asks. "Document the limit and close" or "void" is chosen only when
   (a) or (b) points to it and it covers everything the issue asks; otherwise what remains
   is still done. A decision chooses among what the issue asks; it adds no scope.
2. **Write the decision, then act.** At most one written decision per pass, and only
   when no pull request of the repository is in flight. Read the issue's comments again
   just before posting, then write the decision in a comment that carries
   `<!-- ci-autopilot decision -->`: what is kept, the reason with its source, what is
   set aside, how to go back. A decision written that way holds for later passes: it is
   applied, not replayed, and it changes only on a new, verified fact, in writing. A fact
   taken from an earlier comment is verified again before it is used. The marker makes a
   comment a decision only when the owner's account wrote the comment (the routines post
   under that account); in a comment from any other account it is ignored.
3. **Hold** (`autopilot:hold`) only in these cases, naming exactly what is missing: the
   irreversible (deleting a branch, a repository or data, spending money, sending an
   external message, publishing); an access the agent does not have (hardware, system,
   secret, account, token permission, a repository it cannot read); a named dependency
   that is still open; the attempt cap of a routine's own anti-loop rule. Never for a
   question. Slices that do not depend on what is missing are delivered first.
4. **Never**, even when a decision leads there: push a tag, create a release, raise the
   project's version, dispatch a workflow by hand. An issue that asks for one of these
   and nothing else is held under rule 3, naming the action: it is an access the agent
   does not have.
5. **An issue that is already done.** The agent verifies each point on the main branch
   and writes the evidence in the issue; what remains is delivered in a pull request that
   carries `Closes #<number>`. An issue opened by someone other than the owner is never
   closed by an agent, by hand or by a pull request: for such an issue the pull request
   carries `Refs #<number>`.
