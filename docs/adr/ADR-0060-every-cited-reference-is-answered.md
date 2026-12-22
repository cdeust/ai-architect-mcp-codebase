# ADR-0060: `prepare_prd_input` answers every reference that a text cites

**Status:** Accepted
**Date:** 2026-12-22
**Decision-makers:** cdeust
**Related:** `src/prd_input/references.rs`; `src/prd_input/matching.rs`;
`tests/intent_selection.rs`; `docs/verification/intent-references.md`; issues #14 and
#646.

## Context

- architect-os gives the text of an Intent to `prepare_prd_input` and passes the
  matches to Spec. Spec drafts a specification from them, and independent judges read
  them to decide whether each claim about the code is true.
- The answer named only what it proved. A name that is absent, or that several
  declarations share, was dropped. Past 32 explicit references the answer was `ok`
  with an empty list. Both were silent.
- A judge then cannot tell "this name is not in the code" from "nobody looked it up".
  A true claim ends as inconclusive, and architect-os stops the stage on that verdict:
  a false alarm. Its journal 411 traces the refusal of Intent #384 to claims about
  code that exists and that the observations did not name.
- A path that the text cites was used to narrow a search and never confirmed, so a
  true claim about a file had no evidence at all.

## Decision

1. **Each explicit reference ends in one named list.** `matched_symbols` for a
   declaration, `matched_paths` for a file or a directory that the graph holds,
   `unresolved_references` for any other, with one reason out of seven.
2. **The number of references looked up is no longer the bound of the lexical
   search.** Up to 256 are looked up. At most 32 declarations are returned, the bound
   of the consumers, and each one past it is named `over_limit`.
3. **Past 256, nothing is looked up and the answer says so.** Resolving a part would
   be wrong: a path further in the text can change which declaration a name means.
4. **Only a place narrows a search.** A file, a file name that one file has and a
   directory do. A member access (`process.execArgv`), a package (`@scope/name`) and
   an ending (`.test.ts`) read as files before, and hid the declaration beside them.
5. **The fields are additive.** No field changes, so a reader of 1.2.0 keeps working.
   `preparer_version` is 1.3.0.

### What was not chosen

- **An error past the limit.** The rest of the answer, the statistics of the graph and
  the candidates, stays true and useful.
- **Returning the homonyms.** Which one the author meant is a question for the author.
  The reason says that there are several; `search_codebase` lists them.

## What it does not say

- A reason describes one graph at one commit. `no_path` is also what a file to create
  gets, and a file without a parser is a file without declarations.
- It does not say whether a claim about a declaration is right, only that the
  declaration exists.

## Results

- On Intent #384 and the graph of Architect OS at `bce0db44`, the answer holds the two
  declarations of the independent oracle and no other. Every other reference of the
  text is named, with its reason.
- 256 absent names, the worst case that is looked up, take 3.5 s; the Intent takes
  1.7 s. The table is in `docs/verification/intent-references.md`, "Cost of a
  reference".
- `tests/intent_selection.rs` holds one case for each reason, for each bound, and for
  each spelling that used to hide a declaration.
