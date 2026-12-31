# Roadmap

What this project intends to do, and intends **not** to do, over the next year.
It is a statement of direction, not a commitment to dates: a roadmap exists so
that a potential user or contributor can tell whether the project is heading
somewhere they want to depend on.

*Required by OpenSSF Best Practices silver criterion `documentation_roadmap`.
Status of what already works is in
[limits.md](limits.md#status); what shipped is in
[CHANGELOG.md](../CHANGELOG.md).*

## 1. Graph fidelity before graph breadth

The product claim is that an agent can trust the graph more than it can trust a
grep. That claim is only as good as the measured accuracy of the edges, so
fidelity work outranks new languages and new tools.

- Keep ratcheting the structural accuracy floor in `tests/graph_accuracy.rs`.
  The gate is already blocking in CI; each parser fix raises the floor rather
  than adding an exception.
- Close the per-language resolution gaps surfaced by the head-to-head eval
  (`benchmarks/eval_headtohead/`), one language lane at a time, with the eval
  re-run as the evidence rather than a claim in a PR description.
- Extend `Uses` / call-edge extraction to the constructs each language lane
  still misses, implemented once at the `LangSpec` level so adopting it for the
  next language is data, not a new code path.
- Then breadth, in this order: Java in depth, C#, COBOL, PL/SQL. Fidelity still comes
  first: a language enters with no answer marked `exact`, and gets that label only
  when a held-out set, judged by a compiler of the language, measures no wrong one.
  COBOL is read since [ADR-0070](adr/ADR-0070-cobol-is-read-by-hand-and-never-exact.md),
  and every answer on it is a `lower-bound`. Next for it: the fields and the files,
  then what CICS, SQL and a job name.
  C# is read since [ADR-0069](adr/ADR-0069-csharp-read-by-the-rules-of-the-language.md),
  and every answer on it is a `lower-bound`.

## 2. Structure: bring the functions under their limit

The files are done. No code file is over this project's own limit of 500
lines: the composition root and the graph store were split first
([#151](https://github.com/cdeust/ai-architect-mcp-codebase/issues/151)), then
the older files that were left, then the programs that the workflows held in
their own text. `scripts/check_file_lengths.py` holds the limit in the
`regression` stage and tolerates no file, and no step of a workflow over 50
lines (CONTRIBUTING.md §4.1 says what it covers).

The functions are left. Their limit is 50 lines and no stage measures it, so
this page gives no count of those that are over it. Most are in Rust. The
longest are `index_codebase_with_language` in `src/indexer/full.rs` and the
`main` of `tools/zera_s3_grammar.py`. Each is divided without a change of
behaviour, proven by the existing suite passing unchanged, and a stage measures
them once none is left.

## 3. Supply chain: make the assurance real, not just wired

Each asset of a release carries a Sigstore build-provenance attestation, a
SHA-256 and its attestation bundle, and the release has a CycloneDX SBOM
(`ai-architect-mcp-codebase.cdx.json`). `gh attestation verify` checks them, as
[SECURITY.md](../SECURITY.md) shows. What is left:

- Sign the version tags themselves (annotated + signed), so the source side of
  the release is verifiable independently of the artifacts.
- Keep `cargo audit` / `cargo deny` gating every merge and running daily, and keep the
  advisory ignore list at zero blanket entries — an accepted advisory carries
  its RUSTSEC id and a written reason or it is not accepted.

## 4. Assurance: keep the honest posture measurable

The pipeline fails under 90% of line coverage, and
`scripts/check_doc_claims.py` compares the numbers of the documents with the run
that measured them (coverage, tests) and with the code (tools, languages). What
is left:

- Grow the fuzz corpus beyond the two parser entry points as new untrusted
  input surfaces appear.

## 5. Reach silver, then take gold as far as one maintainer can

The OpenSSF Best Practices answers live in
[`.bestpractices.json`](../.bestpractices.json). Silver is the target; gold is
partly unreachable at this size, and that is stated rather than worked around —
`bus_factor`, `contributors_unassociated` and `two_person_review` all need a
second maintainer. See [GOVERNANCE.md](../GOVERNANCE.md).

## What this project will not do

These are decisions, not omissions. They will not change in the next year
without an ADR that says what new information changed them.

- **It will not write code.** No edits, no PRs, no CI runs. It is read-only
  intelligence: it tells the system what is true about the code so another
  stage can act. Rename and refactor tools are out of scope for this reason.
- **It will not generate PRDs.** That belongs to
  [ai-architect-mcp-spec](https://github.com/cdeust/ai-architect-mcp-spec). Neither
  server calls the other: in [architect-os](https://github.com/cdeust/architect-os)'s
  loop, the host runs this server and passes its result to Spec as bounded data
  (architect-os journal 274, step 5). One pipeline stage, one owner.
- **It will not call the network at index time.** All processing is local, and
  a tool that reads your entire source tree keeping no network egress is a
  security property worth more than any feature it would buy.
- **It will not grow an LLM or embedding-model runtime.** Sparse TF-IDF plus
  BM25 plus RRF is the retrieval stack; adding a model runtime would add a
  dependency surface disproportionate to the gain.
- **It will not add a dependency without justification.** New crates need an
  issue discussion or an ADR, per [CONTRIBUTING.md](../CONTRIBUTING.md).
