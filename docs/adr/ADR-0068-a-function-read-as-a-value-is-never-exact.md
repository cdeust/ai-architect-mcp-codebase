# ADR-0068: a function whose name is read as a value is never `exact`

**Status:** Accepted
**Date:** 2026-12-31
**Changed by:** ADR-0072: the label that this text calls `exact` is `no-known-gap`, by the same rules.
**Decision-makers:** cdeust
**Related:** `src/parser/value_reads/`; `src/graph_store/value_reads.rs`; `src/clustering/impact_value_reads.rs`;
`tests/impact_value_reads.rs`; `docs/limits.md`, "Epistemic boundary on impact"; ADR-0064 (`graph_boundary`, the proved
table of the label).

## Context

`get_impact` says `exact` when it saw no gap in a list of callers. An open call takes that away from the symbol it
names. A call that names nothing took it away from nobody:

- `TABLE[i]()`, `(s.cb)()`, `f()` on a parameter, `getattr(o, "m")()`, `m.invoke(o)`, `(*fp)()`.

The site is in the graph, open, and its text holds no name of the function that it reaches. So a function called only
that way had no caller and the label `exact`. It was reproduced on Rust, Python, TypeScript, Java, Go and C with the
server of `9d4992f`, and `docs/limits.md` told it for Python and Rust as a limit.

Two obvious rules were measured and refused:

- **One site that names nothing lowers every answer of the graph.** Of the nine repositories first measured, commons-cli
  alone has no such site. requests has 1 for 2,501 call sites, ripgrep 31 for 20,794, hono 83 for 5,604: one call would
  lower the 441 `exact` answers of requests.
- **The number of such sites as a warning in every answer.** It says nothing of the function that was asked.

Most calls by reflection do have a name, `invoke` or `Call`, which is that of another function. So the sites alone do
not even show that reflection is there.

## Decision

1. **The function tells, not the call.** A call reaches a function through a value only when the program made its name a
   value first: in a table, as an argument, in an assignment, behind a dot, behind `&` or `::`, under a decorator, as a
   component of JSX, or as the string given to a function that finds a member by name. The parser collects these names,
   one set for each file (`File.value_reads`), and leaves out a name that a scope around it binds: a parameter or a
   local variable is another thing. It is bound only where the language says so: after its declaration in Rust, Go, C,
   C++, Objective-C, Swift and Ruby, in the whole function in Python and TypeScript. An alias that an import gives is
   the name that it stands for, in the file that writes it.
2. **A function or a method whose name is in one of the sets is a `lower-bound`.** `epistemic_reasons` names the files,
   so a reader opens them and sees who takes the function.
