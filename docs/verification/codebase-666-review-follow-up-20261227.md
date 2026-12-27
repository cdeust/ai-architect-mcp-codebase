# PR #666: follow-up of the independent review

Baseline: `02f2d71c3e8c21264d430be1198141496baa1caf`, December 27, 2026.

* Merge qualification records the immutable Git base of the tree it actually constructed. The comparisons with main use that base, not a ref later refreshed by reading the review. If the final PR reading names a different base, the two qualifications are made again without changing the Pipeline or review policy. A repeated identical disagreement ends without a merge rather than polling indefinitely. GitHub still binds its merge request to the head alone; this is not an atomic base-and-head transaction.
* The moved coverage and merged-hunk fact adapters stay on the Rattle decision surface. The surface-list check follows their module imports, including a renamed coverage module. No Rattle decision table, proof program, or Gate threshold changed. An exact-candidate native proof remains required.
* The README badge and accessible alt text show 94%, the integer floor of the last measured 94.98% coverage, with 2,939 tests. Evidence: [Pipeline 51793649112, unit aggregation](https://github.com/cdeust/ai-architect-mcp-codebase/actions/runs/51793649112/job/160122338838#step:5). This is not a new coverage measurement or a change to the 90% minimum.

Local verification used the isolated checkout, no model, and no hosted workflow: nominal final-read ordering; normal main advancement by a documentation commit and qualification against the same Pipeline; docs-only matrix; ordinary review completion; earlier merge receipt; exact surface-list equality and a module rename; the README's existing coverage and test-count claim functions using the recorded measurement. All passed. Full Pipeline, native Rattle proof, and a new Rust coverage measurement were not run here.
