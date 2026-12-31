# ADR-0069: C# is read by the rules of the language, and no answer on it is exact yet

**Status:** Accepted
**Date:** 2026-12-31
**Decision-makers:** cdeust
**Related:** `docs/ROADMAP.md` §1; ADR-0055 (a language is a table); ADR-0059 and ADR-0064 (the answers are proved
tables); ADR-0058 (cargo-deny gates the merge); `src/parser/spec/csharp.rs`; `src/parser/spec/walkers/csharp/`;
`src/resolver/csharp/`; `src/indexer/csharp_projects.rs`; `src/epistemic.rs`; `benches/corpora/csharp-small/`

## Context

- The roadmap adds four languages in this order: Java in depth, then C#, COBOL and PL/SQL. The graph has to stay right
  before it grows, so a new language must not bring a wrong `exact`.
- A name says little in C#. Overloads share it, an extension method is written like a method of the object, a partial
  type is spread over several files, and a file sees names through `using`, `global using` and its project.
- `#if` has a cost that no other language here has at that size: the grammar gives the text of `#else` as one node
  without structure.

## Decision

1. **The grammar is `tree-sitter-c-sharp`, at exactly 0.25.2.** The table below says why it is not 0.23.5. The pin is
   exact because the walker reads node kinds by name: another version is taken after the measure is run again on it.
2. **The spec is a row of ADR-0055, with a walker of its own.** It draws types, methods, constructors, properties,
   fields, enum members and namespaces, block or file-scoped. A member that runs code is a `Method`: a property with a
   body is one, and an auto-property is a `Field`. `.ctor` stands for the code that a type runs before its written
   constructor.
3. **Each branch of `#if` is read.** The file is parsed again with the other branches in place of the first, up to a
   bound. What is past the bound is reported as unread, with its lines. The graph does not know which symbols a build
   defines, so two versions of one method are both there, and a call that fits both stays open.
4. **A call is resolved by the rules of C#, or it stays open.** The walker writes what each call says: the chain that
   gives the receiver its type, the arguments and the type arguments. The resolver finds the type by the scopes of
   ECMA-334, then the members with their bases, then the overload whose parameters take the arguments, then the
   extensions that a `using` brings. When the types that are known leave two candidates, the call is open with the reason
   `ambiguous_candidates`. Nothing is resolved because its name is unique.
5. **The projects are read as text.** A `.csproj` and the `Directory.Build` files say which other projects a file can
   name and which namespaces are global. MSBuild is a program: it is not run, and a condition or a property is left
   unknown.
6. **No answer on a C# symbol is `exact`.** `get_impact`, `get_context` and `detect_changes` say `lower-bound` with the
   reason, and no private C# symbol is said dead. The rule feeds a fact that the proved table already has, so no cell
   of the table is new. It goes when a held-out set measures no wrong `exact`, and not before.

## Evidence

Measured on 2026-12-31 over seven repositories of the tuning corpus (serilog, eShopOnWeb, CleanArchitecture, Dapper,
FluentValidation, Polly, Newtonsoft.Json). They served to write the resolver, so these are not final scores.

### The grammar

2,670 files, 383,518 lines. Published on crates.io under MIT, none yanked.

| Version | Published | Files without an `ERROR` node |
|---|---|---|
| 0.23.5 | 2026-04-14 | 2,602 (97.5 %) |
| 0.24.0 | 2026-11-18 | 2,616 (98.0 %) |
| 0.25.0, 0.25.1, 0.25.2 | 2026-12-16, 24, 31 | 2,668 (99.9 %) |

- The two files left are templates of `dotnet new`, which are not C#.
- 0.23.5 loses 92 calls that Roslyn sees, in zones of error where nothing can be read back. 0.25.2 loses 195, all in
  the branches of `#else`, and reading the other branches gives back 27,450 of 27,451 calls.
- 0.23.5 has no `extension` block of C# 14.
- **0.25.2 was published on the day of this decision.** `deny.toml` has no rule on the age of a version, so no gate
  says it. The archive was therefore compared with the repository of the tree-sitter organisation: `parser.c`,
  `scanner.c`, `node-types.json`, `grammar.js`, `lib.rs` and `build.rs` are the same bytes, and `build.rs` only runs
  the C compiler. Against 0.25.1, it corrects precedences of tuples and patterns.
- `yanked = "deny"` refuses a yanked version, and an exact pin cannot move by itself. If 0.25.2 is yanked, take the next
  patch, or 0.25.1, and run the measure again.

### The calls

Judge: Roslyn 5.0 on the compiled projects. A site is a call, a creation or a method given by its name, whose target is
declared in the repository.

| Repository | Sites | Found | Recall | Precision |
|---|---|---|---|---|
| serilog | 3,020 | 2,882 | 95.4 % | 99.65 % |
| eShopOnWeb | 196 | 176 | 89.8 % | 100 % |
| CleanArchitecture | 84 | 63 | 75.0 % | 100 % |
| Dapper | 773 | 756 | 97.8 % | 100 % |
| FluentValidation | 6,975 | 6,560 | 94.1 % | 99.98 % |
| Polly | 2,135 | 1,871 | 87.6 % | 100 % |
| Newtonsoft.Json | 7,274 | 6,948 | 95.5 % | 98.02 % |
| All | 20,457 | 19,256 | 94.1 % | 99.2 % |

13 targets are wrong, most of them the version of a method in the branch of `#if` that Roslyn did not compile. 138 calls
that Roslyn gives to a library are given to the repository, nearly all in Newtonsoft.Json, which carries its own copy of
LINQ under `#if`.

### The rule of point 6

`get_impact` was asked about 4,620 methods, up to 800 called ones and 200 others in each repository, chosen by hash. An
`exact` is wrong when a caller that Roslyn sees is missing from the answer.

| | `exact` | wrong |
|---|---|---|
| with the rule | 0 | 0 |
| without it | 974 | 211 |

In 202 of the 211, every missing caller that was looked at reads or writes a property. A use of a property is no call
site of this graph, so nothing in it shows the gap. The other nine are three indexers, one operator, three calls, one
constructor and one method given by its name. That is why the rule holds for the language, not for some of its symbols.
The 974 were all on methods without a known caller: an edge that a type decides has a confidence below 1, which already
makes a `lower-bound`.

## Consequences

- A use of a property, an indexer, an event, an operator or a delegate is not a call site. Neither are the calls of a
  Razor page (`.razor`, `.cshtml`) or of generated source, which the server does not read.
- The members of .NET are known from a table of the most used ones. A chain that goes through another library is open
  (`no_receiver_type`, `external_callee`), and so is an overload that only the return type of a lambda decides.
- An `internal` member is a candidate from another assembly.
- The binary grows by the grammar: 29.3 MB of C, 5.7 MB compiled.
- `is_resolved` says that one target was found by the rules above. It is not a promise about the others.

## Alternatives considered

- **`tree-sitter-c-sharp` 0.23.5, eight months old.** Refused: 68 files with an error instead of 2, and calls that
  nothing gives back.
- **0.25.1, one week old.** It reads the same files. It lacks the corrections of 0.25.2, and a week is no evidence that
  the comparison of the bytes does not give.
- **A shallow row, as Ruby (ADR-0056).** Refused: a call resolved by its bare name picks an overload at random.
- **`exact` for the symbols whose callers all resolve.** Refused by the 211 above.
- **Roslyn, or the language server.** They need the .NET SDK, a restore over the network and a build. The server
  promises none of the three.
