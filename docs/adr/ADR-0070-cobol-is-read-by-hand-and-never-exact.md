# ADR-0070: COBOL is read by hand, and no answer on it is `exact`

**Status:** Accepted
**Date:** 2026-12-31
**Decision-makers:** cdeust
**Related:** `docs/ROADMAP.md` §1; ADR-0055 (a language is a table, and what a language on demand must bring); ADR-0056
(the shallow row of Ruby); ADR-0068 (the names read as values); `src/parser/cobol/`; `src/resolver/cobol/`;
`src/epistemic.rs`; `tests/cobol_resolution.rs`; `tests/cobol_boundary.rs`; `benches/corpora/cobol-small/`

## Context

- The roadmap adds four languages in this order: Java in depth, C#, COBOL and PL/SQL. A new language must not bring a
  wrong `exact`.
- ADR-0055 asks a language on demand for a maintained grammar of tree-sitter and a Cargo feature. No grammar of COBOL
  meets it. On the 233 programs and copied files of six repositories:

| Candidate | Result |
|---|---|
| `arborium-cobol` 2.18.2, MIT | 94 files of 233 without an `ERROR` node (40.3 %), and 0 of 45 in Bank of Z |
| `tree-sitter-cobol` 0.1.0 | The crate is empty |
| `ironwork-*` | AGPL-3.0, which `deny.toml` refuses |

- What COBOL runs is told by few statements, and each starts with a reserved word. What makes it hard to read stands
  before the grammar: columns, continued lines, copied text and replaced words.
- The name that `CALL` runs is data. `CALL WS-PGM` runs what `VALUE`, `MOVE`, a record or a table of a database put in
  `WS-PGM`. A job, a transaction definition and `EXEC CICS LINK` or `XCTL` run programs too.

## Decision

1. **The reader is written by hand, in `src/parser/cobol/`.** It adds no dependency, so it is not behind a feature. This
   is an exception to ADR-0055 for a language without a usable grammar, and not a new rule. It stands in the parser
   layer because it is a pure function from a text to symbols, as each `LangSpec` is.
2. **It reads the fixed and the free format**, by the directive `>>SOURCE` or by what the lines hold, with comments,
   continued lines, pseudo-text, `REPLACE` and `COPY ... REPLACING`. Without a directive a file is fixed when four of
   its lines out of five look so. The extensions are `.cbl`, `.cob`, `.cobol` and `.cpy`, in any case.
3. **A program, an `ENTRY`, a section and a paragraph are functions of the graph.** A file holds several programs, one
   after the other or nested. Names are kept in upper case, since COBOL compares them so. `PERFORM`, `GO TO`, `ALTER`,
   the procedures of `SORT`, `MERGE` and `XML PARSE`, `CALL`, `EXEC CICS HANDLE` and `EXEC SQL WHENEVER` give the sites.
   `COPY` and `EXEC SQL INCLUDE` give the imports.
4. **`src/resolver/cobol/` links them by the rules of the language.** A label is looked for in its section, then in its
   program, and its copied files count as part of the program. `PERFORM A THRU C` runs each label from `A` to `C`: the
   edges of those that the statement does not name have the method `run-through` and the confidence 0.8. `CALL` finds a
   nested program that is visible, or the one program or entry of the repository with that name. Two of them leave it
   open. No name is ever looked for in the whole graph as a last resort.
5. **No answer on a COBOL symbol is `exact`.** `get_impact`, `get_context` and `detect_changes` say `lower-bound` with
   the reason. The rule feeds a fact that the proved table already has, so no cell of a table changes. It goes when a
   held-out set measures no wrong `exact`, and not before.
6. **The literals are kept as names read as values (ADR-0068).** `VALUE 'PAYROLL'`, `MOVE 'PAYROLL' TO WS-PGM` and
   `LINK PROGRAM('PAYROLL')` name the file that may run `PAYROLL`, in `epistemic_reasons`. This helps the reader of an
   answer, and is not the safety: a name that is joined, read or selected, a job and a transaction leave no literal in a
   source. Point 5 covers those.
7. **`CALL` reaches other languages by the conventions of C.** A function of C, C++, Objective-C, Swift, Rust or Go that
   a COBOL literal names is a lower bound. When a COBOL file of the graph calls a name that a variable holds, each
   function of these languages is one, since it may be the one that runs.
8. **A file that is not read well is in the coverage.** An `EXEC` or a literal without its end, a `PROGRAM-ID` without a
   name and a file in which no word of COBOL was known are `parse_incomplete`, with their lines.
9. **A graph from before asks for a full index.** A refresh reads the files that changed, and would leave the COBOL ones
   without symbols and say nothing.

## Result

