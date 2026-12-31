# Limits

What the graph does not hold, and how an answer says so.

## Contents

- [What stays out of the graph](#what-stays-out-of-the-graph)
- [Coverage report](#coverage-report)
- [Epistemic boundary on impact](#epistemic-boundary-on-impact)
- [Language-server pass](#language-server-pass)
- [Static receiver-call resolution](#static-receiver-call-resolution)
- [Calls of Java](#calls-of-java)
- [COBOL](#cobol)
- [Query truncation and paging](#query-truncation-and-paging)
- [Pages of a long answer](#pages-of-a-long-answer)
- [Freshness receipt](#freshness-receipt)
- [Status](#status)

## What stays out of the graph

The graph comes from static parsing of source text, so some things stay out
of it. A call made through reflection, dynamic dispatch, generated code, or a
macro the parser does not expand has no edge unless an optional
language-server pass (`lsp: true`) or runtime traces (`ingest_traces`) supply
one. Method calls through a receiver are resolved statically only for the
receiver shapes listed [below](#static-receiver-call-resolution); the rest need
the language-server pass. Java has [rules of its own](#calls-of-java). Ruby gets a shallow extraction with no imports or
visibility. COBOL gives its programs, sections, paragraphs, entries and copied
files, and [what it lacks](#cobol) is below. Process flows are reachability in the graph from declared entry
points, with no observation of execution. An empty answer
can mean "no such relationship" or "not indexed", and the coverage report
exists to tell those apart.

The read tools report what they could not see next to what they found. The
0.12.0 entry of the [CHANGELOG](../CHANGELOG.md) has the detail for the coverage,
impact, language-server, receiver-resolution and freshness items below.

## Coverage report

`analyze_codebase`, `index_status` and `query_graph(graph: "missed")` report
files that were `parse_incomplete`, `skipped` or `quarantined`, plus three
Rust buckets added in 0.12.0. `outside_build_targets` lists indexed `.rs`
files outside every compiled Cargo target according to
`cargo metadata --no-deps` (a Kani proof file, an excluded `fuzz/` directory).
`feature_gated` lists modules reached only through a `mod` declaration whose
`#[cfg(feature = ...)]` is false under default features. `unlinked_file` lists
files rust-analyzer itself reports as belonging to no crate, recorded when an
LSP pass opens them. `cargo_attribution.status` says whether the two
Cargo-derived buckets were determined: `known`, `unknown` (the `cargo
metadata` call failed or `cargo` is missing, so an empty bucket means "not
determined"), `not_applicable`, or `not_recorded` for an older record.
`coverage.pruned_dirs` names every directory the walk skipped by policy, with
its reason. `coverage.no_extraction` counts, by extension, the files no symbol
was extracted from because no language parser handles them (PHP, Scala, Lua,
Markdown); it reads `not_recorded`, never zero, on an older record or a
`language`-filtered index. `search_codebase` attaches the same block to an
answer with zero results, with the note "no extraction for N files in this
repository", so an empty search over such a repository does not read as
absence. An empty coverage report is still not proof of completeness.

## Epistemic boundary on impact

`get_impact` labels its answer `lower-bound` or `exact`. The label tells what
the server saw, and nothing about what it could not see.

`lower-bound` means that the server saw a gap, and `epistemic_reasons` names
it. One of these is enough:

- An edge of the answer was found by deduction: its `confidence` is below 1.0.
- An unresolved call site names the target. Type arguments are not part of the
  name: `new Foo<>()` names `Foo`, and `x.parse::<u64>()` names `parse`.
- The target is a function or a method, and a file reads its name as a value
  without calling it: in a table, as an argument, behind a dot, behind `&` or
  `::`, under a decorator, or as the string given to `getattr`,
  `MethodByName` and the like. A call through a variable names no function, so it
  may reach this one ([ADR-0068](adr/ADR-0068-a-function-read-as-a-value-is-never-exact.md)).
- The target is a function or a method, and the graph was built before the names
  read as values were kept. Index it again with `full: true`.
- The target is in a COBOL file: what runs a program there is often outside the
  code ([below](#cobol)).
- The target is a trait, whose calls reach an implementor at run time.
- The target is a file, and the graph has Markdown or shell files but no
  reference between files at all: it may be older than their indexing.
- The target has a twin under another `#[cfg]` gate.
- A graph passed in `sibling_graphs` holds a caller of the target.
- The target is C#. The uses of a property, an indexer, an event or an operator
  are not call sites, and Razor pages and generated source are not read, so a
  caller can be missing with nothing in the graph to show it
  ([ADR-0069](adr/ADR-0069-csharp-read-by-the-rules-of-the-language.md)).
- The graph has no coverage record, that record has a gap in one of its
  buckets, or `cargo_attribution.status` is `unknown`. For a method of Java,
  only a gap that can hide a call of Java counts, once the release that reads
  Java by its types has resolved the graph.
- The target is a method of Java that may have a caller which no call site
  shows ([below](#calls-of-java)).

`exact` means that the server saw none of these. It does not promise that
there is none. Four kinds of call leave nothing that the server could show:

- The program computes the name. A Python function called only by
  `globals()[name]()` or `getattr(module, prefix + key)()` has no caller and the
  label `exact`, and so has a handler that a framework finds by its name.
- A macro of C or C++ makes the call, and the name stands only in the definition
  of that macro, or a macro of any language builds the name.
- A framework calls what an annotation marks: a Java `@Bean`, a `#[test]` of Rust,
  a decorated method of TypeScript.
- A function is handed over under a name that another file gives it: a default
  import of TypeScript, `export { save as keep }`, or a Python module that
  imports `save as keep` for others. An alias is followed only in the file that
  writes it, and in Rust not behind the name of a module (`api::keep`).
  The same goes for a function that finds others by a name: `getattr` imported
  as `lookup` is known, `lookup = getattr` is not.

In C++, a constructor is called without its name by a declaration (`Account a(1);`), by
`return {1};` and by a conversion. The call is not in the graph, so a constructor
can have no caller and the label `exact`.

A class whose name is read as a value and constructed later through a variable is
not told either, but for a type given to a template of C++. Before you delete a
function that has no caller, search the text of your code for its name and run
your tests.

The name read as a value is compared without its type, as for an open call. So
the reason can be there for a homonym: a property `text` of another class, or a
local table with the same key.

`unresolved_callsites_naming_target` counts unresolved call sites whose callee
names the target, and `unresolved_callsites_outside_targets` counts those in
files outside the compiled Cargo targets. They tell an empty caller list that
may be short from one in which the server saw no gap.

A call site is compared by its name alone, so the number that ends some
qualified names (`Shop.java::Shop::pay#3`, `till.py::pay@12`) plays no part in
it. Overloads therefore share their open call sites, and so do two types that
have a method of the same name. The label is then `lower-bound` for each of
them, even for one that nothing else calls. One case leaves calls out: when the
target is a method of a Rust struct or enum that the repository defines, a call
whose spelling names another type is not counted. A call whose type the server
cannot tell (an alias, a receiver that dereferences, an unknown one) stays
counted. `unresolved_callsites_excluded_other_owner` counts those left out.

## Language-server pass

With `lsp: true`, `analyze_codebase` reports `lsp_status.state` as `disabled`,
`completed`, `completed_unresolved` (sites needed resolving and none were
resolved) or `failed`. A Rust crate nested under a Cargo workspace that does
not list it as a member fails the pass with `lsp_workspace_load_failed`, naming
the Cargo-level fix, before any resolution request is sent. Analysis continues
on the available graph when the pass fails. `server_health` carries the language
server's own last-reported health.

## Static receiver-call resolution

Since 0.12.0 the static resolver binds `self.m()` and `Self::m()` in Rust,
`self.m()` in Python and `this.m()` in TypeScript to the enclosing type's
method (`resolution_method: "receiver-type"`). In Rust it also binds `x.m()`
when `x` is bound once in the enclosing function by a typed parameter, a typed
`let`, or `let x = T::assoc(..)` (`"receiver-local-binding"`). It also
types `x` from the declared return type of a free function of the same file
that initialised it (`let x = make();`, and an `Option` or `Result` unwrapped by
`let Some(x) = .. else`, `.expect(..)`, `.unwrap()` or `?`), at a lower
confidence (`"receiver-return-type"`, 0.85). In TypeScript and JavaScript (issue #444) it
binds `x.m()` when the enclosing function declares `x` exactly once, by
`const`/`let`/`var x = new T(..)` before the call, nothing else in the function
binds or writes `x`, and the caller's own file defines the class `T` with a
method `m` (`"receiver-local-binding"`); otherwise the call keeps its by-name
resolution. In Python (issue #444) it binds `x.m()` the same way when the only
binding of `x` in the enclosing function is one statement `x = T(..)`, and
`T` is a class the file declares once, undecorated, without a metaclass,
`__new__` or `__getattribute__`, whose bases are all classes of the same file
and whose own body defines `m`; a class imported from another file, an
inherited method and module-level code are not typed. In Rust, a receiver it cannot type is left unresolved; it never
falls back to a lookup by bare name.

C# has rules of its own ([ADR-0069](adr/ADR-0069-csharp-read-by-the-rules-of-the-language.md)):
the receiver is typed from the declarations, the fields, the locals and what the
calls before it return, then the overload is the one whose parameters take the
arguments. An extension method counts when a `using` of the file brings it. A
call stays open when the known types leave two candidates, when the chain goes
through a library whose members are not in the server's table, or when only the
return type of a lambda decides. Both branches of an `#if` are read, and the
server does not know which one a build takes.

## Calls of Java

A call of Java is bound by the rules of the Java Language Specification: the
types of the receiver and of the arguments choose the method among its
overloads
([ADR-0067](adr/ADR-0067-a-java-call-is-bound-by-the-rules-of-its-compiler.md)).
It is no compiler, and it errs: on 268 public repositories measured once, it
found 99.17 % of the calls that `javac` writes, 99.80 % of its edges were
right, and 69 of 93,867 `exact` answers (0.07 %) were wrong, in 15 of the
repositories. Of the 69, 54 missed a caller that only generated code holds
([the measure](evaluation.md#calls-of-java-compared-with-a-compiler)).
The server knows the signatures of the public Java SE API, those of Java 21,
and of each the release from 8 to 21 that it came with. It reads no other
library and compiles nothing. Of a `pom.xml` or a `build.gradle` it reads which
modules of the repository a module asks for, and the release of Java that it is
compiled for. Where a younger member of the API would win over an older one or
over a method of the project, the call is likely at most, unless the build file
says a release that has it: so it is when the release is computed, set by a
parent that is not in the repository, or missing, and for Android. Under such a
parent a `source` says nothing, for the `release` of the parent would count
before it. A plugin of Gradle that is no script of the repository is not read,
and a JDK after 21 may lack what this table has. What a class
of the API got in Java 7 or 8 counts as older, except the methods with a body of
an interface, and what came after 21 is not known.

`resolution_method` says how sure an edge is. With `static-types` (1.0), every
declaration that could compete was read. With `static-types-partial` (0.9), a
type that no source shows could change the choice, and the answer is a
`lower-bound`. A call goes to the declaration that the compiler names: for a
receiver whose type is an interface, that is the method of the interface, and
the implementations get no edge.

A method of Java is a `lower-bound` as well when it may have a caller without a
call site:

- An annotation on it or on its class is read by a framework or by a code
  generator (Spring, JUnit, Lombok). Annotations that only document, such as
  `@Override`, do not count.
- An update changed the graph, and its calls were not resolved again. Every
  method of Java is then a `lower-bound`.
- The compiler inserts the call: `super()`, the iterator of a `for`, the
  `close()` of a `try`.
- A file that no Java parser reads in full holds its name: Kotlin, Groovy or
  Scala, a grammar, a server page, a template of sources, the full name of a
  class in an XML file, a source with a syntax error. One of these that is
  too large to read, or that cannot be read, may name anything: it makes every
  method of Java a `lower-bound`. A text in UTF-16 or UTF-32 is one that cannot
  be read. In one of another old encoding the letters outside of ASCII are lost:
  a comment or a literal costs nothing, a syntax error beside it makes every
  method a `lower-bound`. A script of Gradle counts
  for the classes of `buildSrc`, which alone it sees. A source that a tool wrote
  and that is in the repository is read as it stands there.

An `exact` answer can still miss a caller. Of the 42 wrong ones on twenty-five
other repositories, 30 lack a caller that exists only in code that the build
generates, 4 lack a call that the source writes, and 8 name a caller that does
not call.

A member that Lombok writes has no source, so a call of it stays open, with the
reason `java_generated_member`. A `lombok.config` that may rename
accessors makes a call likely at most, where such an accessor could hide the
method found; a configuration file above the analyzed directory is not seen. A method
of an anonymous class has no node. A class keeps 256 supertypes with a source
and 256 without: past that, a call on it is likely at most. So is one that needs
a type of more than 256 parts, one in a file whose types take more steps than
its size allows, and one from a module that depends on more than 1,024 others. A
dependency that a build file computes is not followed: of two copies of a class,
the nearest one is then a likely target.

## COBOL

COBOL has a reader of its own
([ADR-0070](adr/ADR-0070-cobol-is-read-by-hand-and-never-exact.md)), and no answer on
a COBOL symbol is `exact`:

- `CALL WS-PGM` runs the program that a variable names, and the name can come from a
  record or a table. A literal that names the program is shown in `epistemic_reasons`.
  It can also be a function of C, C++, Objective-C, Swift, Rust or Go, so none of
  these is `exact` in a graph where a COBOL file makes such a call.
- `EXEC CICS LINK` and `XCTL`, a job (JCL) and a transaction definition (CSD) run
  programs, and the graph has no edge for them.
- A paragraph runs into the next one. The graph says so only inside `PERFORM A THRU C`,
  where the edges to the labels between have the method `run-through`.

Not read yet: records, fields, level 88, files, the maps of CICS and the tables of
SQL. `CALL ... AS`, `INVOKE` and the object-oriented part are not followed. A source in
Latin-1 or EBCDIC is skipped, as in any language, and listed in the coverage: convert
it to UTF-8 to have it read.

## Query truncation and paging

`query_graph` bounds a query with no `LIMIT` of its own to 500 rows per page
(`limit_injected: true`). `truncated` is true whenever more rows exist after
the page, and `next_offset` reads the next one. When the row bound cut the
result, `total_count` is a lower bound. Paging is stable only when the query
declares `ORDER BY` or is a `UNION`, whose rows come in an order that is
the same on every call; `order_stable` reports it. The tool's JSON Schema
description has the full contract.

## Pages of a long answer

No list of an answer stops at a constant. A list that does not fit in a response
(100,000 characters) goes out in pages: `total_count` counts its entries,
`truncated` says that more follow, and `next_offset` is the `offset` of the next
page, which the last page does not have. `paged_lists` names the lists that the
offset runs through. The bounds that remain protect a resource, and the answer
names what is past them
([ADR-0061](adr/ADR-0061-size-decides-the-work.md) lists them all).

## Freshness receipt

`search_codebase`, `get_symbol` and `get_impact` return `graph_freshness`
(`state: fresh | stale | unknown`, `dirty_files`, `checked_files`,
`commits_behind`, `commits_ahead`) on every response, errors included, so an
answer from a graph older than the working tree is marked as such. A graph
indexed by 0.11.x reads `unknown` until it is re-indexed.

## Status

The capabilities that these pages describe are covered by the test suite and the
accuracy gate in CI and have been run end to end on the maintainer's machine;
they have not yet been validated in a production deployment. The unsafe-symbol
security check decides Rust only, and its report names the languages that it did
not check. Rename and
refactor tools are out of scope because the server does not edit code. Direction is in
[docs/ROADMAP.md](ROADMAP.md); what shipped is in
[CHANGELOG.md](../CHANGELOG.md).
