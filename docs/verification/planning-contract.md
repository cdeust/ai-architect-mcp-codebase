# Codebase evidence in Architect OS planning

Architect OS owns the accepted Intent, the Spec invocation and the decision
to approve a Plan. Codebase supplies observations. Spec may use them to
qualify a draft. Neither the presence of a symbol nor a supplied HTTP fact
proves runtime behavior or supplies a decision.

The checks follow the [Rattle example](https://github.com/anthropics/rattle/blob/main/rattle/examples/exprc/README.md)
of stating the contract independently of implementation. These are executable
examples and counterexamples. They establish no formal proof about arbitrary
inputs, compiler correctness or machine code.

| Boundary | Required observation | Counterexample |
|---|---|---|
| Checkout → compiler facts | Pinned source and supplied bytes match exactly | A clean checkout with native CRLF shifts UTF-8 ranges |
| Sealed graph → HTTP | Only the two fixture pairs, no approval, four unchanged fingerprints | Changing either snapshot or manifest returns unknown without a correlation |
| Intent → Define | The host re-reads the accepted bytes before starting Spec | An edit after the fixture decision is refused |
| Codebase → Define | Fresh indexes agree on the ordered packet, including exact symbols and producer | A tie at the retrieval limit must not let insertion order select a different symbol |
| Define → Spec | Both schemas accept the projection and the bundle acknowledges its digest | HTTP fields and approval fields are refused. Adding or removing evidence on resume is refused |
| Plan preview | The same pending Plan with and without graph context | The installed release pin refuses the development binary |
| Behavior contract | An independent validation plan can be bound to the policy as a Plan input | Missing independent validation blocks that policy. Complete inputs still carry `not_executed` |

## What to reuse from Rattle

Rattle [rejects unproved dependencies and checks the whole program](https://github.com/anthropics/rattle/blob/main/rattle/bazel/proofs.bzl#L225-L300)
in a proved build. Its [publication rule](https://github.com/anthropics/rattle/blob/main/rattle/bazel/rules.bzl#L200-L253)
copies the executable that passed the verdict so a later build cannot replace it
through a symlink. Its [formal model and assumptions](https://github.com/anthropics/rattle)
apply to Rattle MIR and x86 Linux. This Rust server and the TypeScript consumers
cannot inherit those guarantees by calling Rattle.

A closed decision can use a proof all the same. When its inputs are few and
finite, a proved program prints the decision for every combination, and the
consumer reads that table instead of holding the rule. The verdict of
`codebase_verify` and the nine facts behind it work this way
([ADR-0062](../adr/ADR-0062-every-fact-comes-from-a-proof.md)), and so do the
other decisions of the server and those of the CI
([ADR-0064](../adr/ADR-0064-every-decision-of-the-server-and-the-ci-is-proved.md)).
The proof covers
the rules and the printing, over any number of rows. It doesn't cover what a row
of the graph says.

The equivalent enforcement point belongs in Architect OS. The following is a
proposal for the host, with no change to the current wire formats.

1. Keep the approved Intent and reviewed Spec as the source of acceptance
   criteria. Spec describes the inputs, expected outcome, assumptions and a
   counterexample for each. Codebase can identify affected declarations and
   gaps. Its observations are optional and cannot discharge a criterion.
2. At Plan review, use the [existing coverage and manifest checks](https://github.com/cdeust/architect-os/blob/36798385601734b134ec211aa808913ad6a20204/tools/plan/src/application/prepare.ts#L56-L172).
   Bind each required acceptance ID to an independently reviewed check and
   its prerequisites. Select checks through trusted host policy. Never
   execute the [proposal's verification text](https://github.com/cdeust/ai-architect-mcp-spec/blob/a7277de4b8d29b7f2c144cf9e0108f15bc9dc934/packages/orchestration/src/types/plan-review.ts#L207-L216).
3. Before delivery, the host runs those checks on the exact candidate in
   isolation, keeping its expectations and receipts outside candidate control.
   Record the approved input digests, candidate tree, checker version, dependency
   and fixture digests, observed outcomes and resulting artifact digest. Replay
   the full required set against that identity. Missing, stale, skipped or
   weakened required checks hold delivery. A new build needs its own verdict.
   Keep the existing review and owner approvals.

For example, the supplied GET and POST declarations must match exactly.
Changing only the manifest must remove both matches. A test that claims
runtime reachability would need a separate application-level observation.
Neither declaration check could satisfy it.

## Replay result

On macOS arm64, four fresh JHipster indexes at Codebase `6338477` gave
four different Define digests and 11–12 symbols for the identical Intent
in the probe. Each graph had 17,575 nodes and 12,049 edges. Both cutoff
tests failed before the fix. At equal scores, BM25 chose by document address
and vector search preserved graph scan order. Rank fusion had already
consumed those positions by the time the final sort ran.

Ordering ties by qualified name before both cutoffs gave one digest and the
same 12 symbols across four fresh indexes. The graph counts were unchanged.
Compare digests within each binary because the packet includes the producer
hash. Existing BM25 indexes without the fast field keep their previous
ordering until rebuilt. This experiment covers the pinned fixture and Intent.

## Reproduce

Run the checkout regression with `python3 -B -m unittest scripts.tests.test_ci_environment`.
The Windows environment job also runs the exact HTTP check in
`scripts/smoke_jhipster_http.py`. Use the JHipster revision and supplied facts
in [the fixture](../../scripts/fixtures/jhipster-http/README.md).

For cross-project verification use trusted, built source trees, including
Architect OS's TypeScript loader, contracts and sandbox, and Spec's workspace
dependencies and runtime bundle. Provide an isolated runtime and run directory
with a private empty `tmp` inside it, plus a short private directory for native
sandbox sockets. Use the same candidate version as the target platform pin.

```sh
node --import "$OS/node_modules/tsx/dist/esm/index.mjs" \
  scripts/verify_planning_contract.mjs "$OS" "$SPEC" "$BINARY" "$JHIPSTER" "$SOCKETS"
```

The probe uses `ARCHITECT_OS_RUNTIME_ROOT` and `ARCHITECT_OS_RUN_DIR`.
It injects the development binary digest and optional graph reader in the test
process. It starts the real Spec bundle with a synthetic Intent and stops at
the first model request. Plan comparison uses the separate Architect OS
`first-plan` example. The probe neither supplies model answers nor tests a
hosted approval. The optional reader is injected at the Define driver boundary.
The hosted entry point at the revision above does not install it. No production
pin, account or workflow changes.

## Replay acceptance checks under Architect OS

Use the trusted Architect OS branch containing the binding contract in
`docs/plan.md` (tested at `c5bf04fb28705cb39390cbf1df43f371aa2dd1cc`)
and a trusted copy of this script. Install and typecheck that workspace as in
its development guide. Set `CODEBASE` to this checkout and `SOCKETS` to a
short, private directory outside the runtime for the native sandbox sockets.
Run from the root of Architect OS in its admitted environment.

```sh
./aos -- node --import "$PWD/node_modules/tsx/dist/esm/index.mjs" \
  "$CODEBASE/scripts/verify_acceptance_checks.mjs" "$PWD" "$SOCKETS"
```

The [replay](../../scripts/verify_acceptance_checks.mjs) prepares a synthetic
Define handoff and a supervised Plan for one criterion. The host policy
requires the Angular checksum before the Spring checksum. Both pins are
from the [JHipster witness](../../scripts/smoke_jhipster_http.py) at
`5b7a23d`. The replay compares the host's emitted Step and policy digests,
runs both commands under the actual checker profile and requires
`FACT_BYTES_CHANGED` after flipping one bit of a private Spring copy.

This exercises Plan preparation and the sandbox adapter. The Plan stays
pending. The replay makes no approval or delivery request. The checks
establish fixture identity only. Use the separate HTTP witness to
validate Codebase's route projection. The host's Step scenarios cover
admission, prerequisite failure and candidate changes before commit.
