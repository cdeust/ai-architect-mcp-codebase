# ADR-0067: a Java call is bound by the rules of its compiler

**Status:** Accepted
**Date:** 2026-12-31
**Decision-makers:** cdeust
**Related:** `src/java_unit/`; `src/resolver/calls/java_types/`; `src/graph_store/java_units.rs`;
`scripts/java_api/ApiTable.java`; `tests/java_incremental_types.rs`; ADR-0055 (languages described by tables); ADR-0062
and ADR-0064 (every decision is proved); issue #614 (the proof for one shape of static call, which this replaces).

## Context

- The resolver bound a Java call by the name of its method, but for one shape of static call (#614). A name says little in Java: a class has several methods of
  one name, and most calls go through a receiver whose type stands elsewhere. Measured against `javac` on twelve public
  applications, `c68b015`, where this work started, found 45.79 % of the calls, 68.26 % of its edges were right, and 1,406 of its 2,517
  `exact` answers missed a caller.
- What a call means is written down: the Java Language Specification (JLS) gives the rules that every compiler applies.
  They need the declarations and the types of the whole program, and those of its libraries.
- The server compiles nothing, starts no network and has no class path. Many repositories do not build where they are
  read, and the libraries are not there.
- ADR-0055 describes a language by a table of its node kinds. A table says where a call stands. It cannot say which
  overload it means.

## Decision

1. **The index keeps what a compiler reads.** `java_unit` writes, from the syntax tree that the index holds anyway, the
   declarations and the bodies of a file without comment, literal value or layout. The graph stores one row for each
   file (`JavaUnit`). The resolver reads neither the disk nor the syntax again, and a graph that is updated file by file
   holds the facts of one written at once. The walkers of ADR-0055 stay what finds the nodes and the call sites.
2. **The resolver applies the JLS.** Scopes (§6.3 to §6.5), members and inheritance (§8, §9), constructors (§8.8, §15.9),
   the three phases and the most specific method (§15.12.2), inference as far as calls need it (§18), lambdas (§15.27),
   method references (§15.13) and patterns (§14.30). Each module names the chapters that it applies.
3. **The signatures of the public Java SE API are in the binary.** `scripts/java_api/ApiTable.java` asks the compiler of
   a JDK 21 for them, through `javax.lang.model`: names, types and modifiers, without body, comment or parameter name.
   It writes the same bytes each time. 270 KB compressed. No class file of the analyzed project is ever read.
   The table is that of Java 21, and it tells of each type, member and supertype the release from 8 to 21 that it came
   with, which the same compiler reads with `--release`. In a project for Java 17, `new Bag().getFirst()` is the method
   that `Bag` declares and not the one that `ArrayList` has since 21. So a younger part of the API is a candidate that
   proves nothing while an older one fits: an overload, a method that it overrides, a class or an import around it. The
   build file settles it when it says a release that has the part. A release is read from the compiler plugin and the
   properties of Maven, `java.version` under the parent of Spring Boot, and the compatibility, the toolchain and
   `options.release` of Gradle. Of several, the oldest counts, and one that is not read counts as unknown. `source` and
   `target` are a lower bound as well: the JDK that compiles is no older.
4. **A binding is certain or likely, and says which.** `static-types` (1.0): every declaration that could compete was
   read, and the rules leave one. `static-types-partial` (0.9): the rules prefer one, and a type that no source shows
   could change the choice. The second makes an answer `lower-bound` by the rule that exists for every edge under 1.0.
   Conventions of names only ever choose among likely targets. An inherited method is likely at most when a nearer class
   that was not read in full may override it (§8.4.8): one of a library, one with a syntax error, or one whose accessors
   a `lombok.config` may rename.
   Whether a binding is certain is not decided by the code that finds it. That code says eight things: whether the source
   around the call was read in full, whether the receiver is known, whether all that the call may mean is outside of the
   project, whether every candidate was read, and whether the one found is accessible, applicable, the most specific and
   the only copy of its class. `rattle/java_binding` is proved to answer `certain` for a declaration of the project only
   when none of them is missing (`certain_only_when_all_is_known`), and the resolver reads the table that it prints. The
   proof is about the decision. That each fact is read as the JLS has it is what the tests and the measure below are for.
5. **A generated member is said to be one.** The members that Lombok writes are known from its annotations, because the
   next call of a chain needs their type. A call of one stays open with the reason `java_generated_member`, and is bound
   to no other method.
6. **A method that may have a caller without a call site carries a doubt** (`JavaDoubt`), and its answers are
   `lower-bound` with the reason in words. Five causes: an annotation that a framework or a code generator may read;
   a call that the compiler inserts (`super()`, a `for` over an `Iterable`, a resource of a `try`, the `toString()` of
   what `+` joins to a string, JLS §5.1.11); a file that no Java
   parser reads in full, and that holds its name; a site that is only likely to mean another method of its name; a file
   of settings or a row of the graph that could not be read, which makes every method of Java doubtful. The doubts are
   facts that `graph_boundary` of `rattle/` already asks for.
7. **Only what can call Java lowers a Java answer.** One minified script that the parser reads in part made every answer
   about a Java repository `lower-bound`. The gaps of the files of other languages no longer count for a Java method,
   except Kotlin, unlisted directories and what a person excluded.
8. **The code of a class outside of its methods has a node**: `<clinit>` and `<init>`, the names of the class file format
   (JVMS §2.9). It is no dead symbol.
   A call of a constructor goes to the constructor, and its class has the caller among its users (JLS §15.9).
9. **A graph of another form is refused.** `java_fact_form` is "2". An update of an older graph asks for a full index.
   A graph says as well that this resolver has ended over it (`java_resolver_pass`), and an update takes that back until
   it has ended again. Without it, each gap of the graph counts for a Java answer as it did before this change, so that a
   graph of an earlier release that is opened as it is gains no `exact` answer; and in a graph of this form each method
   of Java has a doubt.
   A graph can come from somebody else. A row of `JavaUnit` is read as a stream, up to 32 MiB and 256 times its size in
   the graph, and each index that it holds is checked before the resolver follows it, in a type that no code of the file
   holds too. All the rows together have a budget too, since they are in memory at once: 1 GiB, or what
   `AP_JAVA_FACTS_MAX_BYTES` says. It does not follow the size of the graph, which its author chose: 32 times that size
   let a graph ask for any memory. The sizes are asked before the rows, which come in parts. Once the budget is spent no
   other row is kept, and the message names the variable. It counts the serialized text that
   they expand to, not the memory of the process, which holds about 3.5 times that for the same facts; over the twelve
   repositories that text is 3.3 times the source at most, so that the default holds 300 MB of Java. A row that fails, or
   past the budget, is a file that was not read. A type stands in its row as a
   list of tokens, so that a source is read however deep it nests one: as a tree of JSON, one of about thirty levels left
   the whole source out (the most is 4 over the 3,803 sources of the twelve repositories). The index writes no row that it
   could not read back. For a source that expands past the 32 MiB the row says that nothing was read, and no rule by the
   name alone answers for its sites. It lengthens the row of a source that repeats itself, which compresses further than
   that.
10. **What a tool can call and the graph cannot read is a doubt, by rule and not by library.** Code that a processor
    writes reads the properties of the types that it is given, asks `hasX()`, and compares, hashes and prints their
    values. Kotlin and Groovy write `it.name` for `getName()` and `it[0]` for `get(0)`. An XML file names a class in full.
    A script of Gradle calls the Java of `buildSrc`. The text of an annotation can hold an expression. The names that
    these hold make the answer `lower-bound`. Each rule has a case that a real compiler, processor or tool has run.
11. **The build files say which copy of a class a module sees.** Two modules may hold a class of one name (JLS §7.3). A
    file means the copy of its own module, else that of a module that its `pom.xml`, `build.gradle` or
    `build.gradle.kts` asks for, directly or through others. When the build shows no copy, the class is one that no source
    shows. A build file that computes its dependencies decides nothing, and the nearest path does, as a likely target.
    In Gradle, what the script of the root asks for outside of a block is for the root alone. `allprojects` and
    `subprojects` ask for the modules below, and a block that is not one of these, or that hangs on a condition, makes
    the copy a likely target (docs.gradle.org, "Sharing Build Logic between Subprojects").
    A dependency of Maven is a module by its group and its name. Where the version, the classifier, the type or the scope
    may mean another artifact, the copy is a likely target. So it is where the dependency has no version and no file of
    the repository gives it one: its parents and the lists of versions that they import (`<scope>import</scope>`) are
    read when the repository holds them. The first that gives a version counts, in the order of Maven: the file itself,
    its parents, then each list. So a parent or a list that the repository does not hold leaves a doubt on what comes
    after it, and none on what comes before. The same holds of what a dependency brings, for a version that the module
    gives counts before the one that the dependency writes. That costs certain answers and not one call: 279 of 4,093 on
    the twelve tuning repositories, nearly all in one whose first list is not in it. The parent and the list of Spring
    Boot are published, and are taken to give no version to a module: it is so unless a repository holds a library that
    Spring Boot lists beside an application that uses it. What
    a file manages for another type or classifier says nothing of the classes of the module. The files are read as
    text; no build is run.
12. **What was not read is a doubt, before it is a rule.** Two rounds of review found calls that were certain and wrong in
    forms that the twelve repositories do not hold. Where a rule of the JLS is long and its case rare, the engine does not
    write the rule: it says that the choice is likely. So it is for a type of which two copies exist, a type argument that
    only a target fixes, a static import without source, several values of different types that go to one type parameter,
    the capture of a wildcard under a bound that names its own variable, a member of an inner class of a generic class,
    two interfaces without a link that declare one method, a conditional on a variable of its own condition, and a call in
    parentheses as the result of a lambda.
    The compiled program is what the graph tells, so where `javac` and the JLS differ, the engine follows `javac` or says
    that the call is likely. `javac` 21 calls `static a(List<X>)` of a parent, which `static a(List)` of the class hides.

## Consequences

Measured on 1 January 2027 with the release binary of this change, on the twelve repositories that the work was tuned
on. They say what was reached there and promise nothing for another repository. The judge compiles each repository,
reads the calls in the bytecode, and compares file, name and line. It is not in this repository.

| | `c68b015` | This change |
|---|---:|---:|
| Calls found | 45.79 % | 99.89 % (30,094 of 30,128) |
| Edges that are right | 68.26 % | 99.94 % (30,105 of 30,124) |
| `exact` answers that miss a caller, or name one too many | 1,406 | 0 |
| `exact` answers that are right | 1,111 | 3,814 |

On twenty-five other public applications, with the same program: 99.63 % of
the calls found (113,624 of 114,043), 99.58 % of the edges right (113,798 of 114,283), and 42 of 11,577 `exact` answers
wrong (0.36 %). 0.17.0 had 32.49 %, 63.27 % and 5,243 of 8,497. The work was not tuned on them, but they served to
choose between versions. Of the 42, 30 miss a caller that
only generated code holds, 4 miss a written call, and 8 name a caller that does not call. So `exact` is a rate that was
measured, not a proof.

The final test was run once on 268 other public repositories, on which no version had run, with the program built
from `e6d6a2f`: 99.17 % of the calls found (586,279 of 591,211), 99.80 % of the edges right (589,459 of 590,660), and 69 of
93,867 `exact` answers wrong (0.07 %, in 15 repositories; at most 0.29 % at 95 %). 54 of the 69 miss a caller that only
generated code holds. On 25 more, also run once: 98.78 % (84,386 of 85,429), 99.96 % and 0 of 7,474. Reviews of the
pull request and generated programs then corrected the program. Run again, it finds 99.18 % on the 268, with 67 wrong `exact`
answers of 90,006, and gives the same counts of calls found on those 25 and on the twelve. The tables and the
counts of 0.17.0 are in [the evaluation](../evaluation.md#calls-of-java-compared-with-a-compiler).

- **Each rule of doubt has a price, and a case that was run.** Of the methods that the judge asks about, these would
  answer `exact`, and rightly, without that rule alone: 316 for the code that a processor writes, 224 for an annotation on
  the method or its class, 157 for a site that is only likely, 74 for a name read as a value (ADR-0068), 59 for a class
  that an annotation names, 15 for a grammar, 4 for the text of an annotation, 4 for an XML file, 1 for `hasX()`. A rule
  that took the header of a generated source for a doubt cost 439 and prevented nothing there; on the
  twenty-five, an earlier version that had it gave 2 wrong `exact` answers less and 116 right ones less. It is not here.
- **An honest answer costs some `exact` ones.** A method with an annotation of a framework is `lower-bound`, also when
  nothing calls it.
- **Time and size.** The processor time of a whole analysis by the release binary, as the mean of three runs that
  alternate with those of the version before: 2 % more, 11 % less and 2 % more on the three largest repositories
  (114,578, 114,558 and 46,185 lines). The graph is 16 to 21 % larger, and the memory at its peak 7 to 12 %.
- **The other languages do not change.** The nodes, the edges, the call sites and the answers of `get_impact` for some
  sixty symbols each are the same, line by line, as those of the version before, on six repositories in Swift,
  TypeScript, Python, Rust, C and Go.
- **Two compilers check the rules in the tests.** `javac` 21 compiled four sources written from the JLS, and Lombok
  1.18.36 one with its annotations. The calls and the members that they wrote are the expected results of two tests. The
  comparison found eight errors that the twelve repositories did not show.
- **The proof of #614 is replaced**, with its column `java_static` and its marker. It covered one shape of call, which is
  now one case among the others, and `rattle/java_binding` covers the decision for all of them.
- **A hierarchy has a bound.** Each class holds its supertypes, so that a chain of 8,000 classes took 2,146 MB and a
  chain on as many unread interfaces 3,410 MB. A class keeps 256 of each kind (the most is 34 in the twelve
  repositories), and these take 599 and 650 MB. What is left out leaves a doubt.
- **A type and a file have a bound.** `var b = Map.of(a, a)` doubles a type, so that thirty such lines never ended. A type
  of more than 256 parts is unknown (the most is 13 in the twelve repositories), and the walk of a file ends after a
  number of steps that grows with the file. A module sees at most 1,024 others.
  Past each of these the answer is a doubt, and no rule by the name alone answers in its place.
- **A file has a limit for what it makes others write.** A compact constructor has every component of its record, and a
  builder every type parameter of its class: a text of 200 KB could ask for hundreds of millions of them. Past 1,048,576 in
  a file, a type is one whose members are not all known. What a superclass, an annotation or a signature says of a class is
  asked once, and an `import static .. .*` costs steps of the file. Thirty-five kinds of sources near the limit of 1 MiB,
  each timed at two sizes, found two of these that no review had.
- **What one line writes is held once.** A `pom.xml` of one megabyte held its group of 400,000 letters in each of
  thousands of dependencies, a property of a few profiles was asked again at each use, and each setter that Lombok writes
  held all the type parameters of its class. Names are shared, a property is asked once, and a type that each variable of
  one declaration or each generated method would hold has a bound. Twelve hostile projects of one file each end in 1 to 16
  seconds with at most 500 MB, on four cores (1 January 2027).
- **A full name is a place in a tree.** Each class held its full name as a text, and each lookup in a package or through an
  import made another: a package of 500,000 letters over 50,000 classes took gigabytes. Each identifier now stands once
  under the name before it (`paths.rs`), and two names are compared by their place. A limit on the length of a name was
  tried and left out: it refuses such a file and keeps the cause. For the same reason the components of a record, the
  builder of a class, the bounds of a type variable, the arguments of a shared supertype and the parentheses of a Gradle
  script are each read once, and not once for each part that asks for them (second review of #679).
  The graph had the same cause in `java_owner`, where each top-level type holds its package for the HTTP contracts of
  Spring: a package longer than its SHA-256 is now held as that digest, and both sides of the comparison write it so. A
  package of 360,000 letters over 24,000 classes went from a stop for lack of memory, over 8 GB, to 7 seconds and 341 MB.
- **A declaration is shared by its uses, and a build file by its modules** (third review of #679). Each call copied the
  parameters, the type variables and the bounds of each method it could mean, each name looked through the type
  parameters of the classes around it, and each module held what its parents and the scripts around it ask for. A call
  now holds the declaration itself, unless the receiver gives a type to a variable in it: that copy costs as many steps
  of the file as it has parts. A variable is found by its name. What a build file says for many modules is one list for
  all of them (`module_index.rs`, `gradle_modules.rs`, `maven_modules.rs`). A method has at most 255 parameters, as in a
  class file (JVMS §4.3.3): a class with a longer one is one that no compiler accepts, and its members are not all known.
  A limit on the type parameters of a method was tried and left out: `javac` 21 accepts 5,000 of them. Those of a class
  come under the bound of a type: `this` has one part for each, and each expression looks at the parts of its type. So a
  class with more than 255 of them, where the twelve repositories have no type of more than 13 parts, is one whose
  members are not all known: its calls are found, and none is certain.

## What it does not do

- Reflection, injection by a container without annotation and proxies have no edge.
- A method or a constructor of an anonymous class has no node, so a call of it has no edge.
- A supertype without source can declare a field that hides the name of a class (JLS §6.4.2). The name is taken for the
  class.
- A build file is read as text. A dependency that it computes, a version catalog, an exclusion by group alone and the
  order of the class path are not followed; Maven and Gradle are the only two that are read. An exclusion that names a
  module of the project leaves open all that the dependencies bring.
- Delegation in Kotlin (`class A : I by it`) calls each method of a Java interface, and nothing in the source names them.
- A generated source that the repository holds is read as it stands there. The next build may write another one.
- ADR-0068 compares names: a `::getName` in a Java file makes every method `getName` a `lower-bound`, although the rules
  above know which one it means.

## Alternatives

- **Ask a language server.** The optional pass does so for the languages that have one. It needs the libraries and the
  build, which is what a repository often lacks where it is read.
- **Read the class path or compile.** It would answer every type of a library. It would also run the build of a
  repository that nobody has judged yet, which this server never does.
- **Tables alone (ADR-0055).** They give the sites, and stay the way to add a language. The choice of an overload is an
  algorithm of the language, not a list of node kinds.
- **Keep one binding rule and answer less.** Silence gives no false `exact`, and no answer either.

## Sources

- The Java Language Specification, Java SE 21: https://docs.oracle.com/javase/specs/jls/se21/html/index.html
- The Java Virtual Machine Specification, Java SE 21, §2.9:
  https://docs.oracle.com/javase/specs/jvms/se21/html/jvms-2.html
- `javax.lang.model`: https://docs.oracle.com/en/java/javase/21/docs/api/java.compiler/javax/lang/model/package-summary.html
- Lombok: https://projectlombok.org/features/
