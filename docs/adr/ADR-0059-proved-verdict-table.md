# ADR-0059: the verdict of `codebase_verify` comes from a table that a proved program prints

**Status:** Accepted. ADR-0062 replaces two rows of the table of assurance: "The printing of the
table" and "The nine facts are right". It replaces decision 4 as well: the proof is a job of its own, and a signed
record of `main` can spare it. The table is now `src/decisions/verify_verdict.tsv`.
**Date:** 2026-12-22
**Decision-makers:** cdeust
**Related:** `rattle/verify_verdict/`; `src/simplification/verify_verdict.rs`;
`src/simplification/verify_verdict.tsv`; `scripts/ci_rattle.sh`;
`scripts/rattle-tools.json`; `.github/workflows/rattle-toolchain.yml`;
`docs/verification/planning-contract.md`; ADR-0057 (every check runs in a stage).

## Context

- `codebase_verify` ends in one of three verdicts: `pass`, `simplify_recommended` or
  `block`. architect-os and the review of a change read it. Nine findings decide it.
- The rule was code in `decide_verdict`. Unit tests played examples of it. Nothing
  said that one more finding can never soften the verdict, or that a pass means no
  finding at all.
- On 22 December the owner asked for Rattle to back the decisions of this repository
  and of ai-architect-mcp-spec. [Rattle](https://github.com/anthropics/rattle) proves
  that a program meets a specification, for every input, down to its machine code.
- Rattle proves programs written for it, on x86-64 Linux. This server is Rust, ships
  for four platforms and links lbug and tree-sitter. It cannot be compiled by Rattle,
  and calling a proved program from it would transfer no guarantee to the caller.

## Decision

1. **The rule is a proved program, `rattle/verify_verdict`.** Its theorem says that
   `decide` equals its specification for all inputs. `proofs/Properties.antt` proves
   what the specification is for: a blocking finding blocks, one more finding never
   softens the verdict, and the verdict is a pass exactly when nothing was found. Each
   statement on `Block` and on `Pass` is proved in both directions: with only one, a
   policy that never blocks would keep every property.
2. **The program prints its whole decision, and that output is committed.** Nine
   findings give 512 rows. `verify_verdict.tsv` is the output byte for byte.
3. **The server holds no second rule.** It finds the nine facts and looks the row up.
   A missing row or an unknown name is an error, never a default verdict. The sentences
   that explain a verdict stay in Rust: they carry counts and decide nothing.
4. **`regression` proves the program again on every pull request.**
   `scripts/ci_rattle.sh` checks the theorem, runs the program and compares its output
   with the committed table. It then weakens the program so that a blocking finding
   passes, and requires Rattle to refuse it.
5. **The compiler is built here from its sources, once per pinned commit.** Anthropic
   publishes no binary, and the bootstrap takes about 6 h 30 on a hosted runner.
   `rattle-toolchain.yml` builds the commit the owner gives, which must be on Rattle's
   main branch, and publishes the compiler as a prerelease with a tag of its own. Only
   the owner starts it, since agents publish no release. The commit and the digest of the
   compiler are pinned in `scripts/rattle-tools.json`. It is a tool of
   the CI: no install downloads it. The workflow is served from `main` only, so the first
   compiler was built before it, by the same script on the working branch
   ([run 50977921398](https://github.com/cdeust/ai-architect-mcp-codebase/actions/runs/50977921398)).
   The owner allowed its publication on 22 December 2026
   ([run 51162296117](https://github.com/cdeust/ai-architect-mcp-codebase/actions/runs/51162296117)).

### What was not chosen

- **Calling the proved program from the server.** It would add a process and a Linux
  binary to each verification, for a table of 512 rows.
- **Proving a copy of the rule beside the Rust one.** The two could drift, and the
  proof would then cover a rule nobody runs.
- **The verdict of a claim of a requirements document** (`prd_validator`). Its inputs
  are queries of the graph made one after the other, not a finite set of facts.

## What the proof covers, and what it does not

| Step | Assurance |
|---|---|
| The rule, for the 512 combinations | Proved by Rattle, again in each run |
| The printing of the table | Not proved: `main` is outside the theorem. A unit test reads the 512 rows against the policy written a second way |
| The committed table is the printed one | Compared byte for byte in `regression` |
| The nine facts are right | Not proved: they come from the graph, the diff and the thresholds, and have their own tests |
| The compiler | Trusted at a pinned digest. Its last two bootstrap stages were equal, and its authors say that no theorem covers it |

## Results

Measured on 22 December 2026 on `ubuntu-latest`
([run 51151197640](https://github.com/cdeust/ai-architect-mcp-codebase/actions/runs/51151197640)),
with the compiler that run 51145632499 packed:

- The theorem and the first three properties are proved, without an axiom or a goal left
  open.
- The program prints the committed table byte for byte.
- Rattle refuses the weakened program, on its theorem.
- The whole script takes 12 min 33 s, nearly all of it in the first build. Most of that
  build proves the parts of Rattle's library that the program uses. `regression` takes
  that much longer on each pull request.

Measured the same day after the first review, with the published compiler, in a Linux
container of 4 CPUs:

- The theorem and the five properties are proved.
- A specification and a program changed together so that they never block are refused by
  `blocking_blocks`. So changed that they never pass, they are refused by `clean_passes`.
  The first three properties accepted both.

## Consequences

- A change of the policy starts in `rattle/verify_verdict`: the specification, the
  program, the properties, then the output committed as the new table.
- The table is a source file of the crate and is part of the published package.
- `rattle/MODULE.bazel.lock` fixes each Bazel module by its digest, and the stage refuses
  any other. Its 197 digests are those of Rattle's own lock file at the pinned commit.
- Two workflows run Rattle's sources on `main`, where a job can write a cache that a later
  run restores: `rattle-toolchain.yml`, and the `regression` that follows a merge.
  `release.yml` therefore restores no cache, so none reaches a release binary. It lost
  nothing, since a tag never found one. The jobs that judge a pull request still restore
  the Cargo cache of `main`, which any crate's build script can write as well.
- **To move to another Rattle commit,** the owner first runs `rattle-toolchain.yml` with
  it. The pull request then changes the commit, the address and the digest together, so
  its own `regression` proves the program with the new compiler. If Rattle's own
  `bootstrap.sh` changed, `scripts/rattle_bootstrap.sh`, which copies its stages, stops at
  once: a first pull request brings the change and its digest to `main`. The lock file is
  that of the pinned commit. To write the new one, on Linux x86_64, put Rattle's sources at
  that commit in `build/rattle-upstream`, then run `bazel mod deps --lockfile_mode=update`
  in `rattle/` with the Bazel of `scripts/rattle-tools.json`. Its `registryFileHashes` must
  equal those of `rattle/MODULE.bazel.lock` in Rattle's sources.
- `regression` needs the published compiler. If its release is deleted, every pull
  request fails there. The owner then deletes the tag that stayed and runs
  `rattle-toolchain.yml` with the pinned commit. Nothing shows that a second build gives
  the same bytes: if the digest differs, a pull request pins the new one.

**Rollback:** revert the pull request. The verdicts are the same before and after it.