Measured on 31 December 2026 against GnuCOBOL 4.0-early-dev (`cobc -E`, then `cobc -Xref`). **These ten
repositories served to write the reader, so the figures are tuning scores, not a final measure.** The judge looks only
at the programs that it accepts: 186 of 299. The others need a dialect or a copied file that it lacks.

| Repository | Judged | Labels found | Jumps found | Jumps right | `CALL` found | Literal `CALL` linked |
|---|---|---|---|---|---|---|
| Bank of Z | 42 of 45 | 791 of 791 | 865 of 865 | 98.97 % | 26 of 26 | 0 of 38 |
| CardDemo | 38 of 44 | 760 of 760 | 1,480 of 1,480 | 99.60 % | 24 of 24 | 18 of 63 |
| cics-genapp | 31 of 31 | 162 of 162 | 191 of 191 | 92.72 % | none | none |
| COBOL programming course | 27 of 32 | 147 of 147 | 98 of 98 | 100 % | 4 of 4 | 1 of 4 |
| cobol-check | 19 of 68 | 81 of 81 | 49 of 49 | 100 % | 22 of 24 | 0 of 20 |
| COBOL-katas | 16 of 29 | 17 of 17 | 14 of 14 | 100 % | 77 of 77 | 23 of 101 |
| taxe-fonciere | 5 of 6 | 2 of 7 | 0 of 7 | none given | 26 of 26 | 6 of 40 |
| DSF | 4 of 7 | 27 of 27 | 33 of 33 | 100 % | 3 of 3 | 0 of 3 |
| COBOL-RSS-Reader | 2 of 19 | 9 of 9 | 10 of 10 | 100 % | 40 of 40 | 224 of 226 |
| COBOL-Roguelike | 2 of 18 | 4 of 4 | 3 of 3 | 100 % | 2 of 2 | 30 of 32 |

- **The 30 jumps that the judge does not have are right.** Each is a label of `EXEC CICS HANDLE`, which is blanked
  before the compiler reads the file.
- **taxe-fonciere loses one file, `EFITAUX2.cob`.** It is not UTF-8, so the server skips it in any language and says so
  in the coverage. All the misses are there.
- **The two `CALL` of cobol-check are found on another line**: `cobc` gives that of the `CALL` nested in them.
- **The literals that are not linked name no program of their repository**, but for 4: two programs of
  COBOL-Roguelike share the name, which leaves 2 open, and `EFITAUX2` is in the file above.
- **`exact`: 0 of the answers on 2,000 labels and 285 programs, so 0 wrong.** The same code without point 5 says `exact`
  of 92 programs, and a job, a transaction or a literal of the same repository names 50 of them. It says so of 89
  labels, and the judge knows no other jump to them.

The end-to-end bench gives `cobol-small` 0.875 for a floor of 0.75. **This holds because the corpus leaves out two
queries on interfaces**, which COBOL lacks: `[not_in_language]` of `corpus.toml` is new with this change. With both
kept at 0 the score is 0.722, under the floor. The two queries on records and fields stay in and score 0, since the
language has them and the server does not read them.

What the judge cannot say: which program a `CALL` reaches, what CICS, SQL, a job or a transaction runs, and what falls
through from one paragraph to the next. It is GnuCOBOL with `-std=ibm`, not the compiler of IBM.

The bounds of the code, against the most that these repositories have: nested programs, 2 levels; a copied file that
copies another, 2 levels, and 16 files in one program; 12 labels in one `PERFORM ... THRU`; 3 rules in one `REPLACING`.

## Limits

- Fields, records, level 88 and files are not read yet, nor what CICS, SQL and a job name.
- A paragraph runs into the next one: no edge says so, outside a `THRU`.
- `CALL ... AS`, `PROGRAM-ID ... AS`, `INVOKE` and the methods of the object-oriented part are not followed.
- A range that starts in one copied file and ends in another is left open.
- A file in Latin-1 or EBCDIC is skipped, and listed in the coverage. Many shops have such files.

## Options refused

- **`arborium-cobol`, with what it cannot read reported.** It would leave six files out of ten with a gap.
- **A shallow row, as Ruby.** It needs a grammar too, and finds a paragraph by its bare name, which many
  programs share.
- **GnuCOBOL in the server.** It compiles, needs each copied file, and refuses 113 of the 299 programs.
- **`exact` for the labels alone.** The judge finds none wrong, on the repositories that served to write the reader. A
  held-out set has to say it.

## Sources

- ISO/IEC 1989:2014: reference format, `COPY` and `REPLACE` statements, qualification, scope of program-names. The text
  was not at hand: what GnuCOBOL accepts and lists was the evidence.
- IBM, Enterprise COBOL for z/OS 6.4 Language Reference, "Reference format".
- IBM, CICS Transaction Server for z/OS 6.1, `HANDLE CONDITION`, `LINK` and `XCTL`.
