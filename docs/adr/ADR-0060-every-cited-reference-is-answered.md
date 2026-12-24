# ADR-0060: `prepare_prd_input` answers every reference that a text cites

**Status:** Accepted
**Date:** 2026-12-22
**Decision-makers:** cdeust
**Related:** `src/prd_input/references.rs`; `src/prd_input/matching.rs`;
`tests/intent_selection.rs`; `docs/verification/intent-references.md`; issues #14 and
#646; ADR-0061 (no list ends at a constant).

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
   `unresolved_references` for any other, with one reason out of five.
2. **Every reference is looked up, whatever their number.** Resolving a part would be
   wrong: a path further in the text can change which declaration a name means. The
   names of a text are looked up in one query, so their number costs little.
3. **Every answer can be read.** The lists go out in pages (`offset`, `total_count`,
   `truncated`, `next_offset`), the counts are those of all the pages, and the artifact
   on disk is always whole.
4. **Only a place narrows a search.** A file, a file name that one file has and a
   directory do. A member access (`process.execArgv`), a package (`@scope/name`) and
   an ending (`.test.ts`) read as files before, and hid the declaration beside them.
5. **A reader that takes one page must follow `next_offset`.** A text whose lists fit in
   one response reads as before. `preparer_version` is 1.4.0.

### What was not chosen

- **A limit, with a reason past it.** The first form of this decision looked up 256
  references and returned 32 declarations, and named the others `over_limit`. A judge
  then still could not decide a claim about the 33rd. The cost that the limit hid was one
  search of the graph for each name; that search is now one for all.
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
- The cost for 1 to 4,000 references is in `docs/verification/intent-references.md`,
  "Cost of a reference".
- `tests/intent_selection.rs` holds one case for each reason, a text of 1,000
  references, and each spelling that used to hide a declaration.