3. **What a method and a path are is used.** A bare name is never a method, except in the languages and the places where
   it can be one (Ruby, Swift, the body of a class). `Shape::area` in Rust is not the `area` of another type of the
   repository, by the rule that an open call already follows (issue #392). The name has to be read in a language that
   can call the function: Java and Kotlin together, C, C++, Objective-C and Swift together, each other one alone.
4. **The table of the label does not change.** The fact is one more way to be called by a call that nobody resolved, the
   cell `is_called_openly` of `graph_boundary`. Its program, its proof and its rows stay as they are.
5. **A graph without the names does not say `exact` of a function.** A graph that was built before asks for a full
   index: a refresh reads only the files that changed.
6. **A name that the program computes stays a limit.** `getattr(self, name)`, `handlers[i]()` over the exports of a
   module and a `Method` found by a loop can reach any function. requests and click hold the first, hono the second and
   commons-lang the third, so to count it would leave them no `exact` at all. The same goes for a macro of C whose
   definition makes the call, for an alias that another file gives, and for a function that a framework finds by an
   annotation. The definition of a macro of Rust is read: what it names or calls can be reached wherever it expands.
   `docs/limits.md` lists them.
7. **Type arguments are not part of a callee.** `new Foo<>()` stayed open under the name `Foo<>` and lowered nothing.
   The query compares what stands before them.

## Result

Measured on 31 December 2026 with the server of `9d4992f` and that of this change, one full index each, then
`get_impact` on every function and method. The rule was shaped while these answers were read, and those of the Java
repositories below: the shares are of code that it was tuned on, not a score on code that it never met. "No doubt"
counts the answers without a reason of their own: a graph whose coverage has a gap says `lower-bound` of all of them, as
five of these ten do. No answer went the other way. No list of dependents changed but in hono, where 6 have an importer
more, by an import of a `.tsx` file that this change reads right.

| Repository | Functions and methods | No doubt before | Lose it | Read by hand | of which reached by a call that the graph does not tie to it |
|---|---|---|---|---|---|
| requests c184a0aa (Python) | 635 | 441 | 24 | 20 | 12 |
| click fb0a8e1a (Python) | 1,308 | 825 | 115 | 21 | 15 |
| hono 62afa2ad (TypeScript) | 813 | 192 | 68 | 20 | 15 |
| zod 43ef1883 (TypeScript) | 1,767 | 418 | 142 | 20 | 14 |
| gin 151065a0 (Go) | 1,399 | 762 | 10 | 10 | 9 |
| cobra 7e347144 (Go) | 595 | 329 | 17 | 17 | 16 |
| ripgrep 496a9db8 (Rust) | 3,031 | 612 | 14 | 14 | 10 |
| fd 5affead9 (Rust) | 411 | 202 | 2 | 2 | 2 |
| commons-cli bc5e8591 (Java) | 1,271 | 694 | 3 | 3 | 1 |
| commons-lang b27fdbfb (Java) | 12,588 | 7,106 | 523 | 20 | 14 |
| Together | 23,818 | 11,581 | 918 (7.9 %) | 147 | 108 |

- Where more than 20 answers change, 20 were drawn at random; the one of click that the review of the rule added was read
  besides. For the 39 others the old `exact` happened to be right:
  the name that was read is that of another thing. 2 of ripgrep and 53 of commons-lang come from the type arguments.
- **Against the bytecode.** Twelve Java repositories compiled by `javac` give the calls inside the project, for 6,977
  methods. False `exact` answers went from 231 to 188, and true ones from 601 to 594. The 24 false ones that a method
  reference explained are gone. The 188 that stay are named calls bound to the wrong target, and constructors.
- **Six repositories of the other languages**, counted and not judged one by one. The answers that lose it, of those
  that had no doubt: sinatra 2e3f7913 (Ruby) 99 of 250, jq d5574cd7 (C) 35 of 573, AFNetworking d9f589cc (Objective-C)
  51 of 391, Alamofire e2b7fd32 (Swift) 18 of 985, okio 0ad572ba (Kotlin) 1 of 556, fmt efef5fd6 (C++) 112 of 1,411. Ruby
  calls a method by a bare word, which the graph does not hold as a call, so the rule tells these too.
- **What the review changed.** The first version let a variable of a function hide the name in the whole function, did not
  follow an import under another name, and skipped the definition of a Rust macro. Correcting the three took "no doubt"
  from 9 more answers of the ten repositories, 8 of them right: functions that only a macro of ripgrep calls. It gave
  none back there. In C++ it adds a few constructors, whose address cannot be taken: the doubt is useless, not wrong.
- **What a list of ways to hand a function over changed.** The reviews found holes one by one: a function given to a
  template of C++, the key of a field in a pattern of Rust, a finder imported under another name. So some 200 ways were
  written down, in the eleven languages, each with a function `target` that it hands over. 44 were missed: also
  `Depends(target)` in an annotation of Python, `a[pick(target)] = 1`, `add(_:to:)` in Swift, `%i[save]` in Ruby, the
  key of a map in Go (`map[int]string{keep(save): 1}`) and `object.save` in C++. All are read now, and the list is a test, with a second one of names that are no value. The table above does not change.
  jq goes from 35 to 109 of 573: the 74 more are functions of its table `function_list`, which it fills through a macro,
  and they were `exact` with no caller. sinatra goes from 99 to 101, two methods called by `%i[encode generate].each`.
  fmt goes from 112 to 145: the constructors of the types that a template is given, which it can build
  (`std::make_unique<Impl>()`).
- **Why the type of an alias and the one behind `->` are read in C++.** They stand where a template takes a type, and a
  review asked to leave them out, as they build nothing by themselves. What they name is built without its name:
  `using One = K; One a(1);` and `auto make() -> K { return {1}; }` call `K::K(int)` in the object file of `g++`, and no
  call site of the graph spells `K`. Without the read, the answer for that constructor is `exact` with no caller. An
  alias that nobody uses costs a useless doubt.
- **What a declaration of C++ builds.** The grammar takes `static Registrar r(save);` and `std::thread t(a), u(save);`
  for declarations of functions with a parameter of the type `save`. They are read as constructions as well, at the level
  of a file too, unless what they give back is a type of the language (`void f(save);`, `unsigned f(save);`). C has no such construction, and
  nothing is read there.
- **Where an import stands.** A function runs after its file is read, so the import that gives `getattr` another name can
  stand below the function that calls it. The names that the imports give are kept before the walk, in the files that
  spell a finder. They count in the whole file, so one word can stand for two finders, as when a function imports
  `getattr as attrgetter` and another calls `attrgetter`. Which import a call sees is not followed: what either finder
  takes is read.
- **What stands between two names in Rust.** An invocation of a macro can take any token, so a name between `::<` and `>`
  there is read as any other (`register!(route::<save>)`). Only in the definition of a macro, which is written as code
  is, is it a type. A type that such an invocation names costs the `exact` of a function of the same name, and of no
  other. An alias is followed through the aliases of the same file, each once, when the path before it names this module
  or one around it (`use self::first as second`); `use api::first as second` names something of `api`.
- **What a hostile file costs.** Each decorator of Python looked at every sibling after it, so 4,000 of them took 12
  seconds, after the deadline of the parser. The walk now carries the place of a node and never asks the tree for a
  parent or a sibling, which the tree finds by a walk of its own. 20,000 copies of each of 37 constructs take under a
  second in a debug build, and a test holds it. A comment is a child of what it stands in, so what a call is given is
  looked for in one pass. When each child was asked for by its number, the release binary indexed a file of 100,000
  comments after `export default` in 20.6 s and one of 200,000 in 79.0 s; it takes 1.4 s and 1.8 s now.
- **Cost**, of the first version. Three indexes each, alternated, on a shared machine: 8.1 to 10.5 s for ripgrep (7.9 to
  10.0 s before), 21.1 to 27.8 s for commons-lang (20.0 to 27.3 s), so no difference shows. The graph of zod grows by 0.2 %, that of ripgrep
  by 0.1 %. A question costs more, for it searches the names of every file: over 300 symbols asked in turn, the median
  goes from 85 to 99 ms on commons-lang, from 52 to 59 ms on ripgrep and from 25 to 28 ms on requests.
- The accuracy gate says 0.927, as before.

## Consequences

- A graph that was built before this change gives no `exact` for a function until it is indexed with `full: true`, and a
  refresh or a shared artifact of that age is refused with that advice.
- A name is compared without its type, as an open call is. A property `text` read on any object lowers each method
  `text`. The way to win those back is to type the receiver, not to drop the reason.
- A class that is passed as a value and constructed through a variable is not told. A type given to a template of C++
  is: its constructor is a `lower-bound`.
- A test that a decorator marks through a variable (`@needs_fd`, where `needs_fd = pytest.mark.skipif(..)`) loses
  `exact`. A decorator written `@pytest.mark.x` does not.
- A new language does not compile without its row in `src/parser/value_reads/grammars.rs`, and a kind that its grammar
  does not have fails a test.
