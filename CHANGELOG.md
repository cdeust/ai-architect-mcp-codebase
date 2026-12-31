# Changelog

All notable changes to this project will be documented here. Format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- **A call of Java is bound by the rules of the language (ADR-0067).** But for one shape of static call, the server looked for a method by its name. It now reads the types of the receiver and of the arguments by the Java Language Specification: overloads, constructors, `this()` and `super()`, generics, lambdas, method references, records, enums, patterns, static imports, and the code of a class outside of its methods. It knows the signatures of the public Java SE API and reads no library and no class file. Where two modules hold a class of one name, the `pom.xml` or `build.gradle` of the caller says which one it means, and it says the release of Java whose API the caller sees; no build is run. On 268 public repositories measured once, it finds 99.17 % of the calls that `javac` writes, where 0.17.0 found 41.22 %, and 69 of 93,867 `exact` answers are wrong, where 39,223 of 70,994 were. `resolution_method` is `static-types` when every declaration that could compete was read, and `static-types-partial` otherwise. Which facts make a call `static-types` is a proved rule, `rattle/java_binding`. A graph of an earlier release has to be indexed again in full before an update, and gains no `exact` answer as long as it is not.
- **An answer about a method of Java says when a caller may be missing.** It is `lower-bound`, with the reason, when a framework or a code generator may read an annotation of the method, when the compiler inserts the call, and when a file that no Java parser reads in full holds its name: Kotlin, Groovy, a grammar, a server page or settings. One of these files, or a source, that is too large, is in UTF-16 or UTF-32, or cannot be read does it for every method of Java. A call of a member that Lombok writes stays open as `java_generated_member`.
- **COBOL is read (ADR-0070).** Programs, entries, sections and paragraphs are functions of the graph, `COPY` gives the imports, and `PERFORM`, `PERFORM ... THRU`, `GO TO` and `CALL` give the calls, in the fixed and the free format, with several programs in one file and names that `COPY ... REPLACING` changes. The reader is written by hand, since no grammar for COBOL can be used, so there is no new dependency. **No answer on a COBOL symbol is `exact`**: the name that a `CALL` runs can come from a record, and a job, a transaction or CICS can run a program where no source says it. Fields and files are not read yet. A graph that was built before asks for a full index, which `analyze_codebase` does by itself.
- **A corpus of the bench can name what its language does not have.** `[not_in_language]` in `corpus.toml` takes a query out of the mean, with its reason. What the server does not read stays in and scores 0.
- **C# is read (ADR-0069).** Types, members, namespaces, properties, extensions, partial types, `using` and `global using`, the projects, and every branch of `#if`. A call goes to the overload that the rules of the language choose, or stays open with its reason. On the seven repositories that served to write it, Roslyn as the judge, 94.3 % of the calls have their target and 99.2 % of the targets are right; a held-out set has not been measured. So no answer on a C# symbol is `exact`: without that rule, 211 of 973 would have been wrong, nearly all on properties, whose uses are not call sites. The grammar is `tree-sitter-c-sharp`, pinned at 0.25.2.
- **A code file over 500 lines stops a pull request, an older one as well (CONTRIBUTING.md §4.1).** The limit was written and nothing held it, so sixteen files went over it, up to 1,497 lines. Each is split along what it is about, with no change of behaviour, and `scripts/check_file_lengths.py` holds the limit in the `regression` stage. It reads every file that git tracks, exempts only the tests and their fixtures, and refuses an extension that nobody has classified, or the name of a file without one. What a step of a workflow runs is code as well: 50 lines at most, and 500 for the steps of one file. The two pipelines each held a copy of three programs, 908 lines in all; these are now `scripts/ci_contract.py`, `ci_coverage.py` and `ci_release_tags.py`, and a release checks its assets with `scripts/verify_staged_release.sh`. A pull request that changes one of these three programs, or another script that the Pipeline starts beside the commands of `ci.json`, stays the owner's to merge (ADR-0062, point 22).
- **On `main`, a step that asks a service with a command of its own starts again when nobody answered (ADR-0061).** It holds for a package, a crate, a tool, a clone, a module of the proof or a tag. In 0.17.0 only a session of the model, a request of a program to GitHub and a step that is an action said so. One that was refused, or that was answered with a certificate that does not hold, stays red, whatever the network did beside it, and a release still waits for a person: it is a draft again unless it was verified. The compiler of the proofs is published once, although an answer of GitHub is lost.

### Changed

- **The README fits in a short read, and shows one picture.** It says what the server is for, shows one question with its real answer, and installs the plugin. The tools, the limits, the loop of architect-os, the playbook and the development notes are pages of `docs/`, which `docs/README.md` lists. Each number stays compared with its source, in the page that states it: `scripts/check_doc_claims.py` reads four documents, and no longer takes `--readme`.
- **The picture of the README is a banner, read on a computer.** It is 838 by 340, the width of the README on GitHub, with its three steps from left to right; it was a portrait for a phone. A test refuses another size, and a text that runs past its card is refused by name (`LAYOUT_CARD_OVERFLOW`).
- **The README has a section for each question of a new reader: what you get, a real example, the installation, alone or in a loop, the main limit.** `docs/README.md` groups its pages by what you come to do. The README says that Codebase works alone, what it does in the loop of architect-os and what has run there. Its two badges are gone: the last line of links names the licence and OpenSSF Best Practices.
- **A picture draws the few sentences that its data picks, and the page tells them all.** `draws` names them in `docs/diagrams/*.json`. One that is not a sentence of the same card is refused.

### Fixed

- **`get_impact` no longer answers `exact` for a function that a call can reach without naming it (ADR-0068).** `TABLE[i]()`, a call on a parameter or a field, `getattr(o, "m")()`, `this::pay` handed to another method: the call site names nothing that ties it to the function, which then had no caller and the label `exact`. The parser now keeps, for each file, the names that it reads as values without calling them, and a function whose name is among them is a `lower-bound`, with the files in `epistemic_reasons`. A variable of the same name hides the function where its language says so, and no further. A name that the program computes stays a limit, which `docs/limits.md` states. A graph that was built before needs a full index: until then it says `exact` of no function, and a refresh refuses it.
- **A function handed over in a way that the parser missed no longer keeps `exact` (ADR-0068).** 44 ways were missed out of some 200 that are now a test: a function given to a template of C++ (`run<&save>()`), `Depends(save)` in an annotation of Python, `getattr` imported under another name, a call inside what is assigned (`a[pick(save)] = 1`), the key of a field in a pattern of Rust, `add(_:to:)` in Swift, `%i[save]` in Ruby, `register!(route::<save>)` and an alias of an alias in Rust, `map[int]string{keep(save): 1}` in Go, `object.save` and `static Registrar r(save);` in C++. In jq, 74 functions of its table of builtins were `exact` with no caller. The constructor of a type given to a template of C++ is a `lower-bound` too. A graph that was built before this change needs a full index again.
- **A file with thousands of decorators no longer holds the index.** The names read as values were collected in a time that grew with the square of a list: 12 seconds for 4,000 decorators and, in a first state of this change, 79 seconds for 200,000 comments in one expression, after the deadline of the parser. It now grows with the length of the file. So does the time to find the file of a node whose path holds many `::`, which a folder may do on Unix.
- **An open call that spells type arguments names its target.** `new Foo<>()` and `x.parse::<u64>()` were compared with their arguments, so they named nothing and the answer for `Foo` stayed `exact`.
- **An import of a `.tsx` file that spells the extension of a `.ts` one is resolved.** `import { rate } from "../src/tax.ts"` was read as if `../src/tax.ts` were the file that imports, so `rate` lacked an importer.
- **The case of an extension no longer decides whether a file is read.** `Bill.JAVA`, `SHOP.PY` or `MAIN.H` were left out of the graph. A `.C` file is C++ or C by its text, as a `.h` is, and `language: "c"` or `"cpp"` keeps it.
- **A file that cannot call Java no longer makes every answer about Java a `lower-bound`.** One minified script that the parser read in part was enough: three of the twelve applications above never got an `exact` answer.
- The file of a symbol is the first file name of its id. The server took the first extension of its own list, so an id whose namespace ends like a file (`Api.cs::acme.go::Client`) was given to a file that does not exist.
- **`get_impact` no longer answers `exact` for a symbol whose id ends in a number, while an open call names it.** The parser ends the id of each function and method of Java, Go, Kotlin, Swift, C, C++ and Objective-C with a sequence number (`is#10`), and that of a second definition of a name in one place with its line (`is@10`: Python, Ruby, a Rust function inside another). The server looked for calls of `is#10`, which no source spells, so it saw no open call: the answer was `exact`, with `unresolved_callsites_naming_target` at 0. It now looks for `is`, in this graph and in those of `sibling_graphs`, and `detect_changes` with it. More answers are `lower-bound`: `docs/limits.md` says when two symbols share an open call.
- The installation no longer names a crates.io package that is not there: `docs/install.md` takes the binary from the release, with its digest and its provenance, and the description of the Gemini extension leads to it. Each step of that block runs only when the one before it succeeded, in a new folder, and the attestation has to be that of the tag that was downloaded.
- **The documents say what `exact` means.** The server saw no gap in a list of callers, and does not promise that there is none: a call by reflection, by a macro or by a function pointer can be missing from it. A picture of the README said that an answer tells when a caller may be missing. `docs/limits.md` now lists every reason for `lower-bound`; one edge found by deduction was not among them.
- `scripts/check_doc_claims.py` compares the table of the tools in `docs/tools.md`, its Core column and the row of the `core` profile with the server. It read the list above them alone, so a tool could lose its row.
- **A job starts again for a silence that something shows, and not for a text that a refusal has too (ADR-0061).** "Failed to resolve action download info" was taken for a service that is down. The runner writes it for an action that is not there, a private one and a refused policy as well, so a job that could never pass was started again. Each word that `scripts/ci_github.py` takes for a silence was looked for in the program that writes it, or measured against a server that refuses. A text that ends every failure ("after 3 attempts", "Docker pull failed", "Can't use 'tar -xzf'") now counts for nothing by itself: the reason beside it decides, and for docker its own lines in the log of the job. A name that was not found counts when it is that of a service that the steps ask. The statuses 501 and 505, an alert of TLS, an end of HTTP/2 that asks for another version, and a session of ssh that the server ended by its own choice are refusals. Each has a test with the refusal that starts nothing and the silence that starts again.
- **A lost job starts again though GitHub lists its run late (ADR-0061).** A list of runs can lack one for some seconds after its end: run 51703929510 ended at 02:08:20 on 25 December and was in the list at 02:08:25. A sweep of `job-retry.yml` that read such a list succeeded without the run, and every later one passed it over. The run whose end starts a sweep is now read by its number and its attempt. Each sweep that waits has its turn, where a newer one cancelled it. The log says in words why an answer of GitHub counted for none.
- **A run that ended is dealt with, and once, over all the sweeps of `job-retry.yml` (ADR-0061).** A sweep looked in the lists for what ended since the last one. So a run that has to wait, or that a list had late, was passed over by the next, and one that a list still had was started or told to a person again. Each sweep now writes one line on its own job: when it looked, each run that it leaves, and each end that was dealt with. The next one reads each run that was left by its number, and looks at what ended since an hour before that line, but for the ends that it names. Without the line of a sweep that GitHub cancelled, lost, or does not answer for, the one before it is read, so nothing is passed over. A person can start an old sweep again: nobody is told again. It is proved over any number of runs and of sweeps that no end is lost and that what was dealt with is left alone (`rattle/job_retry`, sections `look` and `earlier`). A run that GitHub still gives as it was before its end is held too; one that somebody deleted makes no sweep red. One about which GitHub gives no answer made each sweep red until a person deleted it: the first is red now, and one more after 30 days, which names it to a person (section `refused`).
- **A lost job starts again though GitHub lists the jobs of its run late (ADR-0061).** GitHub gives the end of a run, its jobs and what it says of a job in three answers, and each can be older than the one before: no job, one without its end, those of the attempt before, or one that did not pass and does not say why. `job-retry.yml` took such a list for the whole, found no cause and passed the run over for good. A run is now judged on the jobs of the very attempt that ended, each as it ended. Until GitHub lists them so, the run is held. One with a job of a later attempt was started again since, and is left to the end of that one. A few runs never have such a list, so GitHub has an hour for it. Then the jobs that it lists as they ended are judged without the others: a job without a machine starts, alone, beside one that stays in the queue for good. When none of them starts, the log says that a person looks at the run, and no sweep is red for it or holds it (`rattle/job_retry`, sections `entry`, `listed` and `cause`).
- **A run that GitHub starts again no more is named to a person, whenever it was created (ADR-0061).** GitHub runs a run again for 30 days. A sweep listed the runs that were created in the last 30 days, so one that was created before and ended since the last sweep was named to nobody. It lists those of 35 days more now, as long as GitHub lets a run go on. A run whose wait was over long before was asked for after its 30 days, which GitHub refuses, at each sweep: it is named to a person too.
- **No run of a pull request is taken for the last sweep of `job-retry.yml` (ADR-0061).** The program looked for it by the name of its workflow and of the branch. A pull request can add an event of its own to that file, from a branch that a fork calls `main`: its run had both names, and the jobs lost before it were left alone. A sweep is now a run of this repository on `main`, by one of the two events of the file, and each of these facts is read again on what GitHub gives.
- **A newer run of which nobody knows the pull request no longer stands for an older one (ADR-0061, point 8).** `job-retry.yml` took a newer Pipeline in which GitHub names no pull request for one of the same, so a job without a machine of an open pull request could stay red for ever. That run replaces nothing for sure. While it goes on, the older one waits for its end, is named by every sweep and is never dropped; once it has ended, the older one starts. A newer run of the same pull request is still never stopped (`rattle/job_retry`, sections `newer`, `run` and `turn`).
- **A merge waits for a newer Pipeline that may be of the same pull request (ADR-0065, point 17).** A pull request that is opened again has a new Pipeline, on a later merge. Where GitHub names no pull request in it, the resolver passed it over, so an older success could merge while the new one still ran. It now waits for the end of that run and names it in its notice. The end of any Pipeline of a pull request wakes the resolver, a failure too, so the wait ends whatever became of the run; once it has ended, the run counts for nothing beside one that names this pull request. The start of a job again follows the same rule (`rattle/tested_run`, sections `pipeline` and `wake`).
- **A review that is asked for, begins or blocks while the resolver reads holds the merge (ADR-0065, point 18).** GitHub binds a merge to the head alone, so the resolver read the pull request and `main` again before it asked for one. It kept what the reviews, the Pipeline and the threads had said at first. All of it is now read a second time, by requests of its own, then the last Pipeline once more, and last the threads and the pull request itself. So a title, a label or another base that a person gives it while the reviews are read holds the merge as well, and the notice says what holds it. When nothing changed the merge is made, and no model is asked for more.
- **A merge goes into the `main` that it was judged with (ADR-0065, point 18).** `main` can take another merge while the resolver reads for the last time, with the head and the Pipeline of the pull request as they were. Nothing compared the two, so a change could merge beside another one that it was never judged with, and an update of a dependency without the review that it needed by then. The resolver now asks git where `main` is just before the merge. When it moved, or the Pipeline, the branch of the pull request or the commit of its base is another one, everything is judged again with what is there. A run judges five times at most, then ends without a merge and starts again by itself. The rule is proved, and that a run ends too (`rattle/merge_gate`, section `last_look`).
- **What gives a decision of the server its facts is compared before a merge, wherever it is (ADR-0062, point 17).** `rattle/surface.json` named the files of the server that ask a proved table, and none that only gives one its facts, such as `src/history/git_log.rs`, or `src/git_diff/coverage.rs` once `src/git_diff.rs` was split. A change of such a file could merge beside a change of the decision, and nothing judged the two together. The whole of `src/` is on the list now, with the versions of the parsers and of the store that the server is built of (`Cargo.toml`, `Cargo.lock`). A program that follows the calls does not see what one file writes in the graph and another reads there, so none is left out. Two changes of the server that are open at once wait for each other more often.
- The tables of `docs/architecture.md` read all the code of the server. After a field or a variant that is compiled for the tests alone, the reader left out the next item as well, so a use could be missing: that of `runtime_policy` by `graph_store` was.
- **What lets an update of Dependabot merge without a review is said of the head (ADR-0064).** The resolver read the one commit that GitHub listed for the pull request, and did not compare it with the head that it judged. Another commit than that head now leaves the update to its review.
- **No list excuses what the MCP registry serves any more (ADR-0064).** `scripts/marketplace_pins_registry.py` had a list of names, `PENDING_REGISTRY`, and a name in it excused any difference: a registry ahead of the repository, and one that a release never reached. The gate now reads facts: the version that the registry serves, and whether the tag of this version is there. The registry may be behind only while GitHub says that there is no such tag; a newer version always fails. Once the tag is there, the gate asks a registry that is behind once more, and only this very version passes then. What cannot be read is named. A registry that did not answer was a success with a line in its log, as on 5 and 12 October. It is a failure now, and on `main` the job starts again by itself. An answer with a certificate that does not hold is a failure too, and a person has to see it. `rattle/registry_version` proves the answers, and the scripts read them from its printed table, which Cortex shares.
- **No pin of another plugin passes without having been verified (ADR-0064).** The gate gave a notice on a green run when GitHub did not answer about the releases or the commit of a pinned plugin, and when its repository is not there, while the same silence about the registry failed. It is one rule now: a pin passes once GitHub said that it is the latest release, and its commit once GitHub said that it is on the default branch. A silence fails, and on `main` the job starts again. A commit that the marketplace gives without a version is verified too: the gate passed over it. The list `PENDING_PINS`, which excused a version without a release and was empty, is gone (`rattle/registry_version`, sections `pin` and `commit`).
- **A plugin of the marketplace installs the version that it announces (ADR-0064).** The gate asked apart whether the version of a plugin is the latest release and whether its commit is on the default branch. The latest version beside the commit of an older one passed both, and people would have installed the older one. The tag of the version now has to name the commit that is installed. A `ref` beside a commit has to be at that commit, or be a branch that has it, and a `ref` without a commit has to be at the tag of the version. A version that comes alone says nowhere which commit it means, so it is judged by itself, as before. A `sha` that is no whole commit fails, as Claude Code refuses it, and so does a `ref` that is no text (`rattle/registry_version`, sections `entry` and `name`).
- **A limit of GitHub is a silence for the pin gate too, and its headers say it as well as its words (ADR-0061).** GitHub answers 403 past a limit, as it does for a permission that is missing. The gate took the first for the second, so a quota that was used up failed `marketplace-pins.yml` for good. One rule tells them apart for every program now, `scripts/ci_no_answer.py`: the words of the answer, `retry-after`, or `x-ratelimit-remaining: 0`. The other programs knew the words alone. Nothing waits for the end of a limit on a machine: the job starts again later. A 403 of another service stays a refusal (`rattle/no_answer`).
- **The tests of the pin gate can fail.** `marketplace-pins.yml` gave their output to `tail -5`, and a step without a shell of its own ends as the last program of a pipe does: whatever the tests said, the step was green. The pipe is gone. Two other steps wrote a digest through `tee` in the same way, of the bundle of a release and of the Rattle compiler, and now stop when it cannot be made. A test reads every step of the workflows for such a pipe.
- `refine_finding` has tests: no test ran it. They take a finding from its text or its file to the refined artifact, run each call again, and give each call what it refuses.
- The `unit` stage writes the coverage that it compares with the badge of the README. It said only that the two agree, so nothing told that a measure was a few hundredths of a point from the next percent.
- The gate of the marketplace pins sent the token of its job to the MCP registry, with the headers that it sends to GitHub. The token now goes to GitHub alone.
- The gate asks the registry for the latest version of this very name. It read one page of every version of every server with a like name, so a latest version on the second page was "not comparable", and that passed.
- The gate fails when it has nothing to compare: no `server.json` or `manifest.json`, no version in one of them, no name in `server.json`, or no version for this repository in the marketplace manifest. It said "All marketplace pins current." and had not compared them. Its reason to accept a repository without `manifest.json` was that Cortex has none; Cortex has one now.
- A `server.json` whose `repository` is plain text, whose description is no text or that is no JSON object, a pin that is no text, and a version with a number of more than 4300 digits stopped the gate with a Python traceback. Each has the name of its fault now, and the version is compared.
- `marketplace-pins.yml` starts for a pull request that changes `server.json`, `manifest.json` or `plugin.json`, which the gate reads. A test now compares the workflow with the files of the gate, with its tests and with the permission that it needs.
- `rattle/surface.json` lists the `manifest.json` and the `marketplace.json` that the gate reads, and the `.cargo/config.toml` that `scripts/unit_shards.py` reads: decisions are taken from them. Its test did not see a path that a script writes in parts, and left out `manifest.json` for every script because one script has a file of that name.

## [0.17.0] - 2026-12-25

This is a minor release. No answer of a tool stops at a constant any more: what
does not fit in one answer goes on in the next page, so several answers have
other fields than in 0.16.0. "Changed" lists them. `prepare_prd_input` answers
every reference that a text cites, and a read of the graph that fails is an
error, never an empty answer. The decisions of the server come from tables that
programs proved with Rattle print.

### Storage compatibility

- No index has to be rebuilt: the graph store stays LadybugDB 0.24.0. On Linux
  x86-64, an index of 192 Python files written by the published 0.16.0 gave
  this version the same functions, files and calls, and 0.16.0 read it again
  after this version had rebuilt it.

### Added

- **The pictures of this repository are drawn from its code, and each sentence names what holds it.** The README opens with a banner, and shows how an answer is made, what the server does of the AI-native playbook, how a change gets in, and what is inside the server; `docs/architecture.md` gives each module its line. `scripts/codebase_diagrams.py` reads the modules and who uses whom, the tools, the languages, the skills, the jobs of the workflows with their events and conditions, and every number where the code holds them, and draws them in the look that the three repositories share (`docs/diagrams/paper-look.json`). Each sentence names the code that does what it says and the test that holds it, or stands on the list of those that a person reads. The `regression` stage refuses a picture once a module, a tool, a job or a skill joins or leaves without its words, a number or a condition changes, a sentence has nothing that holds it, a function loses the text that a sentence rests on, its test is gone or switched off, the server names a way to open a connection or starts a program that the picture does not tell, or a text would not be read on a phone. The old banner, which said 26 tools for 30 and a number of stages and of tests that nothing checked, is one of these pictures now. The tree of the README and the request path of `docs/architecture.md`, which were written by hand and had gone stale, come from the same reading; the table of the states of stage 2 is compared with the code by a test. Once a week a job of `marketplace-pins.yml` compares the two files shared with architect-os and ai-architect-mcp-spec with theirs. The Status of the README says again what the unsafe-symbol check decides: Rust.
- **`prepare_prd_input` answers every reference that a text cites, whatever their number (ADR-0060, ADR-0061).** `prd_context` gains `matched_paths`, the cited files and directories that the graph holds, and `unresolved_references`, which names each other reference with its reason: no path, not a name, no declaration, several declarations, several files. A text with more than 32 explicit references used to get `ok` and an empty list, and an absent or ambiguous name used to disappear: the reader could not tell "not found" from "not looked for". A name is also found when the text gives its file by name alone or gives a directory, and an expression such as `process.execArgv` or a package such as `@scope/name` beside it no longer reads as the file to search. The answer goes out in pages: a reader follows `next_offset`. `preparer_version` is 1.4.0.
- **A job that got no machine or no answer starts again by itself (ADR-0061).** 16 runs from 16 to 23 December were red because no macOS machine was free, and each waited for a person. So did seven jobs that GitHub lost, thirty reviews that the model did not answer and two merges that met an `HTTP 502`, in a month, over the three repositories that share this program. `job-retry.yml` starts such a job and the ones that depend on it, and leaves a job that failed for the change: beside one, the others start one at a time. A run that a person or a newer run cancelled stays so. A silence counts for the step that failed alone, at its last attempt: the log of the job says which step wrote what. A step that asked for what is not there, such as a version of an action, failed for the change; only the image of an action reads the same when it is absent and when its registry is down, and is asked for again. A session that may write in the repository starts again only if it did not begin, a review posts no comment twice, and an issue that a person opened again after a merge stays open. Nothing starts for a pull request or an issue that is closed, whatever other pull request its branch has, nor for a run that a newer one stands for. A second loss, and a job without an answer, wait as long as the run lasts, which doubles. What is asked, when and of whom is proved (`rattle/job_retry`).
- **The Claude reviews read a pull request of any size, from the files of the default branch (ADR-0065).** A pull request could change the workflow and the prompt that judged it; now it only starts `claude-review-request.yml`, which holds nothing, and both reviews run on `workflow_run`. A job writes the input once with git: the 300 files and 20,000 lines that GitHub presents no longer bound a review. The diff is divided into parts of 512 KiB, one session answers for each, and the sum of their answers is the verdict: every part must be approved. The sessions have no shell, no web access and no token that writes; a job without a model posts their answers, in as many comments as needed. The resolver reads the verdict from the step `Verdict approve` or `Verdict block` of the run, never from a comment. The budget of three reviews and the label `claude-rereview` stay. A later review reads what the last one has not read, decided for each file on both of its versions, so a merge that undoes `main` is read; what was pushed is given alone only when it shows its lines, on top of a change whose lines the last review records as shown, so an image that becomes a script is read whole. Every Blocker of the earlier reviews is now handed to the next one, and stays open until a review that was given it says why it is settled: each result names the reviews it answers for, so a run started again, which answers last for the input it had, hides none; a session started again keeps the Blockers of its first attempt open, and counts as no answer when it ends without one; a line longer than a session can be shown at once is written as several; a review whose result cannot be read blocks the next one instead of counting as clean, and is named to each review after it until a published one has said so. A NUL byte no longer hides a file from the reviewers: they see its lines, or its name when it is an image or a font in a plain file (never a program or a link), and a file that can be neither shown nor recognised blocks. The last review decides: one that gave no verdict holds the merge, and so do a verdict on another diff and a review that found something after the others were counted. Both reviews, with every file that they load and the documents that they name, are among what judges pull requests: the owner merges a change of them (ADR-0062, point 22), unless all of it is actions that move to a later version (ADR-0063). Their programs are all in `scripts/`, and `scripts/ci_start.py` starts them. No name of a file, of an author or of a version ends a line of a log, where it could have been a command.
- **An advisory Claude security review of each pull request.** `claude-security-review.yml`, taken from ai-architect-mcp-spec and architect-os, reads the diff of a same-repository pull request, once, against this server's own trust boundaries (`.github/claude-security-review/scan-instructions.txt`). The reviewer has no shell, no web access and nothing to post with: it returns JSON, and a second job, without a model or the subscription's secret, validates it and posts it as `github-actions[bot]`. It holds no merge.

### Changed

- **No answer stops at a constant (ADR-0061).** The size of the repository or of the request decides the work. A repository of any number of files is indexed, the history is read whole, every reference, call site, symbol of a diff and row of a query is answered. Each list that does not fit in a response goes out in pages: `offset`, `total_count`, `truncated`, `paged_lists` and `next_offset`, which the last page does not have. The bounds that stay protect a resource, and the answer names what is past them; the decision lists them all.
  - `get_impact`: `offset` counts the entries of `paged_lists`; `primary_list`, `secondary_lists_paged` and `foreign_callers_paged` are gone. `get_context`, `get_symbol`, `detect_changes`, `cluster_graph`, `resolve_graph`, `validate_prd_against_graph`, `check_security_gates` and `verify_semantic_diff` take `offset`.
  - `query_graph` takes any offset; `query_offset_exceeded`, `query_row_limit_exceeded`, `facts_size_exceeded` and `result_size_exceeded` are gone, and `missed` and `compiler-http` have pages.
  - `resolve_graph`: `cross_repo_definitions` replaces `cross_repo_sample`. `cluster_graph`: `clusters_truncated_at` is gone.
  - `lsp_resolve` asks about every call site; `timeout_ms` is the time for one answer, no longer for the pass, and `skipped_by_reason` counts what got none.
  - `index_history` reads the whole history by default and says `remaining_commits`. `build_codebase_brief` shares `max_bytes` between its lists, gives the total of each, and refuses a budget that cannot hold the counts. `export_wiki_skeleton` writes its whole report to `report_path`.
  - `AP_ARTIFACT_MAX_BYTES` bounds what an imported graph artifact may unpack to.
  - The Rust library loses what those bounds and samples needed: in `prd_input::matching`, `extract_verbatim_identifiers`, `tokenize_natural`, `clean_token`, `search_and_classify` and `MAX_TOKENS` (`prd_input::prepare` does their work); `bridge::count_cross_repo_resolvable`, `clustering::ClusterMemberships`, `cochange::PairAgg`, `indexer::TOTAL_BYTES_EXCEEDED`, `GraphStore::execute_read_only_query` and `GraphStore::community_ids`.
- **The cost of a Rust file follows its size (ADR-0061).** Each call site read its whole function and file again: a function of 1,000 calls was not indexed in 100 seconds, and is in 1.5 now. `detect_changes` reads the impact of all the symbols of a diff at once: 793 files take 3 seconds in place of 42.
- **The CI divides the tests between runners by their number, runs its jobs side by side, and a release takes the binary that `main` tested (ADR-0061).** LadybugDB's C++ is no longer compiled: that made the Linux builds of a release take 22 minutes in place of 3. A schedule on `main` (`build-cache.yml`) writes the build caches that every pull request reads, and nothing else writes them: a merge by the resolver could not, so none was written.
- **The verdict of `codebase_verify`, and the nine facts behind it, come from decision tables that programs proved with Rattle print (ADR-0059, ADR-0062).** Ten programs of `rattle/` print the files of `src/decisions/`, and the server looks each answer up there. The proof covers the printing, what each fact says of any number of rows, the sums over a syntax tree of any size, and the check of the components of a graph. The loops that the server runs are the proved text, copied by `scripts/proved_sources.py`. What a row of the graph says is an input and is not proved. The job `proof` proves the files that the commit holds, unless a scheduled run of `main` (`rattle-record.yml`) has proved the very same: it signs an attestation that names the run, the attempt and the job that proved, the commit, and each file with its digest, the workflows and the scripts of the proof included. The question is asked in the version of `main`, never in that of the pull request (`scripts/proof_record.py`). Whether the files of a commit are proved at all is a proved decision as well, and a refusal names every file at fault. The build files that could turn a proof off have to be the text that `scripts/proof_inputs.py` writes, and the claim of each program the one whose digest is there: it prints its table and makes no other call. A weakened set may only change sources. The step that builds and runs these programs has no token, and nothing that it writes is read. The jobs `merge` and `tag` refuse the proof of another commit, the resolver requires `proof / proof`, and it makes one merge at a time. `rattle-toolchain.yml`, started by the owner, builds the compiler from its sources at the commit it is given, so a new one is published before the pull request that pins it. The first compiler was built by the same script before that workflow was on `main` (ADR-0059). `release.yml` no longer restores a build cache.
- **The other decisions of the server, and those of the CI, come from proved tables too (ADR-0064).** Twenty-one more programs of `rattle/` print them: where a page ends, which reference of a text is proven, which claim of a PRD is blamed, when an answer is `exact`, when a language server is ready, what a gap hides; and for the CI when a pull request merges, what a review reads and says, which reviews hold a merge, when a dependency update needs a review, which change of a workflow is only the update of an action, which systems a change is tested on, which binary a release takes, which run spares a proof, and which job starts again. The theorems hold for any number of rows, comments, jobs or files. The code reads the tables and holds no second rule.
- **Every test has a result (ADR-0066).** Fifteen Rust tests were ignored everywhere and fifty-three more ended before their assertions when a tool or a file was missing, which reads as a pass. The twelve that drive the language-server pass against rust-analyzer run in the `unit` stage: `rust-toolchain.toml` brings the component. One of them failed at its first run, on a call that the static resolver has learnt to bind. The others state what they need and fail without it, two read this repository in place of one developer's directories, and three measures or witnesses that nobody ran are gone. The report of the stage refuses a run with an ignored test.
- **The accuracy gate runs for every pull request (ADR-0066).** `bench_end_result --all`, which asks for 0.85 over the hand labels and 0.75 for each language that has some, was called a gate and no workflow ran it. The `e2e` stage runs it on the release binary that it has just built. A corpus that the server did not take no longer counts as absent: it refuses the verdict.
- **`check_security_gates` and `codebase_verify` read each table of the graph once in a call**, whatever the number of changed symbols (ADR-0062).
- **The README shows one picture shared by the three repositories.**
  `docs/diagrams/three-repositories.svg` follows one request through
  architect-os, Spec and Codebase and is drawn to be read on a phone.
  architect-os generates it; this repository holds a copy checked by its
  digest. The loop view drawn here, its copied data and the table of its
  statuses, which had gone stale, are removed.
- **The Claude review and the `@claude` bot run Claude Sonnet 5.6 instead of Opus 5.5, and the new security review runs Opus 5.6**, the same split as ai-architect-mcp-spec and architect-os. Claude Code is 2.1.358, with the effort written (`medium`, its default for these models); 2.1.354 was the first version that knows both. `claude-code-action` is pinned to a commit of its `main`, since no release tag holds that version yet. Sonnet 5.6 costs half of Opus 5.5 per token. The Claude Code 2.1.306 of the plugin installation test, which calls no model, does not change.
- The registry staleness check covers this server again: the MCP registry serves 0.16.0, so its pending entry is gone. The commit of this release put one back for its own publication, so in 0.17.0 the check excuses any difference for this server.
- `docs/install.md` describes the direct upgrade of an index from v0.15.0 to v0.16.0, which the 0.16.0 storage note did not cover.

### Fixed

- **A Claude review loses nothing when one of its sessions fails (ADR-0065).** The last job ran only when every session had succeeded, so a Blocker that one part had named was lost with the job of another. It now runs whatever became of the sessions, names what the others found, gives no verdict, and the next review is given those Blockers. The approval of an earlier attempt does not stand in for a session that was started again and failed, and a last job that is started again gives its result back for the attempt that lost it. A pull request opened by `claude[bot]` is reviewed, no review that waits is dropped for that of an older head, only a review of the head ends the wait for the last one asked for, and a pull request that takes a terminal control character out of a file is no longer refused for it.
- **No number that a caller gives stops the server (ADR-0061).** `search_codebase` with a `limit` of 0, or of a thousand billion, ended the process, 0.16.0 included: the search engine refuses the first and reserves memory for the second before it reads anything. It is now asked for as many documents as the index holds at most. A test gives each number of each tool twelve extreme values.
- `cluster_graph` refuses a later page when the graph has no clusters, or has those of another `resolution_param` than the request names. It answered with no cluster, or with those of the other. The proved table that decides where a page of `prepare_prd_input` comes from decides here too (`rattle/paging`, section `source`).
- `detect_changes` finds a file whose name ends with a colon, and credits its symbols to it.
- `prepare_prd_input`: the summary, the title and the other texts of the caller share one section of the answer, measured as JSON writes them. A long title, or a summary of quotes or control characters, could make an answer that the host refuses.
- The merge waits when GitHub answers with a part of the review threads only, and `job-retry.yml` goes on to the next run whatever the reason one could not be read.
- **A Dependabot update of the pinned actions, or of a major version, is reviewed and merges without a person (ADR-0063, #635).** GitHub gives Dependabot's runs no secret, so these pull requests never had the review that the resolver requires. The reviews now run from the files of `main`, which have their secret whoever opened the pull request, and Dependabot's are among those they read; a minor or patch update of the dependencies, which merges on its tests alone, is not read. An update of the actions changes the workflows that judge pull requests, and those wait for the owner: it no longer waits when each line that differs is the pin of the same action at a later version, and GitHub itself, asked by the resolver, names the pinned commit for the tag of that version. The rule looks at the change and not at its author. The reviewer is told what GitHub says of each pin, since it has no network.
- **A pull request merges on its own Pipeline, whatever else has its commit (ADR-0065, point 17).** Two open pull requests on one commit held each other: neither was reviewed, and the resolver refused both. So did the green run of a fork on that commit. A pull request is now known by the number that GitHub writes in its run, which is asked for each pull request that has the commit, and a review is asked for by the branch. What is wrong with one of them no longer keeps the others from their merge. The rules are proved (`rattle/tested_run`, sections `whose` and `pipeline`; `rattle/after_merge`, section `tried`).
- The jobs that test a merge can read the history of a private repository: `gh` gives git the token of that one step. In the run of a pull request, the two jobs that read the corpora check out the whole history. No checkout of a workflow keeps the token of its job any more, where every later program could read it.
- **An issue is closed for the pull request that resolves it, and for no other (ADR-0061).** The job that closes the issues of a merge closed one first and commented on it then. An attempt that was cut between the two left no comment, and the next one took any end that the same bot had made since the merge for its own: with two pull requests that name one issue, or a close by another workflow, it wrote "Closed by #N" on an issue that #N had not closed. The job now says first which pull request resolves the issue, then closes it, and knows its own comment again by that number. An issue that is closed already gets no comment, one that was opened again since the merge stays open, and an attempt after a cut one writes what is missing, once. The program left the text of the workflow for `scripts/ci_close_issues.py`, which `main` gives, and its rule is proved for any number of attempts (`rattle/after_merge`, section `closing`).
- **The last Pipeline of a pull request decides (ADR-0065, point 17).** The resolver asked for the last one that succeeded. A pull request closed and opened again has a new Pipeline on the same head: when that one failed, or still ran, the older success could merge it. A run in which GitHub names no pull request, as one that did not start, merges nothing and keeps nothing from the run that names this one.
- A name with a character that Python takes for the end of a line, such as U+2028, in a path, a branch or an artifact, no longer ends the reading of GitHub's answer: such a pull request got no review.
- **An open finding of a person holds the merge.** The resolver merged a pull request as soon as the Claude review and the checks passed, whatever a reviewer had left open. A review thread that the owner, a member or a collaborator opened and nobody resolved now holds it, and the notice says where each one is.
- **The commit that a run tested is read from calls of its own workflows only (ADR-0062, point 18).** The resolver took it from any call of `rattle-proof.yml` that GitHub keeps with the run. The Pipeline of another branch could call the proof of a commit that it chooses, and pass for a run that tested it. Every call now has to be of the commit that the run was on.
- **An update that needs no review is judged again on the merge that is made (ADR-0062, point 23).** The resolver asked once whether a Dependabot update changes dependency files alone, then read the pull request again and made the merge anew. If `main` had moved between the two, the merge could give it other files, with no review. Both merges are asked now, and the second needs the review if it is no longer such an update.
- **Two pull requests that each change the decisions no longer merge without a run that judged the two together (ADR-0062).** GitHub pins the head of a merge and not its base, so each could be proved alone and `main` get a set that nobody proved. The resolver now makes the merge itself, with git and `main` as it is then, before the review and again just before the merge. It goes on when the files that decide (`rattle/surface.json`) are those of `main` or those that the run judged. It waits when they are neither or when the two conflict, and says how to start again. The rule is proved (`rattle/merge_gate`, section `together`).
- **A pull request that was tested into another branch no longer merges into `main` on that run (ADR-0062).** GitHub starts no run when the base of a pull request is changed, so the green one of its merge into the other branch still counted. The resolver now asks git whether the base that the run tested with is in the history of `main`, for every merge, one that needs no review as well. If it is not, the merge waits and the notice says how to start a run with `main`. The rule is proved (`rattle/merge_gate`, section `together`).
- A run that merged a pull request no longer ends green with "Merge not made" when GitHub then gives the pull request another head. The merge was made and its tests were skipped without a word; the run now ends red.
- **A pull request that changes what judges pull requests is no longer merged by the resolver (ADR-0062, point 22).** GitHub runs a pull request with its own copy of the workflows and the scripts, so one that changed them was judged by what it brought, and every later one would have been. The resolver now asks git whether the merge changes one of these files (`scripts/ci_judges.py`), and whether those that judged its run were the ones of `main`. The owner merges the first by hand; the second waits for a run with `main`. When it merges, it writes the tree, the commit that was judged and the commit of `main` whose files judged it. The rule is proved (`rattle/merge_gate`, section `together`).
- **No new file of the repository answers for a module that a judge loads (ADR-0062, point 22).** Python looks for modules that it does not have, such as `msvcrt` on Linux, and a new `scripts/msvcrt.py` would have run in the job that merges. A new `hashlib.py` at the top of the repository made the program that reads `ci.json` end green without a word. `scripts/ci_start.py` starts the programs of the merge, of the reviews, of a release and of the retry, and finds the scripts that judge by their name alone, and every program written in a workflow starts with `python3 -I`.
- The job that merges is stopped after ten minutes. One that hangs held every other merge until GitHub's limit of six hours.
- **What a pull request changes is read from git, whole (ADR-0062, point 23).** GitHub lists 3000 files of a pull request at most, and the policy that merges a low-risk update without a review did not know when the list was cut. Both that policy and the choice of the systems now compare two trees with git, which has no such bound.
- `merge` and `tag` no longer compare the proved commit with the tested one in shell. `scripts/ci_admission.py` gathers what became of the jobs and the two commits, and a proved table decides (`rattle/tested_run`, section `admission`). A tag waits for the new job `admission`, which holds no key.
- `rattle/surface.json` also lists the policy that the merge reads (`ci.json`) and the workflows whose runs are the evidence of a review, with the programs that they start, so a change of one and a change of a decision are judged together.
- An approval no longer counts for a pull request whose base was changed after its review ran: the review had read another difference (ADR-0062, point 20). The rule is proved (`rattle/review_hold`, fact `same_base`).
- The job of the proof judges the commit of its run, and takes none from its caller. After a merge, whose run has the commit before it, it looks for the merge in the history of `main` alone, so a commit of another branch cannot run in the context of `main` (ADR-0062, point 21). CodeQL reported the input of before. The other jobs of the two pipelines do the same: none is told its commit by another job.
- **A pull request that is a draft, or that its title or a label holds, no longer makes the run of `main` red.** The merge waits, as for a review that has not come: the run ends green, and its notice says what starts it again (`rattle/merge_gate`, section `readiness`).
- **A read of the graph that fails is an error, never an empty answer (ADR-0061, point 6).** More than fifty places took a failed query for "nothing found": `get_impact` could answer `exact` about a graph that it had not read, and the static passes wrote fewer relations without a word.
- **`get_context` lists the files that import a symbol and the fields of its type.** Its query asked them for a qualified name, which they do not have; it failed, and the failure read as no relation.
- **A sibling graph that does not answer is named in `sibling_graphs_skipped` by every tool that takes `sibling_graphs`.** `get_impact` then answers `lower-bound`, since that graph may hold a caller. It said `exact`, and nothing at all when every graph of the list was missing.
- **Every tool that reads a graph answers about a graph that an earlier release wrote.** A column that came after that release reads as an unset value, and a table as an empty one; eleven tools failed on a graph of release 0.0.1. `verify_semantic_diff` and `verify_codebase_changes`, which compare two graphs, ask for such a graph to be indexed again, and `check_security_gates` says that its check of the imports did not run. A graph that lacks what every release wrote is damaged, and its read is still an error. A call site of such a graph, which has no mark of its resolution, counts as unresolved: `get_impact` and the brief did not see it.
- **The server keeps a constant number of prepared statements for a graph.** It kept 154 more for each symbol that it was asked about.
- An unset value in a row of `query_graph` is `null`, and `NULL` in the text of the result. It was the text `Null(String)`. An empty text stays one: "nothing was recorded" and "what was recorded is empty" are two answers.
- **The pages of a `UNION` in `query_graph` give each row once.** The bound of a page went to the last branch alone, and the engine hands the rows over in an order that changes from one run to the next. The rows now come in an order that is the same on every call, and `order_stable` says so. A second reading keeps the rows of the page alone, so a `UNION` of any size takes the memory of one page.
- The answers of the tools go out without indentation, which is how their pages are measured: a page that was measured at the limit was sent above it.
- `index_history` reads a commit that turns a link into a file. git writes it as a deletion and a creation of one path, and the second version of the file was refused with the whole batch. The error of a batch is the one that stopped it, no longer that of the rollback.
- The accuracy bench reads every page of an answer. It scored the first one as the whole, so the communities of a repository of some size counted as missing. A field that has a class for its type no longer counts as a caller of it, and a step of the preparation that fails is an error of the corpus.
- `shellcheck` reads every script of `bin/` and `scripts/` in the `regression` stage; a new script was not on its list.
- The tests that several runners share write their coverage under names that no other runner has. Two processes of the same number and the same program replaced each other's profile, and the lines of one were lost.
- A resolver that a review woke, that merged and then stopped, tests the merge commit when it is started again. It ended green and nothing tested or tagged that commit (`rattle/after_merge`, section `after`). It finds the merge that it made by the number that it writes right before it asks GitHub for it, whatever became of the branch since (section `turn`): also when GitHub gave no answer, when the process was killed meanwhile, and when the merge came after its end. It takes back the number of one that GitHub refused. An attempt whose machine was lost may have written none, and GitHub keeps no more than ten notices of a step, two for each merge that it refused: what a job merged while it ran is then this run's own when it has the head or the branch that the run came for. When it has neither and a pull request of the run is still open, the run ends red and names both, for GitHub can make late what another run had asked for. A resolver to which GitHub still gives the run that woke it, its jobs or the list of the runs as they were before its end no longer waits, green, for an end that has come: it starts again. A push during the last second before the merge no longer ends it red, nor does a pull request that is closed or made a draft in that second: they wait. One that someone else merged in that second is tested, unless a run of `main` does. So is the merge of a person whose run of `main` was cancelled or never came, which a run that a review woke took for tested. A pull request that was turned to another branch in that second keeps no other from its merge.
- Git that fails while the resolver makes a merge ends the run red, as a failed call of the API does, and a server that goes silent ends the command after a minute. The run was green, or held every other merge until GitHub's limit of six hours.
- **A merge closes every issue that the pull request names.** Above 50 linked issues the job failed and closed none.
- **An imported graph artifact is refused when its manifest names a file that its graph does not hold.** Such a manifest could present files as indexed that nobody had read. `bootstrap_skipped` gives the reason.
- **`lsp_resolve` ends when the language server stops saying something new about its loading.** Any frame, a log line included, used to extend the wait, so a server that logs could hold it without an end.
- **A language server that says it is not ready and then stands still ends as `deadline_expired`.** `lsp_resolve` reported `all_progress_ended`, which says that the loading was over.
- **`validate_prd_against_graph` fails when the files of the graph cannot be read.** It took the failure for a graph without files. In the same way a commit of `git log` without its two dates is an error of the co-change pass, and no longer left out in silence.
- **One file past what the parser reads no longer turns off the import resolution of the whole repository**, for Python and for TypeScript. The file alone is a gap.
- A relation of a symbol whose id is its qualified name was listed twice by `get_context`.
- A co-change pass that failed was reported as nothing to report; the answer now holds its error. A table of a community or of a process that cannot be read is an error too.
- **`codebase_verify` no longer blocks on a function that calls itself and has a comma in its name**, as the twin of a `#[cfg(any(unix, windows))]` has. It counted as a cycle of several nodes (ADR-0062).
- **The complexity of a function counts each branch once, in all eleven languages.** The keyword `if` is a node of its own in a syntax tree and counted as a second branch, one level deeper. `while`, `for`, `else` and `case` did as well. A function that was over `max_cyclomatic`, `max_cognitive` or `max_nesting_depth` for this reason is no longer reported (ADR-0062).

## [0.16.0] - 2026-12-22

This is a minor release. `prepare_prd_input` and `build_codebase_brief` now
resolve the declarations an Intent names before any lexical ranking, and leave
an ambiguous name out instead of guessing. The server gains
`build_codebase_brief`, `verify_codebase_changes` and `export_wiki_skeleton`,
and `--read-only-repo` refuses an `output_dir` inside the repository. The graph
store moves to LadybugDB 0.24.0: back up an existing index before first use, as
the storage note below explains.

### Storage compatibility

- Upgrade LadybugDB to 0.24.0. Back up the entire index before first use.
  A new checkpoint uses format 55, which 0.23.1 cannot read. Follow the
  [migration and restore instructions](docs/install.md#upgrading-a-development-index-from-ladybugdb-0231-to-0240).
  The upstream Windows shim now defines `NOMINMAX` itself.

### Added

- **Literal Angular–Spring HTTP contract evidence.** Codebase indexes a directly declared Angular HTTP request and the corresponding Spring controller route for GET, POST, PUT, PATCH and DELETE. A read-only graph query can correlate one declared handler, scoped by frontend and backend directories. This is not a network call or a runtime routing assertion. See [the HTTP contract guide](docs/angular-spring-http-contract.md), including the full reindex needed for old graphs.

- **The README draws where this repository sits in architect-os's loop.** `scripts/codebase_diagrams.py` (standard library) writes `docs/diagrams/codebase-in-the-loop.svg` and a README block: architect-os's six stations under their own names, one lane per repository, each link in the status of the architect-os brick it cites (`codebase-module`, next), and what main gives the loop, each capability with its code and test (`docs/diagrams/codebase-slice.json`). The view is drawn in the paper look of architect-os's diagrams, held as data in `docs/diagrams/paper-look.json`; that file, `docs/diagrams/architect-os-loop.json` and `docs/diagrams/loop-view.sha256` (the digest of the loop view's layout, which ai-architect-mcp-spec's JavaScript drawing gives too) are copied by hand, byte for byte, from ai-architect-mcp-spec, and `docs/diagrams/shared-data.sha256` records their digests; a file that differs from its record, a drawing that drifts from the pinned layout, a loop of another length than six stations, a source that is not JSON and a text that does not fit are refused by name with exit 2. Files are read as bytes, and `.gitattributes` keeps `docs/diagrams/**` and `README.md` in LF on every checkout. v0.15.0 holds none of `build_codebase_brief`, `verify_codebase_changes` or `--read-only-repo`; v0.16.0 holds the three. With no argument the script checks, and exits 1 on a stale view; `scripts/tests/test_codebase_diagrams.py` joins the `regression` command. The README's Related projects and the ROADMAP now say that neither this server nor Spec calls the other.

- **The incremental-index benchmark can check its 5× target locally (#443).** `second_call --require-5x` checks each paired first and second MCP client wait, preserves the pairs in its JSON and requires every unchanged refresh to report zero re-parsed or changed files. No hosted CI timing dependency. See the pinned ripgrep and Django measurements in `benchmarks/incremental_speed/MANIFEST.md`.

- **The `e2e` job re-measures the cost of indexing django (#448).** `scripts/check_index_cost.py` clones django 5.1.3 (commit `69bf08e3`, shallow), indexes it once with the binary the job built (`full: true`, `full_ast: false`, one MCP stdio session) and holds the README's `false` row to it: the node count exactly, wall time, peak RSS and graph size under twice the published figures, since the runner is not the table's machine. A missing or duplicated row fails. Re-run on 2026-11-23 at `8c1a9ff` (4-vCPU Linux x86_64): 219,874 nodes and 219,318 edges, as published; 44 s, 541 MiB, 114 MiB. Its unit tests join the `regression` command.
- **`incremental_speed` measures a second `analyze_codebase` on an unchanged tree (#443).** The `second_call` binary starts the server, calls `analyze_codebase` three times on the same `output_dir` over MCP's stdio, and records each call (min of 3 rounds). Linux x86_64, 4 CPUs, release: ripgrep (226 files) 14.9 s then 3.1 s, 4.76 times faster; this repository's `src/` (461 files) 22.0 s then 9.7 s, 2.28 times. Neither reaches the 5 times the issue asks: on a refresh that re-parses nothing, resolve and cluster still run over the whole graph and make 65% and 98% of the second call. `benchmarks/incremental_speed/MANIFEST.md` has the table; django is not measured.
- **`detect_changes` compares two snapshots line by line (#319).** With `base_graph_path`, a graph indexed at `base_ref`, beside `graph_path`, indexed at `head_ref`, the refs' diff is read against both graphs (`git_diff::compare_snapshots`): the added and modified files against the head graph as before, and the reversed diff (`head_ref..base_ref`) against the base graph, whose new-side lines are the base snapshot's. The response adds `base_snapshot`: the base symbols the change deletes (a deleted file, read whole) or whose lines it removes or rewrites, bounded like the head list; the two lists share one section of the response budget, half each, and a file replaced by a symlink (or the reverse) keeps its removed symbols on the base side. A function added between two others is no longer a base-side coverage gap (the reversed diff's pure removal is the head side's added lines), `base_snapshot.epistemic` is `lower-bound` when its list is cut, and the schema says that a file renamed with edits has its edited symbols reported `deleted` and `added`, since qualified names carry the path. A deleted file, which the head graph cannot hold, is no longer a head-side coverage gap in that mode, and a symbol of a file both refs hold that the other graph does not hold (same label and qualified name) is `added` on the head side and `deleted` on the base side instead of `modified`. Base-side reasons join `epistemic_reasons` prefixed `base snapshot: `; `risk_score` stays the head graph's. Without `base_graph_path` nothing changes.
- **Wiki skeleton: the `export_wiki_skeleton` tool (#196, slice 8).** The 28th MCP tool runs `wiki::export` on the graph at `graph_path` with the coverage record the index wrote beside it, and writes the canonical skeleton to `wiki_skeleton.json` in the same directory, atomically. The response names the artifact with its schema version, size and SHA-256, counts the pages by kind, and returns what the skeleton could not hold, each list bounded with its full count. A graph with no coverage record is refused (an empty coverage block would read as no gap); a graph with no community exports with a `no_community` warning. Criteria 1 and 2 are asserted on the tool's own path: the test runs the export again in a child process under a seccomp filter that kills the process on a socket, a connection, an io_uring, a program image or a new process, and two controls prove that the filter kills a TCP connect and a program spawn. The version is not raised: the published v0.15.0 binary keeps its 27 tools until the next release. `libc` becomes a Linux dev-dependency for the filter (already in the lock).
- **Wiki skeleton: the whole export (#196, slice 7).** `wiki::export(&GraphStore, &CoverageReport)` runs the community, process and god-node builders on one resolved and clustered store, attributes the `parse_incomplete` files of the coverage record and the open call sites to every page whatever its kind, and returns the validated, canonical `WikiSkeleton`. What the skeleton cannot hold is returned beside it in `ExportReport`, as each builder returns it: members and edges with no `file:line`, gaps that land on no page, and the god-node fence. The same store and record give a byte-identical `to_json`. The MCP tool that exposes the export, with its no-egress and no-model-client test, is slice 8.
- **Wiki skeleton: god-node pages (#196, slice 6).** `wiki::god_node_pages(&GraphStore)` builds one `god_node` page per clustered symbol whose degree lies strictly beyond Tukey's far-out fence, Q3 + 3·IQR, of the degrees of all clustered symbols (J. W. Tukey, *Exploratory Data Analysis*, 1977). The degree counts the distinct edges with a provenance between two clustered symbols, in or out, a self-edge once; quartiles are Hyndman and Fan's type 7 (R's and NumPy's default), computed exactly in quarter units. A page holds the symbol, every incident edge anchored at its source, and the cross-community counts of those edges; a god node with no `file:line` is returned in `unanchored_members`, an incident edge whose source has none is counted in `unanchored_edges`. The fence is returned with the pages. No constant is chosen: the fence moves with the graph, and the factor 3 is Tukey's.


### Changed

- **`cargo audit` and `cargo deny` gate the merge, in `regression` (ADR-0058).** They ran only in `supply-chain-audit.yml`, which gated nothing, while a low-risk Dependabot update of `Cargo.lock` or `Cargo.toml` merges without a review. `scripts/run-supply-chain-audit.sh` now runs them in the `regression` stage of every pull request. It uses the release binaries of cargo-audit 0.22.2 and cargo-deny 0.20.2 (Linux x86_64), held to their SHA-256 in `scripts/supply-chain-tools.json`, instead of a `cargo install` of any 0.22 or 0.20 version. Before it checks this tree, each tool must report RUSTSEC-2021-0003 in a known-vulnerable fixture tree (`scripts/tests/fixtures/supply_chain/`, `smallvec` 1.6.0); a tool that passes it, warns without failing or fails for another reason stops the run. It checks every committed `Cargo.lock`, read from Git at the top level of the repository: the root workspace and `fuzz/`, a workspace of its own that a low-risk Dependabot update could otherwise merge unaudited. On each, `cargo audit --file` blocks on vulnerabilities and lists the unmaintained, unsound and notice advisories; the old second, report-only run with `--deny warnings` printed the same list and is removed. `cargo deny --locked --all-features --workspace --config deny.toml check -D index-failure` applies the root `deny.toml` to every crate the workspace builds, the other members' included (without `--workspace` it checked 193 of the root tree's 213), as the committed lock pins them: it blocks on vulnerabilities, a notice or unmaintained advisory anywhere in the tree, an unsound direct dependency and a yanked crate. Yanks are read from a crates.io index fetched in the run, under a `CARGO_HOME` of the script's own that links the job's crates, since `regression` restores a cached index that would let a crate yanked since then through; an index entry that cannot be fetched, or a cached one that cannot be loaded, is an error rather than a warning (`-D index-failure -D index-cache-load-failure`). Checking the fuzz tree found three yanked serde crates (1.0.229, updated to 1.0.230), a harness crate with no licence (now MIT) and NCSA on `libfuzzer-sys`, accepted for that crate in `fuzz/deny.exceptions.toml`, which never applies to the shipped tree: the script stops if an exceptions file sits at the top level, where cargo-deny would read it for every tree. Dependabot now watches `/fuzz`. Since the fuzz lock resolves the root crate's dependencies and is checked as committed, a change to them must refresh it in the same pull request (`cargo update --manifest-path fuzz/Cargo.toml --workspace`, CONTRIBUTING); a Dependabot `0.x` bump of a root requirement, 8 of its 17 cargo updates since July, now needs that second commit and leaves the low-risk path. `deny.toml` now writes out these two scopes, the defaults of cargo-deny 0.20.2, so a tool upgrade cannot change them. `supply-chain-audit.yml` keeps only its daily run, which calls the same script, and its checkout no longer keeps the token. The fetch `run-codex-validators.sh` used moves to `scripts/lib/pinned-fetch.sh`, which both scripts share. A new stage test requires every `scripts/tests/test_*.py` to run in a stage. The advisory database is fetched live, so a new advisory, an unmaintained notice on a transitive crate included, turns every open pull request red until it is fixed or accepted with a reason. The audit adds about 14 seconds to `regression`, measured on the root tree before the fresh index, which added about 5 seconds on the root tree locally. The assurance case, SECURITY.md, GOVERNANCE.md, the roadmap and the best-practices answers said the audit ran daily and blocked; they now say where it blocks, and that `deny.toml` ignores no advisory.
- **Every check of `ci.yml` runs in a Pipeline stage, once (ADR-0057).** `ci.yml` is deleted. It ran the suite twice more beside the Pipeline (`cargo test` 47.7 min, `cargo llvm-cov` 43.9 min on #620) and about ten checks that gated nothing, since only `merge` and CodeQL are required; #620 merged with its README check red. Its checks now run in the stage that holds what they need. `unit` runs the suite once and tees its log, so the README test-count and coverage claims read that run; `cargo llvm-cov clean --workspace` runs first, as in `ci.yml`, so a restored cache's profraw data never counts with this run's. `regression` (`scripts/ci_regression.sh`) runs the script tests, the doc-claims gate's tests, the move proof, the skills sync, the distribution identity, the plugin bootstrap, the marketplace-pin gate's offline tests, ShellCheck and `cargo fmt --check`, and no longer compiles the dependency tree for a second `graph_accuracy` run, which `unit` already runs. `e2e` (`scripts/ci_e2e.sh`) builds the release binary once, then runs the four smokes, the index-cost check, the Codex validators, clippy on the release profile (it reuses that build's lbug) and the doctests. `environment` starts the binary it built on all three systems, the check `windows-build.yml` ran on pull requests. Fuzz and the Windows build no longer run on pull requests: fuzz keeps its daily schedule, and both run on dispatch. The Codex validators are fetched without a token, over HTTPS only, and held to a SHA-256 each, pinned in `scripts/codex-validators.json`. The README badge says 4100+ tests: 4,135 in `unit`, which runs the whole workspace, so the README and CONTRIBUTING now say `cargo test --workspace`. `scripts/tests/test_ci_stages.py` and `test_ci_environment.py` run each stage with every tool recorded, hold it to its exact list of calls, and make each call fail once. The proof-gate guard, a single `test ! -e a && test ! -e b` step in `ci.yml`, is an `if` in the stage script: inside a script under `set -e`, a failing left side of `&&` does not stop it. GOVERNANCE.md names the required checks as they are (`merge` and CodeQL), and the fuzz claims of the assurance case and the best-practices answers follow fuzz off the pull-request path.
- **A second `analyze_codebase` on an unchanged tree reuses resolve, cluster and the search index (#443).** A finished analysis now writes `graph.analysis_seal.json` beside the graph (`analyze_handlers::seal`): the server version, the `resolution_param`, the SHA-256 of `file_manifest.json`, the digest of the Cargo facts the resolve ran against, and the three phases' result blocks. The next call reads it and removes it before anything opens the graph, and reuses those results only when the refresh touched no file (changed, added, deleted or renamed), the manifest is byte for byte the one it names, and the refresh wrote the same Cargo facts with every write landed; `full: true` and `lsp: true` never reuse, and an `lsp` analysis writes no seal. `GraphStore::open_or_create`, which every writer opens the graph with, withdraws the seal first (`graph_store::seal`), so a `resolve_graph`, `cluster_graph`, `index_codebase` or `ingest_traces` in between runs the phases again; the read cache leaves it. `apply_cargo_facts` returns the facts digest when every write landed (`CargoFacts::digest`, SHA-256 of their `Debug` rendering over `BTreeMap`s and `BTreeSet`s), and `IndexResult` and `IncrementalResult` carry it as `cargo_facts_digest`. A `Cargo.toml` edit that the `language: "rust"` walk does not list touches no file but moves the facts, so it resolves again. The reused blocks carry `reused: true`. Tests in `analyze_handlers/seal_tests.rs` cover the reuse, an edit, another tool's open, another `resolution_param`, `full: true`, a `Cargo.toml` edit, a seal naming another manifest and a torn seal. The `second_call` benchmark is not re-measured here.
- **`crossover` measures mixed edits and deletions, and renames (#443).** Two modes join `benchmarks/incremental_speed`'s `crossover` sweep: `--mixed` edits every other chosen file and deletes the rest, `--rename` moves each chosen file to a new name with its content. On `src/` (460 files, Linux x86_64, 4 CPUs, min of 3), mixed changes cross over between 40% and 50% (refresh 12.5 s against 13.8 s at 40%, 14.6 s against 12.9 s at 50%), as edits alone do; renames cross over between 50% and 75% (15.9 s against 19.4 s at 50%, 22.8 s against 19.6 s at 75%). On `src/`, the 40% bound of `analyze_codebase` therefore refreshes no measured row the refresh lost, and is unchanged. That holds for this tree only: in the `src/parser/` edit sweep (125 files) the bound refreshes the 30% and 40% rows, which the refresh lost (4947 ms against 4319 ms, 4617 ms against 4163 ms; review of #580). The `--delete` paragraph of `MANIFEST.md` now says the bound refreshes, not declines, every deletion the refresh won up to 40%, and names the 50% row it gives up (review of #578).
- **The 40% refresh bound counts deleted files in the tree as well as in the change (#443, review of #552).** `index_incremental_bounded` counted a deleted file among the files to re-parse or purge but took the share of the current files only, so deleting 29 of 100 files read as 29 of 71 (41%) and `analyze_codebase` rebuilt a graph the refresh only had to purge. The share is now of the current files plus the deleted ones (`Refresh::Declined::files`). Measured with the new `crossover --delete` sweep on `src/` (460 files, Linux x86_64, 4 CPUs, min of 3): deleting files, the refresh wins up to 50% (7.5 s against 9.3 s) and loses at 75% (8.8 s against 4.8 s); at 30% the old denominator rebuilt in 13.6 s what the refresh does in 6.2 s. Edits alone are counted as before. Mixed edits and deletions, and renames, are measured in the later `crossover` entry above.
- **`trace_processes` no longer holds every process row until the final write (#443, review of #561).** `ProcessBatch` held every `ParticipatesIn` row until the final write, so the peak grew as entries times symbols reached: O(N²) whenever N entries each reach O(N) symbols, for example N public functions that all reach one hub. After each process, `ProcessBatch::flush_full_chunks` writes the full `BULK_BATCH_SIZE` chunks of every edge table, after the pending `Process` nodes they MATCH, and keeps the remainder. Right after each flush fewer than 500 rows stay pending per table; the peak adds the rows of the process being traced, pushed before its flush. The edge tables cost the same bulk calls as one final write; the `Process` table costs one more call per early flush. The trigger counts per table: when every process adds 500 edges or more to one table, every process flushes, and `Process` costs up to one call per entry. Each early flush writes at least one full edge chunk or one full chunk of nodes, so the `Process` calls stay at most the edge chunks written early, plus N/500 rounded down, plus the final call (review of #563, review of #565). The rows written are the same: a new test traces twenty processes across the 500-row boundary, with a `ParticipatesIn_Method_Process` row, and another checks the bound with 60 processes of 60 participants. Two more pin the triggers (review of #563): an edge table that lands exactly on 500 rows must be written, and `Process` nodes with no edge must be written once they fill a chunk; the first also checks, after every process, that only the `Process` nodes added since the last flush stay pending (review of #567), and, after the final write, that the store holds every `Process` node by id and every `EntryPointOf` and `ParticipatesIn` row once, by its source and its `Process` (reviews of #568 and #569). A third trigger test sends `EntryPointOf` rows through an early flush that only the edge trigger fires: an earlier `ParticipatesIn` flush writes the pending nodes but keeps three entry edges, so at the 500th process the `EntryPointOf` table holds 500 rows while the nodes hold 497 (review of #569, review of #570, review of #571). That test and the bound test now check each row once, by its source and its `Process`, after flushes that leave a remainder, where a total per table would miss a write that duplicates one row and drops another (review of #570); the entry test also checks every `Process` node by id (review of #571). The bound test counts the flushes that wrote at least one full `ParticipatesIn` chunk and still left a non-empty remainder, and requires at least one (review of #574); the entry test bounds its remainder at compile time, and checks it through the pending rows after every process from process `EXTRA` on, the one that adds the participants; the same bound makes that remainder exactly `EXTRA` rows, which the expected pending `ParticipatesIn` count relies on, and puts process `EXTRA` before process `BULK_BATCH_SIZE`, which the expected pending node counts rely on, and without which the two mutants that process kills (a trigger without `EntryPointOf`, `>` for `>=`) would pass, since its `BULK_BATCH_SIZE` pending nodes would fire the node trigger (review of #571, review of #572, review of #573, review of #574, review of #575, review of #576).
- **`trace_processes` writes every process in one bulk call per table (#443).** Clustering traced each entry point and wrote it at once: one `CREATE` of its `Process` node, one `MATCH ... CREATE` of its `EntryPointOf` edge and one bulk call per `ParticipatesIn` table, so a graph with 533 entry points (ripgrep, 102 `.rs` files) paid about 1,600 statements. The processes are now traced in memory and written by `clustering::process::process_persist::ProcessBatch`: the `Process` nodes in one bulk insert, then the `EntryPointOf` and `ParticipatesIn` edges in one bulk insert per table. The rows are the same: on ripgrep the `Process` nodes, both `EntryPointOf` tables and both `ParticipatesIn` tables (533, 533, 0, 1,849 and 7,933 rows) have equal checksums before and after. Measured on ripgrep (release build, Linux x86_64, 4 CPUs, one run each): the second `analyze_codebase` on an unchanged tree fell from 5.9 s to 4.1 s (`total_elapsed_ms` 5,941 to 4,073), and the first call from 22.5 s to 20.1 s.
- **A resolve reopens the static call sites with one scan per call table (#443).** Before each pass, `resolver::retract::Retraction::begin` reopens the statically resolved sites that no other writer resolves; `reopen_sites_without_row` read the other writers' rows with one `IN [...]` query per 500 sites and per `Calls_CallSite_*` table (four), 1,289 ms for 4,623 sites on ripgrep (102 `.rs` files), 1.3 s of a 7.6 s second `analyze_codebase` on an unchanged tree. It now reads, once per table, the rows whose method is not a static tier and keeps in memory only the ids that are also among the candidate sites, the ones it then leaves resolved, so the set it keeps is bounded by the number of candidates. The rows a scan returns include the `lsp-definition` rows the graph still holds (an earlier pass's rows stay after the language server stops, except those to a twin compiled out for its caller, which `resolve_graph` deletes first with `cfg_verdict::reset_compiled_out_lsp_rows`), but no `macro-expansion` row, since `resolve_graph` deletes those before the retraction begins; they are all loaded before the filter, so the scan's peak memory still grows with them. The sites reopened are the same; measured on the prepared patch (issue #443, 2026-11-16): the step 36 ms, the second-call resolve 1.55 s, equal to the first pass.
- **`analyze_codebase` rebuilds when more than 40% of the tree changed (#443).** The refresh re-parses or purges each changed, added, deleted or renamed file and the resolver then decides again what they touched; past a share of the tree that costs more than a rebuild. `indexer::index_incremental_bounded` classifies the tree and declines, before it touches a file's rows, the manifest or the coverage sidecar, when the files to re-parse or purge exceed `MAX_TOUCHED_PCT` (40) percent of the current files; analyze then logs the counts and rebuilds (`index.mode='full'`). The share is measured, not chosen: the new `crossover` binary of `benchmarks/incremental_speed` times both paths (index plus resolve) for a growing share of edited files. On this repository's `src/` (456 files, Linux x86_64, 4 CPUs) the refresh still wins at 40% (18.2 s against 19.4 s) and loses at 50% (23.0 s against 17.8 s); the crossover falls to 20–30% on 125 files and 5–10% on 24. The bound is exclusive: on `src/` the rule refreshes up to 182 files and rebuilds from 183, the 40% row itself, where the refresh measured 1.2 s faster; no row past it did. `index_codebase` keeps its unbounded refresh.
- **A refresh scans the resolved call sites once instead of once per caller (#443, Claude review of #527).** Before a purge, `indexer::incremental::stale_sites::sites_typed_into` ran one `starts_with` scan of the `CallSite` table for each caller that holds a `Uses_*` row into a purged symbol; it now reads the resolved sites once and keeps, in memory, those whose caller (read from the site id by `resolver::extract_caller_from_callsite_id`, as the resolver's own check reads it) holds such a row to a symbol named like the callee. On each resolve, `resolver::retract::type_resolved_sites` read every `Calls_CallSite_*` id of the graph; it now filters the candidate sites in memory first and checks only those for a per-site row, 500 ids per `IN [...]` query. For a site id `<caller>::call@<line>:<col>` the sites reopened are the same.
- **lbug 0.22.3 (#545).** The Rust wrapper moves from 0.21.2 to 0.22.3 and `.cargo/config.toml` `LBUG_VERSION` with it, so the prebuilt native archive matches `Cargo.lock` (`scripts/check_distribution_identity.py`). lbug 0.22 refuses `IMPORT DATABASE`, `ATTACH` and `DETACH` on the read-only query path (`read_only_query_required`), which the sentinel test `engine_classifies_every_filesystem_statement_as_read_only` reported (Pipeline run 43705435039, job `unit`): the test now asserts these three refusals, measured one by one on 0.22.3, and keeps asserting that `COPY .. TO`, `EXPORT DATABASE` and `USE` are not refused on read-only grounds. The lexical entries of `query_graph` are all kept.
- `/review-pr` (`.claude/commands/review-pr.md`) is Cortex's current file, byte for byte (Cortex ADR-1135, Cortex pull request 1000). Two of its five reviewers, `code-quality-reviewer` and `documentation-accuracy-reviewer`, are also told to try to refute the pull request: every statement it adds against its primary source; for every rule it adds, a case that follows the rule and still fails, or a harmless case the rule forbids; for every change to a workflow, a CI script or a file CI reads, which commit's workflow runs each job before and after the merge, and whether the tree the pull request leaves passes every step that will run on it. Cortex measured the brief on its evaluation set (`docs/review-eval/` there), three draws per case: on the case with one known defect it was named in 2 draws against 0; on the case with seven known defects, 2, 2 and 3 were named against 0, 0 and 0, and the criterion, three more on the medians, is not met; no Blocker on the control. The review of a pull request runs the `/review-pr` of the main branch, so the pull request that brings this file is reviewed with the one it replaces.
- `ci.json` lists `docs_paths`: `docs/` and `CHANGELOG.md`. A pull request whose every changed path lies under them runs `environment` and `install` on `ubuntu-latest` alone before its merge (Cortex ADR-1133); the Pipeline after merge still runs the three systems. The `install` command copies the whole checkout, those paths included, and nothing opens them afterwards: neither `scripts/ci_environment.sh` nor `scripts/smoke_claude_plugin.py` reads them. The two test files of the selection, Cortex's, join the `regression` command.
- **`analyze_codebase` refreshes an edited graph instead of rebuilding it (#443).** It reused the previous graph only when no file had changed, because the resolver kept rows an earlier pass wrote; since #496 and #513 every pass retracts the call, import, use, implements and extends rows it no longer decides. On the same `output_dir`, with the same server version, root and settings and no language-server rows, an edited tree now takes the incremental path: the changed, added and renamed files are re-parsed and the deleted ones purged, then resolve, cluster and the search index run over the whole graph (`index.mode: "incremental"`). An incremental `index_codebase` pass that applies a change no longer drops the manifest's scope either. A manifest that records an unreadable file still rebuilds in full, so the file is retried. `indexer::tree_changed_since`, whose only caller was that guard, is removed. Tests compare the refreshed graph with a fresh analysis of the same tree, every node, every relationship row and the resolution flag of every call site and import, after an edit, an add, a delete, a rename, a same-size edit, an added ambiguous candidate, an `index_codebase` pass in between and an edit of a Python import target.
- `pipeline.yml` and `pipeline-post-merge.yml` are byte for byte Cortex's (commit `5ea8b83`). They bring the selection of Cortex ADR-1133: a pull request whose every changed path lies under an optional `docs_paths` of `ci.json` runs `environment` and `install` on Linux alone, the resolver accepts that matrix only when it finds the pull request documentation-only itself, and the Pipeline after merge still runs the three systems. The test of the README platform table reads the `install` runners from the selection instead of an inline matrix.
- CI contract, rules 8 and 9 (Cortex ADR-1132, ADR-1134): the `unit` and `regression` commands of `ci.json` are run before a pull request is opened or pushed to, and their counts go in its body; a pull request that changes the `ci.json` validator leaves a tree the earlier validator still passes. The pull request template asks for the risk of the change and the way to undo it.
- `docs/agent-guidance.md` gains the section "Issues: no issue waits for the owner" (#526), and `CLAUDE.md` points to it. An agent decides a question an issue asks from the repository's written decisions, the issue's own text and the standards, writes the decision and its reason in the issue, and delivers; it holds an issue only for the irreversible, an access it does not have, a named open dependency or its attempt cap, and never pushes a tag, creates a release, raises the version or dispatches a workflow by hand. Measured on 12 November 2026 across the four repositories with an hourly routine: 56 of 62 open issues were held, 45 of them on a question to the owner, who does not answer questions on issues. The section is the one of cdeust/Cortex's issue 1009, word for word.
- The section "Issues: no issue waits for the owner" of `docs/agent-guidance.md` is Cortex's as it stands after its ADR-1137 and the corrections of 13 November 2026 (Cortex pull requests 1018 and 1020). An agent takes a decision from the text of an issue only when the owner opened the issue, and from a comment that carries `<!-- ci-autopilot decision -->` only when the owner's account wrote it; a question counts when a comment of the owner's account asked it; an issue that asks only for a tag, a release, a version bump or a workflow dispatch is held as an access the agent does not have; a pull request for an issue someone else opened carries `Refs`, not `Closes`. These answer two notes of the review of pull request 531.
- `CLAUDE.md` states in its non-negotiables that every commit is signed off (`git commit -s`). `CONTRIBUTING.md` and `GOVERNANCE.md` already said so; the agents read `CLAUDE.md` first, and pull requests 524 and 529 each stopped on a pushed commit without a readable `Signed-off-by`.
- **Every built binary is started before it is published (#449).** `release.yml` built the Windows and Linux aarch64 binaries and never started them, and `windows-build.yml` stopped at a directory listing. Each leg of `release.yml` now runs `scripts/smoke_binary.py` on its own artifact, on the runner that built it, before the packaging: `initialize`, `tools/list` held to the exact catalog of the tree, and `health_check`; a binary that does not start, announces another version or lacks a tool is not published. `windows-build.yml` does the same on every pull request, and the `cargo build --release` job of `ci.yml` on Linux. `cargo build` takes `--locked` in `ci.yml`, `release.yml` and `windows-build.yml`; `cargo test`, `cargo clippy` and the `cargo llvm-cov` run that compiles take it in `ci.yml`, the one workflow that runs them. `scripts/smoke_binary.py` ends with what the binary printed, not with a traceback, when an answer is missing or lacks a field. The supported-platforms table says that Linux aarch64 is started by `release.yml`; the pipeline's `install` job still does not run on that platform.

### Fixed

- **An Intent that names its targets gets those declarations, and no homonym (#646, #14).** Feature mode kept the first tokens of the text and ranked them by lexical score, so a long Intent lost the paths and identifiers it named, and words such as `ready` or `checkout` matched unrelated declarations. The whole text is now scanned, each identifier is bound to the path of its clause, and the graph must hold one declaration of that name in that file. A cited TypeScript call can identify the constant whose initializer makes it; the parser now records those nested calls. Two candidates leave the name unmatched. See [the reference rules](docs/verification/intent-references.md).

- **Supply-chain audit accepts a relative Cargo home and literal tracked lock paths (#633).**
  The registry links resolve from the start directory. NUL-delimited Git output preserves
  names with spaces or non-ASCII characters, while a Git error or missing root lock still stops the audit.

- **TypeScript resolves lexical identifiers, not escape spelling (#624).** A constructor or receiver spelled with a Unicode escape uses the same binding as its literal spelling. An escaped parameter or a reassignment therefore withholds an imported receiver proof just like a literal name. Distinct Unicode names stay distinct; a binding without a decodable identity does not earn a proof. A parameter initializer reads its default expression without binding that expression's name. An escaped import name can still select a separately proved plain export. A quoted instance constructor returning a value rules out the original receiver, unlike a static or computed method. The graph keeps the source spelling of a proven inherited method’s owner. This proof does not cover a receiver itself written with an escape at the call site. The graph source-fact form advances once: refresh and artifact bootstrap rebuild older snapshots, and the standalone MCP `resolve_graph` asks for a full index instead of resolving outdated facts. Reindex on rollback too; neither direction mixes the two forms.

- **TypeScript proves the evaluated module slice before binding an imported receiver (#623).** The parser records exact sibling imports of modules with inert local initialization, using the existing parse tree. The resolver closes this witness once per pass: an unknown effect, unresolved dependency, ambiguous file or cycle leaves the call open; an unrelated module does not. It does not infer a replacement target. A warm edit of only the initializer retracts the former method edge and restoring the initializer earns it again. Rebuild each retained older graph once for the module facts; older archives require a full reindex at both exact HEAD and stale bootstrap, and a rollback also requires reindexing. If the sibling file exists but its evaluated closure is unproved, the call stays open with scope detail `ts_module_evaluation_unproved`. The pass checks a `tsconfig.json` candidate once per reached directory, reusing its answer for further imports.

- **TypeScript can resolve a named constructor import from a proven sibling module (#444).** A relative value import such as `from './worker'` can reach the original named export through its alias when the sibling `.ts` file declares the exact ordinary instance method. A pruned candidate directory leaves the call open without suppressing unrelated imports. This slice does not handle TypeScript project configurations, competing modules, reexports, JavaScript imports, or inherited imported methods; rebuild older graphs for the new evidence.

- **TypeScript and JavaScript find an inherited method in a plain same-file class chain (#444).** For a local receiver initialized with a proven constructor, the nearest base's ordinary method is used when the receiver class has no declaration of that member. The entire ancestry must be plain, even above the declaring method: fields, accessors and explicit constructors decline the added proof, as do imported bases and source-visible prototype access, including destructuring, unknown computed keys and direct Reflect.get.

- **Java calls distinguish a proven static owner from another class's homonymous method (#444).** The first cross-file slice covers a direct return of a zero-argument static method on an unshadowed type from the same package and source directory. The graph needs complete Java extraction, one owner and one declaration; an incomplete graph or an ambiguous proof does not earn an edge. Existing indexes remain readable and use a full rebuild before admitting the new evidence.

- **Python can resolve a constructor explicitly imported from a sibling module in an indexed regular package with inert initialization (#444).** An ordinary direct instance method can bind through `from .module import Class`, including an alias. The caller package and every package ancestor represented in the snapshot must have a verified inert initializer (comments, blank source, or one plain docstring); the index root may itself be that package. An absolute import is not source proof: built-in, frozen and earlier search-path modules can win over an indexed file of the same name. An incomplete index, shadowed binding, visible writes to the original export or caller import context, module/package collision (including pruned, unreadable, symlinked, or oversized competing package paths and recognized local bytecode/native names), or unproven target does not select a same-named method instead. A changed import-coverage witness invalidates warm analysis reuse even when no source file changed. Existing graphs can be read; rebuild them to obtain the new evidence.

- **Objective-C resolves ordinary `self` sends through explicit classes in the same file (#444).** Unary and keyword selectors bind to a unique definition with the same class/instance dispatch, in the caller’s class or along an unambiguous local superclass chain. A reassigned `self`, an unproven override or an ambiguous class does not fall back to a selector-only guess.

- **Python recognizes a single initialized field on a proven same-file receiver (#444).** A trivial no-base wrapper with one direct constructor assignment can resolve an ordinary method on that field's class. A second field write or a conditional initializer leaves the call unresolved.

- **JavaScript and TypeScript resolve a parenthesized constructor initializer (#444).** `const x = (new T()); x.m()` now takes the same local receiver check as the bare initializer. Conditional expressions and shadowed constructor names still supply no binding.

- **An unchanged refresh rebuilds a missing or changed search index (#443).** The existing analysis seal also checks the search files by content, once per successful reuse, without hashing the database. The server timer includes graph totals and the final seal. The `second_call` benchmark ranks rounds and calculates speedup by the client's wait, and does not charge a reused search index its previous build time.

- **TypeScript resolves a same-file readonly field initialized by a direct constructor (#444).** A plain wrapper and an ordinary direct method give an exact target; a mutable field, an explicit write or an explicit wrapper constructor does not earn this additional proof.

- **A replaced TypeScript or JavaScript instance method no longer points to its original class (#444).** An explicit write to the called member also counts through a parenthesized or type-only receiver wrapper. Unicode escapes in the receiver do not change its identity. A dynamic or escaped member key is treated as unknown, so it prevents the constructor-derived hint; a different known member does not.

- On orderly stdio shutdown, the server closes its cached graph handles before the native engine tears down thread-local state. The normal checkpoint still runs; EOF and a failed stdin read both release the session cache.

- LadybugDB 0.23.1: the graph store propagates a row conversion error without returning a partial result. A successful count query that returns a missing or invalid count now fails at the graph-store boundary. Existing skips on query failure (including absent tables) and the PRD summary's zero fallback are unchanged. The graph cache closes an unborrowed stale handle before reopening the same database. It refuses to refresh a borrowed stale handle or to evict a borrowed handle when all cache slots are in use. The distribution gate checks that the native engine pin matches both the server and fuzz lockfiles. Both locks move to rust_decimal 1.43 (no rkyv 0.7), serde_json 1.0.157 and non-yanked transitives. Windows x86-64 MSVC builds of 0.23.1 required an explicit `NOMINMAX` definition pending [the upstream shim fix](https://github.com/LadybugDB/ladybug-rust/pull/64). **Before opening an existing graph with this version, see the [cold backup and rollback note](docs/install.md#upgrading-an-existing-ladybugdb-graph-from-0223-to-0231).**

- **A Python method call on a local built from a class of the file binds to the base that defines the method (#444).** `c = Child(); c.run(3)` with `class Child(Base)` and `run` defined on `Base` only stayed unresolved as soon as another class owned `run`: `parser::spec::py_receiver` emitted a hint only when the constructed class's own body bound the method. The hint now follows the base chain the file declares: when the class does not bind `m` and exactly one class among its bases and their bases binds it, exactly once, the hint names that class and the resolver binds its `m`. Two ancestors binding `m` decline (the MRO order would decide), as do every refusal that already applied to the chain (decorator, class keyword, `__new__`/`__getattribute__`, a base the file cannot see, a written attribute `m` or `__class__`). An inherited method also declines when a class of the chain declares `__slots__`, which could shadow it, and a private name (`__m`, mangled by the class the call is written in) declines whether own or inherited, and every class of the chain must be a statement of the module written after its bases (a later or nested class of a base's name is not that base). Only a bare method declaration directly in the class body identifies an owner: conditional or decorated definitions decline, method locals, parameters and members of a nested class do not hide an inherited method, and a class assignment is not a method. The chain walk keeps its visited classes in a set and its answers per class and method, so a long chain is walked once, not once per call (Codex and Claude reviews of #585). A diamond that reaches the same class twice no longer declines.
- **Python method defaults can shadow a class method (#444).** Assignment expressions in method or lambda defaults, eagerly evaluated return annotations (Python 3.13), and nested-class bases can bind in the enclosing class. The constructed-receiver proof now refuses those uncertain owners without mistaking parameter names or method locals for class members.
- **`crossover --rename` has regression tests for its two fixes (#443, Codex review of #581).** Three unit tests of the bench binary: a rename onto a file the corpus already holds is refused and leaves both files intact; a plain rename moves the file in its directory with its content; on Linux, a non-UTF-8 stem is renamed. On the code before #581 the first and third fail (the destination is replaced; `to_str().unwrap()` panics).
- **`crossover --rename` refuses a destination the corpus already holds, and every sweep records the partition the refresh classified (#443, review of #580).** `std::fs::rename` replaced a file already named `<stem>_crossover_renamed.<ext>`, so that row also measured a deletion, and a non-UTF-8 stem panicked; the destination is now checked absent and the name built as an `OsString`. Each row now carries `changed`, `added`, `deleted`, `renamed` and `unchanged` as `index_incremental` reported them. Re-run on `src/` (Linux x86_64, 4 CPUs, min of 3): every rename is paired (`renamed` equals the files moved, no addition or deletion), and the partition covers 461 files, not the 460 `.rs` files the sweep picks from, so the 40% rows (184 files) refresh by less than one file instead of sitting on the bound. The crossovers are unchanged: mixed between 40% and 50% (15.8 s against 16.0 s at 40%), renames between 50% and 75%. `MANIFEST.md` says the bound's verdict is computed from its rule over the observed partition, not timed. `CONTRIBUTING.md` counts 28 tools, as the README does (review of #578).
- **A moved Cargo map no longer rebuilds the graph after the refresh has run (#443, Claude review of #523).** An incremental pass dropped the manifest's scope whenever its Cargo map differed from the previous pass's (`FileManifest::cargo_facts`), and the keys of that map are per file, so in a Cargo repository every added, deleted or renamed `.rs` file, and every `Cargo.toml` edit, made `analyze_codebase` throw away the pass it had just run and index every file again, slower than before #523. The guard dates from #478, when `resolve_graph` kept the rows an earlier map accepted; it no longer holds: the parse reads nothing of the map, each pass computes it again over the whole tree and writes it to every file and twin (`apply_cargo_facts`), the Cargo-derived coverage gaps are never carried forward, and the resolver resets the rows that follow the map (issues #353 and #358) and retracts the rest (#496, #513). The digest, its manifest field and `IndexResult::cargo_facts_digest` are removed; a manifest that still carries the field loads, the field ignored. Tests compare the refreshed graph with a fresh analysis, every node and row, the Cargo columns of every file, the `cfg_active` of every twin, the crate evidence and the coverage receipt, after a crate rename, a default-feature edit, an added module and integration test, a renamed and a deleted test, and an `index_codebase` pass in between. The README no longer lists the IaC references among what rebuilds: they are drawn again since #543.
- **A row a refreshed graph decides again carries the provenance a fresh analysis writes (#443, Claude review of #523).** A row an earlier pass wrote and the next pass decided again was not rewritten (`EdgeBuffer::add` answered `AlreadyPersisted`), so it kept the `confidence` and `resolution_method` of the pass that wrote it: after a second `beta` was added in another file, a call to the `beta` of the caller's own file still resolved to it, now as `same-file-unique` (0.85), and the refreshed rows kept `unique-match` (0.95), which a fresh analysis does not write. The buffer now keeps the first decision of the pass for each row it meets again, and after the flush each row the retraction owns whose confidence or method differs takes that decision (`resolver::redecide`); rows of other writers are not touched, and `observed_count` stays. `EdgeBuffer` moves to `resolver/edge_buffer.rs`.
- **An IaC reference that may move is drawn again instead of rebuilding the graph (#443).** Since #527, any add, delete or rename in a graph holding one IaC node (a single Dockerfile was enough), and any edit of an IaC candidate, made `analyze_codebase` throw away the incremental pass it had just run and rebuild every file. The pass now draws the whole IaC layer again in that case (`incremental::cross_links::redraw_iac`): every `IacResource`, `IacModule` and `IacImage` node goes with its edges, and the IaC pass runs over the current tree as a full index runs it, after the inbound edges are re-linked so none survives into a replaced node. Its cost is one read per IaC candidate instead of a re-parse of every file. The manifest keeps its scope, so the call stays incremental; a redraw that fails fails the pass, and both callers rebuild. An artifact bootstrap that gives up, its import refused or its fill failed, now removes the graph and the manifest it unpacked, and `index_codebase` then indexes in full: it used to refresh that graph incrementally from the bundled manifest, so a fill that failed in the middle of the redraw left a half-drawn IaC layer that the next pass read as clean (review of #543). Tests compare the refreshed graph with a fresh analysis after a ConfigMap's `metadata.name` changes, after a ConfigMap an unchanged Deployment names is added, and after the base Kustomization an unchanged overlay names is deleted.
- **A C++ receiver's declared type is looked up in the scopes of the caller, not by path suffix (#412, point 3).** `etl::left_n` seen as `string_pad_direction::left_n` was point 1; point 3 was the reverse error: a receiver declared `Box` bound the one class of that name wherever it was, and kept the site open when two namespaces held one. A type written without a qualifier is now looked up as C++ looks it up (ISO/IEC 14882:2017 §6.4.1): the innermost scope enclosing the caller that holds a class of exactly that name — its own class, the bases of it (a member type it inherits), then each enclosing namespace, then the global scope — and that class only, a namesake deeper in another namespace excluded. The path-suffix reading of `main` answers wherever the graph cannot conclude, each case with a test: no scope of the caller holds a class of that name; two bases of the caller's class hold one, or a base names classes of several namespaces; a scope walked declares an alias of that name; a member class of the caller's class is declared after the call in the same file, since a parameter's type is read where the parameter is written; the class found holds no candidate of the call, which a base the graph does not hold, an anonymous namespace or an alias can cause; and a name an alias (`using`, `typedef`) introduces, whose translation-unit visibility (#438) the lookup does not model. The lookup is also left where a declaration the graph holds no node for can re-point the name: a `using` the caller sees, written in a scope at or inside the one that holds the class (read from the `Import` nodes of the sources, declarations and directives, a directive's namespace read relative to its scope), and a using-declaration, an alias, a `typedef` or a local class the caller's own body writes before the receiver, which the parser now reports as the new `receiver_hint_via` `cpp-declared-local-name`. A parameter's type is read where the parameter is written, so the declarations of the body are none of its scopes; a statement the parser cannot read between the declaration and the call keeps the suffix reading too. Point 3 was the last point of #412 left open.

- **The plugin launcher no longer reports a current GitHub CLI as too old.** `bin/ensure-binary.sh` checked for `--source-ref` with `gh attestation verify --help | grep -q` under `pipefail`: when `grep` left at its first match while `gh` was still writing, `gh` died of SIGPIPE and the launcher stopped on "GitHub CLI lacks 'gh attestation verify --source-ref'". It now reads the whole help text, then looks for the flag. Seen in the Pipeline after merge of #525 (run 43277987083, `install (macos-latest)`); measured with `gh` 2.89.0 on Linux: 22 of 1900 runs fail.
- **A refreshed graph could differ from a fresh analysis in three cases (Codex review of #523, #443).** (1) A call site the static pass resolves without a per-site `Calls_*` row (a Go conversion `Count(1)`, a call that names an Enum, a Trait or a type alias) kept `is_resolved = true` after the type it named was renamed, or after an added namesake made it ambiguous: such a site leaves a `Uses_*` row from its caller to the type, so a site with no per-site row whose caller holds one to a symbol of the callee's name is now reopened before the purge of that symbol (`incremental::stale_sites`) and before each resolve (`resolver::retract`, skipped when the graph holds language-server rows), and the resolver decides it again. (2) An added, deleted or renamed file did not move the light links (JS imports, Markdown and shell references) of an unchanged source, which resolve against the set of files: the refresh now draws them again for every unchanged source. (3) An IaC reference of an unchanged file (a Deployment's `configMapRef` after the ConfigMap's `metadata.name` changed) was kept: a pass that may move one stopped vouching for the graph, so `analyze_codebase` rebuilt in full, until the redraw of the IaC layer above replaced that rebuild. Each case has a test that compares the refreshed graph with a fresh analysis and fails without the fix.

- **The indexing-cost check reports peak RSS in MiB on macOS (#448).** Darwin reports bytes; treating them as Linux KiB inflated the result by 1,024 and failed the local regression test. The Linux gate and README ceilings are unchanged.

## [0.15.0] - 2026-11-11

This is a minor release. One default changes: the full-AST layer (`AstNode`
rows and `FileContent`) is no longer persisted unless `index_codebase` or
`analyze_codebase` is called with `"full_ast": true`. The server gains a 27th
tool, `check_doc_claims`, the plugin ships `SessionStart` and `SubagentStart`
hooks that name the graph tools, and the library gains the versioned wiki
skeleton artifact. Several answers now state what they could not see: the
coverage report counts the files no parser handles (`no_extraction`), an empty
`search_codebase` answer names them, `check_security_gates` reports an
unresolved changed symbol as a `warning` instead of an `info` and says which
languages its unsafe-symbol check did not cover, `validate_prd_against_graph`
warns on a token that matches no symbol, `get_impact` lists the call sites it
could not resolve, and every open call site records why. An incremental
refresh retracts the call, import, use, implements and extends rows a pass no
longer decides, and `analyze_codebase` reuses an unchanged graph. A graph
written by an earlier version needs one full reindex before an incremental
refresh, a bootstrap fill or an artifact import: the tools refuse otherwise
with "full reindex required" (the #400 entry below). On Linux, the source
build of the plugin launcher now needs `cmake`, `pkg-config` and `libzstd-dev`.

### Changed

- **The `install` job states what it proves on a version with no release yet.** `scripts/smoke_claude_plugin.py --installed` fetched the tool catalog and the assets of `v<plugin.json version>`, so on a release pull request it failed with `release catalog unavailable for v<version>: HTTP Error 404`; `merge` and `tag` both require `install`, so a version bump could neither merge nor be tagged. The script now reads the repository's latest release first, from the redirect of the github.com page `releases/latest` (one request, redirect not followed; no REST call and no token, so the anonymous REST quota shared by hosted runners cannot fail the job). A version at or below the latest release: nothing changes, the launcher must install the attested asset and answer that tag's exact catalog and `health_check`, and a version that was skipped or lowered fails there. A version above it (a draft, a prerelease and a bare tag are never the latest release): the launcher, run as the plugin runs it, must exit 1 with the single line `FATAL: release asset unavailable: …/v<version>/…` after curl's 404, with nothing on stdout, no source build and no binary under `target/release`; the job prints `INSTALL: v<version> is not released yet; …`, which says that the catalog is the `e2e` job's on that commit and the download path `release.yml`'s `publish_verified_release`. Any answer other than a `302` to `…/releases/tag/v<X.Y.Z>` fails. Tests: `scripts/tests/test_install_release_state.py`, in the `regression` command of `ci.json`. `docs/agent-guidance.md`, CONTRIBUTING ("What `install` proves before and after a release") and the README's platform section state the contract.
- **The `install` job reads the missing release asset from curl's message, not from its exit code.** On the macos runner curl reports the 404 as `curl: (56) The requested URL returned error: 404`, where the ubuntu and windows runners print `(22)`; the check accepted only `(22)`, so the first release pull request to take the unreleased path failed on macos alone (measured 2026-11-11, run 43092287724). The check now requires the whole message `The requested URL returned error: 404` under any exit code, and no longer accepts a `404` that merely appears elsewhere on a curl line.
- The resolver reads the file names of the low-risk Dependabot tier from the new required `ci.json` key `low_risk_files` (`Cargo.lock`, `Cargo.toml`) on the default branch, and fails when the key is missing; the names are no longer written in `pipeline-post-merge.yml`. The `ci.json` validator of the `contract` job in `pipeline.yml` and `pipeline-post-merge.yml` accepts the key and reports its absence. A file is still matched by its name in any directory, and a path under `.github/` is never low risk (Cortex ADR-1131, amends Cortex ADR-1126).
- The release tag goes on the tested commit, fetched by SHA into a bare repository, as in Cortex: the `tag` job of `pipeline.yml` and `pipeline-post-merge.yml` no longer checks out `main` with the deploy key and no longer compares the tested commit with main's tip. `scripts/tests/test_no_main_comparison.py` (Cortex's guard) runs in the `contract` job of both workflows and fails when a comparison with main returns to `scripts/` or `.github/workflows/`; `scripts/tests/test_no_main_comparison_guard.py` proves it detects each marker and runs in the `regression` command of `ci.json`. The header of `pipeline.yml` no longer carries a hash.
- `claude-review.yml`, `scripts/ci_review_budget.py` and its test are byte for byte Cortex's (commit `637f6aa`). The workflow gains a step that authorizes the pinned action's fetch on a private repository only, the prompt asks for every review `/review-pr` lists, and the budget script refuses a `GITHUB_OUTPUT` outside `RUNNER_TEMP`. The pinned review action follows Cortex's pin, v1.0.263.
- A merge that waits no longer fails `Pipeline after merge` (Cortex ADR-1128). Each head wakes the resolver twice, once at the end of the Pipeline and once at the end of the review, and the first wake-up is held; it exited 1, so the default branch showed a failed run for every normal merge. A held merge, or a head that advanced, now ends green with a notice and writes no output, and `close-issues` requires a pull request number. Every other refusal still fails.
- The review prompt puts the run's link just before the verdict line in every comment that carries it (Cortex ADR-1130). The resolver reads a verdict only from a comment that links the review run of the head; a review posted with `gh pr comment` carried the verdict without the link, and an approved, green pull request stayed unmerged (#495).
- `docs/agent-guidance.md` states the CI contract for every agent and routine, and `CLAUDE.md` points to it: one pull request in flight, no comparison with the main branch and no forced push, one push per verdict, a refinement pull request on a new branch once the three reviews are spent, no comment after an approve. It wins over a less restrictive routine prompt written before the contract.
- The resolver is also woken by the end of the Claude review, not only by the end of the Pipeline, so an approved pull request merges whichever finishes last (Cortex ADR-1127).
- **The CI follows Cortex's: the Claude review decides the merge.** Codex is out
  of the pipeline (`Codex.yml`, the 800-line `review` job and its scripts are
  removed); `merge` is the aggregate of the test jobs. `claude-review.yml` caps
  automatic reviews at three per pull request and ends each with
  `Verdict: approve` or `Verdict: block`. The post-merge resolver merges a pull
  request only on an `approve` bound to the review run of its head, except a
  Dependabot minor or patch update of `Cargo.lock` / `Cargo.toml`, which merges
  on green required checks; it then closes the issues the pull request closes.
  Source: Cortex ADR-1119, ADR-1120, ADR-1121, ADR-1126.

- **The full-AST layer is opt-in (issue #448, first slice).** Every index used
  to persist one `AstNode` row per tree-sitter node plus each file's
  compressed source (`FileContent`); on django (7,008 files, release v0.14.0)
  `AstNode` rows were 94.7 % of the graph's nodes, and no typed tool reads
  them (raw `query_graph` Cypher can). `index_codebase` and
  `analyze_codebase` now take `"full_ast"` (default `false`); with `true` the
  layer is persisted as before. All three index paths (full, incremental,
  artifact fill) build their parse policy from one
  `IndexOptions::parse_policy`, so they cannot disagree on it. The flag
  applies to the files a call parses: `analyze_codebase` rebuilds every
  file with the call's flag; with an incremental `index_codebase`, files not
  re-parsed since keep the layer they were indexed with until
  `"full": true`.

### Fixed

- **The release SBOM is the released crate's.** `release.yml` copied the first `sbom.json` that `find` returned among the per-manifest files of `cargo cyclonedx --all`, in directory order: the attested `ai-architect-mcp-codebase.cdx.json` of v0.13.0 describes `zera 0.0.1` (28 components), while v0.12.0 and v0.14.0 got the root crate's by luck. The step now copies the root manifest's `sbom.json`, and `scripts/check_sbom_identity.py` fails the job before the attestation unless the root component is `ai-architect-mcp-codebase` at the tag's version (`v<X.Y.Z>` or `v<X.Y.Z>-rc<N>`). Tests: `scripts/tests/test_check_sbom_identity.py`, in the `regression` command of `ci.json`. The v0.13.0 asset is not replaced.
- **README: a supported-platforms table** (issue #449, first slice). The
  README did not say which platforms the plugin installs on, nor that the Linux
  aarch64 asset is built but never started by CI. The table lists each release
  asset, whether the launcher installs or refuses the platform (macOS Intel,
  and a Windows shell that reports arm64, are refused), and whether the
  pipeline's `install` job starts the published asset there. `ReadmePlatformTable` in
  `scripts/tests/test_claude_bootstrap_platforms.py` checks the table row by
  row: the installed rows' assets are exactly those the launcher accepts and
  `release.yml` builds; each installed platform's `uname` pair is run through
  the launcher and must pick that row's asset; the row says "yes" exactly when
  a runner of the pipeline's `install` job maps to that `uname` pair (a table
  inferred from `install` passing on those images), and otherwise names the
  asset's build runner; every `install` runner starts a listed row; each
  refused platform is refused by the launcher; and `ci.json`'s `install`
  command ends with the installed copy's smoke.

- **The README no longer quotes the 14.26x token reduction (#451).** The
  figure is a mean of per-question ratios between the head-to-head graph leg,
  which serializes a benchmark-only envelope of symbol identities, and the
  Grep/Glob/Read baseline; it was never a session cost. The README now says
  that no session token saving is claimed and cites the audit's measurements
  (real `get_impact` answers of 400 to 1,070 tokens, `git grep` output smaller
  than the graph answer on 4 of 5 questions, a 7.6k to 16.7k token tool
  prompt). `docs/evaluation.md` keeps the benchmark table and adds a paragraph
  showing that the audit's 15-to-33-question break-even rests on this
  benchmark's payload gap, not on a measured saving.
- **The cost of indexing a real repository is published** (issue #448,
  second slice). README and `docs/evaluation.md` give wall time, peak RSS,
  graph size and node counts for django 5.1.3 with `full_ast` off and on
  (53 s / 533 MiB / 111 MiB against 747 s / 1,531 MiB / 1,091 MiB, one run
  each, 2026-11-10, 4-vCPU Linux container), and the README's server-side
  claim is no longer the 76x bulk-write ratio of a micro-benchmark on an
  older database version (that table stays in `docs/evaluation.md`).
- **`resolve_graph` retracts the call rows a pass no longer decides (issue
  #443, first resolver slice).** The resolver decided every call site again on
  every pass but only ever added rows, so after an incremental `index_codebase`
  a call that an added file made ambiguous (a second `beta`) kept the
  `unique-match` rows and the `is_resolved = true` of the earlier pass, which a
  fresh index of the same tree does not have. The static tiers' `Calls_*` rows
  that existed before a pass and that the pass did not stage or meet again are
  now deleted after the flush. The sites only those rows resolve are reopened
  before the pass, which resolves again the ones it decides and writes the
  open reason of the others. A caller-level row that a surviving per-site row of the same caller
  and target still supports (a language-server site) is kept. Language-server,
  macro and structural rows are untouched, and a row the pass meets again keeps
  its properties. A retracted caller-level row's runtime `observed_count` (from
  `ingest_traces`) moves to the `OBSERVED_CALLS_*` row ingest writes when no
  static row exists, so the runtime evidence survives. `Uses_*`, `Imports_*`,
  `Implements_*` and `Extends_*` rows were still only added; the next entry
  covers them.
- **`resolve_graph` retracts the import, use, implements and extends rows a
  pass no longer decides (issue #443).** After an incremental
  `index_codebase`, three things a fresh index of the same tree does not have
  survived. An edited file keeps its File node, so the `Imports_File_*` row of
  an import the edit removed stayed. An Import of an unchanged file kept
  `is_resolved = true` after an edit or a deletion removed its target, and
  kept its row too when an added file made it ambiguous (the flag is what
  `check_security_gates` counts as an unresolved import). A reference the pass
  decided again to another of two same-named definitions kept the earlier row
  next to the new one (`Uses_*`, `Implements_*`, `Extends_*`). The rows of
  those four families that carry a `resolution_method` the resolver's phases
  write, that existed before a pass and that the pass did not meet again, are
  now deleted after the flush, and every Import is set back to unresolved
  before the pass, which marks again the ones it resolves. Rows of the light
  links, the IaC pass, the language server and the macro layer are untouched.
  Not covered: which of several same-named candidates the use, implements and
  extends phases take still follows index order, so a refreshed graph and a
  fresh one can point at different twins (one row each).

- **`get_impact` names the call sites it could not resolve** (#445). An
  incomplete answer gave only `unresolved_callsites_naming_target`, a count, so
  an agent could not read the callers the resolver missed. It now returns
  `unresolved_callsites` (id, file, line, callee spelling, reason; by file then
  line, at most 50, with `unresolved_callsites_truncated`) and
  `callers_completeness` (`exact`, `none_found`, `found_more_may_exist`), which
  tells an empty lower-bound answer from a partial one, read from the final
  `epistemic` and counting cross-repo callers. The list is byte-bounded,
  renders as `file:line` under `detail='ids'` and as rows (header in
  `unresolved_callsites_columns`) under `format='tabular'`, and is filled on
  graphs without recorded reasons too. A site whose reason was never written is
  now counted as `not_recorded` instead of under lbug's `Null(String)`
  rendering, in `get_impact`'s `unresolved_callsites_by_reason`, in
  `index_status`'s `unresolved_call_sites.by_reason`, and in the
  `open_by_reason` of `lsp_resolve` and `analyze_codebase`.
- **`validate_prd_against_graph` no longer passes a fabricated class when the
  stage-5 sidecar is absent** (issue #450, first slice). In regex-fallback
  mode every unresolved token was an `info` finding, so a PRD naming a class
  that does not exist validated as `ok` with zero hallucinated symbols. A
  backticked token that matches no symbol by qualified name or by name is now
  a `warning` (status `warning`), counted in the new `summary.absent_symbols`;
  a token whose name exists stays `info`. `hallucinated_symbols` remains the
  contract-backed critical count. `stages/stage-6.md` §4.3 states the rule.
- **`check_security_gates` states what it could not check, and the README
  documents the stage-5 sidecar** (issue #450). The unsafe-symbol check is
  skipped for every changed symbol, because no parser records `unsafe` for any
  language, but its flag read "the Rust parser does not record is_unsafe" even
  on a Python symbol. Each skip flag now carries `details.language` and
  `details.checked_languages` (empty), and the report gains
  `language_coverage.unsafe_symbol` `{checked_languages,
  not_checked_languages, symbols_not_checked, note}`, derived from the skip
  flags. A changed symbol that does not resolve in the graph, on which no
  check runs, was an `info` flag; `input_unresolved` is now a `warning` with
  `details.checks_run: 0` and `details.unverifiable_reason` when its file is
  in a language no parser handles or has no File node. `gates_passed` is
  unchanged (it counts critical flags only); `summary.warning_count` now
  counts unresolved symbols and `summary.info_count` no longer does. The
  README gains "The affected-symbols sidecar": the file's shape, how it is
  passed (`affected_symbols_path`; no default location is searched), what each
  `change_kind` and `scope_claims` kind decides, and what the regex fallback
  cannot. Tests: `tests/prd_sidecar_contract_450.rs` feeds the README's
  example to the validator as written and exercises each stated rule; two
  tests in `tests/stage8_integration.rs`.
- **`detect_changes` reports a modified method as the method, and never calls
  an incomplete answer `exact`** (issue #446). Methods were looked up through
  `Defines_File_Method`, a table that does not exist: the query failed, the
  error was skipped, and no Method was ever a candidate, so a change inside a
  TypeScript or Python method was reported as its class and a change inside a
  Rust `impl` method (whose type is defined in another file) as nothing. Every
  symbol label is now read by the `<File.id>::` prefix every symbol id carries,
  which also reaches functions whose `Defines` edge is dropped (C++ namespace,
  Rust inline `mod`; a symbol of an indexed `a.rs::b.rs` is not credited to
  `a.rs`), and Constant and TypeAlias are candidates too. Each
  changed line goes to the innermost symbols whose range holds it (on one line,
  the deeper id wins; siblings it cannot tell apart all keep it; a sorted
  sweep, so many symbols on one line stay linear-logarithmic; one sweep over
  the changed lines, with a work budget past which the file is a
  `lower-bound`), and a
  modified line counts once (`git_diff::symbols`). A pure removal counts for a
  symbol only when that symbol spans the lines on both sides of it (deleting
  `fn foo` just above `fn bar` no longer reports `bar`). Per diff, the symbols
  are read with one File query and one query per label for each chunk of 64
  paths, and `get_impact` runs once per changed symbol, for at most
  256 per diff (past that, the answer is `lower-bound`). A blank line added or
  removed on its own is no coverage gap outside every symbol, but inside one
  it still counts (it can change a multiline string). Each hunk is read for
  the line counts its header announces: a `+++i;` or `--- note` body line is a
  change, not a file header, the `git format-patch` trailer is no removal, and
  a plain `diff -u` with several files is split at each file header. The
  `\ No newline at end of file` marker is no line of either file. Sections
  that repeat a path are merged, and `git diff` runs with `--no-color
  --no-ext-diff` and pinned `a/`/`b/` prefixes. The answer is `lower-bound`,
  with a reason, when a changed line of a modified or added file, or a pure
  removal, lies in no indexed symbol (a blank-only one excepted); when the diff
  names a path with no indexed File (an unsupported language, a path outside
  the indexed root, or a deleted file); when an added or deleted file holds no
  indexed symbol; when part of a file's diff cannot be read (an unreadable or
  combined-diff header, a hunk cut short or overrun, body lines before any
  `@@`, file headers with no hunk, a deleted file with no hunk (`git diff
  -D`), a missing, empty or out-of-place file header, several commits (also
  `git log -p --oneline`: after a hunk, only what diff tools print between
  files is expected), a hunk
  with no `+`/`-` line (`--word-diff`), a
  header that swallows the next file's headers, a `git format-patch` series
  whose patches end with the `-- ` signature, or sections of one path that
  disagree on the change type); when a file is renamed or copied with no
  content hunk; when a non-empty diff holds no readable section at all (a diff
  whose sections change no line, such as a chmod, stays `exact`); when `diff -r`
  without `-N` lists a one-sided file as an `Only in` line (or `-q` a changed
  one as `Files … differ`); when a
  section is binary (also `hg diff` and `svn diff` binary notices); or when
  the symbol load fails (one reason for the whole
  diff). Headers without `a/`/`b/` prefixes (plain `diff -u`, timestamps after
  a tab) name their file, and `git diff` also runs with `--find-renames
  --no-textconv -c core.quotePath=false`. The response lists are bounded by the
  response budget (`*_count` keeps the total, `*_truncated` marks a cut, and a
  cut symbol list is `lower-bound`). `next_steps` suggests `lsp_resolve`
  only for dependency reasons, not for these coverage gaps. Tests:
  `tests/detect_changes_methods_446.rs` (fails on `main`: `[Struct Shape]` for
  a change in `Shape::area`, and `exact` for a diff of an
  unsupported file), unit tests in `git_diff`, `git_diff::parse` behaviour and
  `git_diff::symbols`, and `detect_changes_next_steps_tests`.
- **TypeScript/JavaScript: a call on a local built by `new` binds to the
  constructed class** (issue #444, first slice). `const w = new Worker();
  w.run()` reached the resolver as the bare name `w.run`: the local-receiver
  type (`CallSite.receiver_hint`) was produced for Rust and C++ only, so with
  two classes owning `run` the call stayed unresolved. The TS call walker now
  attaches `receiver_hint = Worker` (`receiver_hint_via = constructed`) when the
  call's enclosing function declares the receiver exactly once, by
  `const`/`let`/`var x = new T(..)` written before the call in a block that
  contains it, and nothing else in the function binds or writes `x`
  (`parser::spec::ts_receiver`). The resolver binds it to `T::<m>` when the
  caller's file defines the class `T` with that method (several such methods
  stay ambiguous), and otherwise keeps the by-name path it took before.
  Reassigned (also through `(x)`, `x!`, `x as T`, `x satisfies T`, `<T>x`),
  shadowed (also by a named class or function expression), destructured,
  parameter and module-scope receivers carry no hint, nor does a `new T(..)`
  whose `T` an enclosing function rebinds, whose `T` has a `static` member of
  the called name, or whose `extends` chain has a constructor returning a value
  or leaves the file. The facts are gathered in one pass over the file, each
  node visited once, so the cost grows neither with the number of calls nor
  with function nesting. Tests: `tests/ts_constructed_local_receiver_444.rs`
  (fails on `main` with no edge for `useConst`), ten unit tests in
  `ts_receiver`.
- **Python: a call on a local built from a class of the file binds to that
  class** (issue #444). `w = Worker()` then `w.run(3)` reached the resolver as
  the bare name `w.run`, so with two classes owning `run` the call stayed
  unresolved. The Python call walker now attaches `receiver_hint = Worker`
  (`receiver_hint_via = constructed`) when the only occurrence of `w` in the
  call's enclosing function that is not a plain read is one statement
  `w = Worker(..)` (`parser::spec::py_receiver`), and the resolver's
  constructed-receiver gate, now shared by TypeScript/JavaScript and Python,
  binds it to `Worker::run` when the caller's file defines that method. A name
  assigned in a Python function is local to the whole function, so the
  statement need not precede the call. No hint, and so the answer the call had
  before, when the local is bound in any other way (a second assignment, a
  parameter, a `for`/`with`/`except`/`import` target, `:=`, `del`,
  `global`/`nonlocal`, a comprehension variable, a nested function); when the
  call is at module level or in a nested function; when the file does not
  bind `Worker` exactly once by a `class` statement (an imported class, a
  second definition, a `from m import *`); when the class or a class on its
  base chain is decorated, takes a class keyword, binds `__new__` or
  `__getattribute__`, or has a base the file does not declare; when the
  class's own body does not bind the method exactly once (an inherited
  method); and when the file writes an attribute of the method's name or
  `__class__`. Read positions are an allowlist, so an occurrence in a position
  the module does not know counts as a binding. The accuracy gate gains
  `synthetic/constructed_receiver.py` (three expected edges, one rebound local
  that must contribute none): `Calls` recall 0 of 3 before, 3 of 3 after.
  Tests: `tests/py_constructed_local_receiver_444.rs`, nine unit tests in
  `py_receiver`. Not covered: a class imported from another file, an
  inherited method, a field chain (`w.base.greet()`).
- **Files in unsupported languages are counted in the coverage report** (#447,
  first slice). A PHP, C# or Lua file became a File node with no symbols and
  left no trace in `coverage` or in `query_graph(graph="missed")`, so an empty
  search over it read as absence. The coverage sidecar now carries
  `no_extraction`, extension → file count, over every file the walk yields
  (the same `Language::from_extension` rule the indexer applies before it
  parses), minus the files the IaC pass drew nodes from (read from the graph's
  `Defines_File_IacResource`/`Defines_File_IacModule` edges, so a Dockerfile
  or a Kubernetes manifest is not counted), recomputed on full and incremental
  passes. `analyze_codebase`, `index_codebase`, `index_status` and `missed`
  render it as `coverage.no_extraction` `{status, count, by_extension,
  extensions_omitted, note}`; an older sidecar, or one written by a
  `language`-filtered index (its walk yields only files that language parses),
  renders `status: not_recorded`, never a count of zero. It is a declared
  limit, not a gap bucket: `.md` and `.json` land there too, so it does not
  turn `get_impact` into `lower-bound`.
- **An empty `search_codebase` answer says how many files had no extraction**
  (#447). A search for a symbol that lives in a PHP, C# or Lua file answered
  "ok, 0 results", which reads as absence. When `total_count` is 0 the
  response now carries `no_extraction` `{status, count, by_extension,
  extensions_omitted, note}`, read from the graph's coverage sidecar, and the
  note reads "no extraction for N files in this repository" and says to grep
  them. A recorded count of zero carries no note; a graph with no coverage
  sidecar, an older one, or one written by a `language`-filtered index renders
  `status: not_recorded` with the reason, never a count of zero. An answer
  with at least one result is unchanged. Tests:
  `tests/search_no_extraction_447.rs` (PHP, C# and Lua fixture over stdio;
  fails on `main`, where the key is absent), two unit tests in
  `indexing_handlers_coverage`. The README's coverage section now describes
  `no_extraction`.

- **lbug is built from source on Linux CI and releases.** The crates.io
  prebuilt `liblbug.a` (lbug 0.21.2) was compiled against an older libstdc++;
  `ubuntu-latest` moved from 24.04 (last green run on f3b51d3, 2026-10-22) to
  26.04 (GCC 15 libstdc++) on 2026-10-25, and the lib tests have died with
  SIGSEGV after `graph_store::read_only_tests` on every run since 911c6c2
  (runs 40977146156, 41179897129), on `main` and every PR, with no change to
  `Cargo.lock` or the workflows. The same signature is documented for lbug
  0.17.1 on 26.04 (rysweet/Simard#3171: `std::vformat` in
  `Database::initBufferManager`, libstdc++ `std::format` ABI). Localizing the
  prebuilt's bundled symbols (`LBUG_LOCALIZE_BUNDLED_SYMBOLS=1`) did not change
  it (PR #473, run 41623081637). `LBUG_BUILD_FROM_SOURCE=1` compiles lbug with
  the runner's own compiler and libstdc++ in `ci.yml`, `fuzz.yml`,
  `release.yml`, `ci.json`, `scripts/ci_environment.sh` (tests updated) and the
  Linux source fallback of `bin/ensure-binary.sh`, which now needs `cmake`,
  `pkg-config` and `libzstd-dev` on the host;
  `actions/cache` keeps the cost to one cold run per `Cargo.lock`
  (`lbug-source-v2` key segment); the `cargo test` job built lbug twice (dev
  and release): measured cold on run 41680032712, 24 min to the gate, 30 min
  for the suite, 25 min for the release build, 84 min in one job with setup,
  the smoke scripts and the validators. The `cargo test` job built lbug twice
  before this change. The release
  build and the shipped-command smoke move to their own `release-smoke` job
  with its own cache key; the `cargo test` job keeps a 90 minute budget over
  its measured 54. The Linux environment probe installs `libzstd-dev`,
  `pkg-config` and `cmake` itself (the list every other Linux build path
  uses), since the ubuntu-latest 26.04 image carries no `libzstd-dev`. `ZSTD_SYS_USE_PKG_CONFIG=1` stays: zstd-sys
  and lbug both carry a zstd and rust-lld refuses the duplicate symbols (run
  26411205432). A Linux release binary carrying the prebuilt would crash the
  same way on GCC 15 hosts. `[profile.dev.package.lbug]` sets `opt-level = 3`,
  `debug = false`, so the `cmake` crate builds lbug as Release even for the dev
  and test profiles: a Debug `liblbug.a`, linked into every integration test
  binary, filled the runner disk ("No space left on device", PR #473 run
  41644233337); the prebuilt it replaces was a Release build.

### Added

- **Code-discovery nudge (#198).** The plugin ships `hooks/hooks.json`, which
  registers `SessionStart` (startup, resume, clear, compact) and `SubagentStart`
  hooks. They name the graph tools for structural questions and point at
  `query_graph(graph="missed")` before a negative conclusion. Both are
  registered in the plugin, never in the user's settings (`plugin.json` is
  unchanged). Both are fail-open: exit 0 with no output on every failure path,
  asserted by `scripts/tests/test_discovery_nudge_hooks.py` (wired into
  `ci.json` regression). The text is 711 bytes (712 with the trailing newline
  of the SessionStart output). There is no `PreToolUse` gate. See
  `docs/configuration.md`.
- **Wiki skeleton artifact, first slice of #196.** `src/wiki/skeleton.rs`
  defines the versioned (`ai-architect.wiki-skeleton/1`) skeleton: page stubs
  for communities, processes and god nodes; every edge carries a
  `provenance` of `extracted` or `inferred` (an untagged edge cannot be built
  or deserialised); every member, edge and missed-graph gap carries
  `file:line` (line 0 is refused, and paths must be repo-relative: no
  absolute, drive or UNC prefix, empty, `.` or `..` component, backslash or
  control character); one edge cannot carry two provenance tags, two members
  sharing an id but differing elsewhere are refused (exact repeats merge),
  two pages of the same kind and id are refused, a community page cannot
  count edges to itself, a key repeated in `cross_community_edges` is
  refused, a zero cross-community count is dropped, and a read
  `source_files` must be the members' set of files (order and repeats
  ignored); the per-page `coverage` block is always written, `[]` when
  empty; the same pages in any order give byte-identical JSON, pinned by a
  golden v1 fixture; reading a skeleton refuses another schema version, a
  JSON array in place of any of its objects and an object in place of a
  `provenance` or page `kind` string. Library only: no tool yet, and
  nothing builds pages from a graph yet (later slices of #196).
- `.github/workflows/claude.yml`: the @claude mention workflow can run ruff, uv, pipx, coverage, tsc, shellcheck and the Claude CLI.
- **The single CI pipeline, run by the Claude bot.** `.github/workflows/pipeline.yml`
  runs contract, unit (90 % of lines from `coverage.xml`, `cargo llvm-cov
  --cobertura`), regression (`graph_accuracy`), e2e (the shipped Claude
  launcher smoke), environment (`install --dry-run` built from source on
  ubuntu, macOS and Windows, bare runner plus the pinned Claude Code CLI) and
  install (`claude plugin install` from the checkout into a fresh `HOME`, then
  the installed copy's own smoke), then the bot's review and fix, then the
  squash auto-merge; a release tag on push to main. The commands live in
  `ci.json`. The existing workflows are untouched. Red on day one: the
  released v0.14.0 binary lists 26 tools where HEAD's smoke expects 27, so
  `install` is red until the next release; Windows is refused by
  `bin/ensure-binary.sh`; line coverage is under 90 % (the previous CI floor
  is 80 %, ci.yml). Since then, `install` checks the release tag's catalog and
  the launcher installs `windows-x86_64`: `install` passed on all three runners
  in run 42697366993 (see "Supported platforms" in the README).

- `check_doc_claims`, a read-only tool that checks what a document says about
  the code against the graph, one claim at a time (part 1 of 3 of the
  claim-to-evidence matrix). The caller supplies each claim with the exact text
  it read and the `file:line` it read it at; a text not found verbatim there is
  `rejected_anchor`, and the tool never interprets prose. This part checks
  `symbol_exists`, `module_exists`, `file_exists`, `is_public` (declared with a
  bare `pub`, Rust only), `test_count`, `proof_count` and `enum_variant_count`;
  any other kind is `not_verifiable` with reason `kind_not_supported_yet`.
  Every row is `supported`, `contradicted`, `not_found`, `not_verifiable` (with
  its reason) or `rejected_anchor`, and carries a Cypher query `query_graph`
  can replay or a repository `file:line`. An absence is `not_found`, never
  `contradicted`. A test or proof count is contradicted only when the
  declarations the harness certainly compiles already outnumber the claim, and
  supported only when they reach it: the tool reads each counted function's
  `#[cfg]` gates from the source (the graph keeps a gate only on a `#[cfg]`
  twin), and leaves out functions under another option, a `cfg_attr` adding a
  `cfg`, a nested function, or a file of a target the harness does not run.
  The output has no clock and a fixed row order, so two calls answer the same
  bytes. On dy-wcet, the README of v4.1.2 says "the 85 tests" while its 96
  test functions are all compiled by `cargo test`: `contradicted`.
- Every call site the resolvers leave open now says why (#393). The reason is
  one of a closed set, written on `CallSite.unresolved_reason`, with what it
  needs to be checked in `CallSite.unresolved_detail`: `outside_compiled_targets`,
  `macro_site`, `not_a_call` (a macro that calls nothing), `cfg_twins`,
  `external_callee` (the path or receiver type is proven to be std, core,
  alloc, a Rust prelude name or a crate the Cargo facts do not list as a
  library of the repository; never given on absence alone), `declined_by_scope`
  (the scope rule that refused: `crate_scope`, `written_path`,
  `type_alias_return`, `variant_guard`, `unknown_cargo_facts`),
  `ambiguous_candidates` (with their count), `no_receiver_type`, `not_found`
  (the repository holds the name, not for this call) and `unknown_callee`. A
  resolved site carries no reason, and a site the language server resolved
  keeps none after a later static pass. A site the language server answers
  with a definition outside the analyzed root becomes `external_callee`
  (detail `lsp_definition`) when its static reason named a resolver gap. `index_status` reports
  `unresolved_call_sites` (`total`, `by_reason`, `by_construction`,
  `improvable`, `reasons_recorded`), `lsp_resolve` reports `failed_by_reason`
  and `open_by_reason`, and `get_impact` reports
  `unresolved_callsites_by_reason`. A graph resolved before this reads
  `not_recorded` for its open sites, with no error and no forced reindex.

### Fixed

- **`analyze_codebase` reuses an unchanged graph (#443, first slice).** It
  removed the graph and re-indexed every file on every call (ripgrep 62 s then
  60 s, django 480 s then 486 s in the 2026-10-10 audit). A second call on the
  same `output_dir` with no changed file now skips the index stage, then
  resolves, clusters and rebuilds the search index over the whole graph;
  `index.mode` says which path ran. The file manifest records the server
  version and the `language`, `dependency_scope`, `exclude_dirs` and `full_ast`
  the graph was built with; a different or unrecorded value, another codebase root,
  language-server rows (`lsp: true` now or before), any changed file or one
  unreadable at build time, a different Cargo map (a `Cargo.toml` edit that
  changes crate names, targets or features, even one the `language: "rust"`
  walk does not list; the manifest records a digest of that map as
  `cargo_facts`, and a manifest without one is not trusted), a symlinked `graph`, a graph imported from an
  artifact, a missing or unreadable coverage sidecar, `full: true`, or a failed
  refresh rebuilds from scratch. An edited tree is
  not reused yet: the resolver keeps edges of unchanged files whose candidate
  set the edit changed (a call made ambiguous by an added function), so reuse
  after edits waits on resolver invalidation. The README no longer claims
  analyze is incremental after edits. On the analyze reuse path, a failed
  coverage write now fails the call instead of only being logged
  (`index_codebase` still logs it, but then writes its manifest without a
  scope, so the graph is not reused). Both full paths snapshot the manifest
  before indexing and save it after, so a file saved during a rebuild is seen
  as changed by the next call.
  **Changed:** the response's `index` block carries `mode`; `node_count`,
  `edge_count` and `files_indexed` appear only when `mode` is `full` (whole-graph
  totals stay in `graph`); on analyze, `meta_write_error` also reports a failed
  manifest write, prefixed `manifest: ` (`meta: ` precedes a `meta.json` error
  when both failed). **Added:** the `full` parameter. A full rebuild first
  refuses any error taking its manifest snapshot (before removing anything),
  then removes the previous manifest, `meta.json` and coverage sidecar, so a
  rebuild that fails or is killed leaves nothing for the next call to reuse.

- C++ follow-ups of #406 (#412, points 1 and 2; point 3, the suffix matching of a
  declared type, stays open on #412). Measured on ETLCPP 7d604f2e, `origin/main`
  f4f88ea against this branch, over all 262,724 / 263,091 call sites (260,219 in
  common). A macro that closes a brace the parser cannot see
  (`ETL_DECLARE_ENUM_TYPE`, `ETL_ENUM_TYPE`, `ETL_END_ENUM_TYPE`) no longer makes the
  class swallow the rest of the header: in `string_utilities.h`, 54 methods were
  attributed to `string_pad_direction` and there are now 0 (`left_n` is `etl::left_n`);
  the 18 `ETL_DECLARE_ENUM_TYPE` pseudo-methods of the corpus are gone too; 9 of the
  334 headers declaring `namespace etl` had no `etl` node, 3 have none now. A
  `catch (const E& e)` parameter types `e` in its handler only (`main` never typed
  one). Every form the grammar has for declaring a name
  (a parameter, a declaration, a structured binding, a range-for variable, the
  init-statement or the declaration of an `if` / `switch` / `while`, a declaration
  under a label or a `case`, a lambda parameter or init-capture, a `requires`
  parameter, a `using ns::e;`, a declaration under `#if`) now declares its name where
  a call reads it, with the type it writes or, when it writes none (a structured
  binding, an init-capture, a `using`, `#if`), with no type: the call then has no
  receiver type, where the walk used to reach an outer declaration of the same name (a
  catch parameter, a local, a parameter) and bind its class. A declaration
  `T x(args);` declares `x` of type `T` (the grammar reads a function declarator, C++ a
  variable whenever the arguments are not types). This is the declaration
  reader, not a rule about `catch`: a local `A e;` shadowed by `[e = B()]` bound
  `A::m` on `main` and is open now. A name a macro declares (`MAKE(e);`) or a
  statement `T (e);` (the grammar reads it as a call, C++ as a declaration) is not
  read, as on `main` for a local. For a catch parameter, which `main` never typed, the
  reader goes further: its type is used only when no statement before the call, in the
  scopes between the handler and the call, is opaque (ADR-9847). A statement is opaque
  when an identifier written in upper case (two characters or more: a macro name, also
  as a type, a namespace, a label or a member) or the name itself, written where it is
  not the object of `e.x`, `e->x` or `e[i]`, is anywhere in it: `B DECL_E = B();`,
  `B DECL_E [[maybe_unused]];`, `DECLARE(B, e), g();`, a lambda or handler parameter
  (`[](B DECL_E)`), a capture, `using ns::DECL_E;`, `for (B DECL_E : ys)`,
  `if (B DECL_E = B(); 1)`, `handle(e);`, `close(FD);`. Skipped when the node parsed
  whole: the initial value, the size of an array, the parameters of a declared
  function, the test of an `#if`. A closed scope (an `if`, a loop, a `switch`, a `try`,
  a block), a type (`typedef`, `using X = T`) and a jump do not make a statement
  opaque (`co_yield` is no jump: what follows it runs); a declaration the parser read
  whole, and the type and variable of a range-for, are read by the reader and only
  their macro names count. The variable of a range-for is visible after its range, in
  the body (ISO C++ [stmt.ranged]). Directives are read from the text, not the tree: the
  guard declines when the text between the start of the handler's body and the call
  holds a directive that is not a conditional one (`#include`, `#define`, `#undef`,
  `#pragma`, `#error`, `#line`, ...; `#if`, `#ifdef`, `#else`, `#endif` and their kin
  are not) or a byte the rewrite erased: the text the walkers read marks the bytes it
  blanked (`DECL_E int s;`). The price is a catch type not read past such a statement, where
  `main` is open too: a loop bound or a test written with a macro (`i < MAX_N`), a local
  with an upper case name or type (`const int MAX = 3;`, `DWORD n;`), a call that takes
  the catch parameter outside a read (`handle(e);`), `asm` that names it, and a closed
  block under a `case` or a label. Not read, so the type stays: a macro whose expansion
  ends the statement it is written in and opens another (`int x = DECL_REST;` with
  `DECL_REST` = `0; B e`; `if (1) REDECL(e);`; `WRAP(e.m())`), a macro in lower case
  or mixed case, or of one character (`B X;`; mixed case: `Py_DECL_E`, `Q_DeclE`,
  `DeclE(B)`, `MyDecl`, `B Decl_E;`: they look like CamelCase type and function names,
  and declining them would cut the typing of most handlers). A macro
  before a statement keyword (`DECL_E return e.m();`) is not blanked as a specifier:
  the statement is a parse error and its call is not extracted, where `main` blanks the
  macro and records an open site (no site of the corpus is lost to it). A
  template parameter gives no receiver type. A
  base class list is split at the commas outside generic arguments
  (`etl::iterator<tag, const T>` is one base, not two); the copies of the
  generic-argument stripping and splitting are one helper (`parser::generic_args`). A
  `typedef` or `using` a source file (`.cpp`) writes is seen by a file that can be
  compiled with it in one translation unit: the file includes it, the file is
  included by it (`using String = A;` written before `#include "impl.h"`), or a third
  file includes both (the order of the includes is not read); a `typedef` or `using`
  written in a header is seen by every file; no other file sees a `.cpp` alias. The
  path of an `#include` is read from the directive's `path` node, not from its text:
  a comment or blanks after the path, or blanks after `#`, leave the include read. An
  `#include` whose path is not a `"..."` or `<...>` path (a macro, `#include UNIT` or
  `#include unit_u`, or a call, `#include PICK(x)`) is computed: it may include any
  file, two at once, so when one exists anywhere, every pair of files may share a
  translation unit. A unit the build makes without an `#include` (a unity or jumbo
  build: CMake `UNITY_BUILD`, `-include` or `/FI`), where files that do not include
  each other share a unit, is not read.
  The extensions `c++` and `ipp` are read as C++ like the other C++ ones. A conversion
  function (`operator int() const`, defined in its class or out of it) is a Method
  named `operator` and its type up to the parameter list (`operator int`,
  `operator const char*`), the caller of the calls of its body; `main` emitted no node
  for it. The mask that blanks the macro statements of a class leaves the body of an
  `enum class` alone (an enumerator alone in it, `enum class E { B_Y };`, was blanked).
  A typed
  receiver is still read by path suffix, as on `main`: one class of that name binds,
  several leave the site open. Which declaration of a type name C++ reaches (a
  using-declaration, a member type, a local class, a declaring macro) is not read.

  Measured on the corpus (`tasks/fix-438-r7/measure_numbers.py`). Sites are matched by
  their id without the `#n` suffixes: a conversion function, named for the first time,
  shifts the `#n` of the later definitions of its file. None of the 260,219 common
  sites bound on both sides is retargeted (0; by position, `bitset_new.h:2559:5`
  (`lhs.swap(rhs)`) goes from `bitset_legacy.h::etl::ibitset::swap` on `main`, wrong,
  to `bitset_new.h::etl::bitset::swap`, right, and 115 more change their class path
  inside the same file). 1,908 calls bound on main are open
  (1,283 `declined_by_scope`: `String` 1,110, `View` 132, `Observable` 17, `NDC` 12,
  `ItemNDC` 11, `Data` 1; and 625 `ambiguous_candidates`, all `etl::bitset`). 3,348
  calls open on main are bound: 1,507 because a file sees an alias (1,386
  `declined_by_scope`, 121 `ambiguous_candidates`; by `receiver_hint_via`:
  `cpp-qualifier` 1,057, `cpp-declared` 450) and 1,841 because the reader names a
  declaration (all `no_receiver_type` on main, all `cpp-declared`). Of the 450, 326
  are classes whose path was wrong on main because of the macros above and is right
  now (`etl::bitset_ext` 170, `etl::bit_stream_reader` 58, `etl::bit_stream` 39,
  `etl::to_arithmetic_result` 35, `etl::bit_stream_writer` 22,
  `bit_stream_writer::callback_parameter_type` 2); then `QueueInt` 110 (its base
  `etl::queue_lockable<int, 4>` was cut at the comma), `test_variant_3a` 10 and `Data`
  4 (a `using` the calling file writes). Of the 1,841, 1,557 are 14 classes
  (`Data` 254, `etl::bitset_ext` 254, `DataTransparentComparator` 208,
  `etl::message_timer_locked` 154, `etl::callback_timer_locked` 146,
  `etl::callback_timer_deferred_locked` 144, `etl::poly_span` 74,
  `etl::queue_spsc_locked` 67, `etl::pool_ext` 66, `BresenhamLine` 63,
  `codec_larger_buffer` 36, `codec` 36, `QueueInt` 30, `etl::span` 25). Two calls the
  reader could type (`file_name()` and `line_number()` in `test_exception.cpp`,
  `etl::exception`) are declined after a `CHECK_EQUAL(...)` statement; they are open on
  `main` too. 13,133 calls open on both sides change their `unresolved_reason`: 5,728
  `ambiguous_candidates` -> `declined_by_scope`, 3,750 `no_receiver_type` ->
  `declined_by_scope`, 1,626 `no_receiver_type` -> `ambiguous_candidates`, 1,074
  `declined_by_scope` -> `ambiguous_candidates`, 892 `declined_by_scope` ->
  `no_receiver_type`, 44 `no_receiver_type` -> `not_found`, 9 `ambiguous_candidates` ->
  `not_a_call`, 7 `declined_by_scope` -> `not_a_call`, 2 `no_receiver_type` ->
  `unknown_callee`, 1 `unknown_callee` -> `no_receiver_type`; none of them becomes
  bound. The head has 106 sites that `main` and the earlier heads do not: the calls in
  the bodies of conversion functions (`operator bool() const { return has_value(); }`),
  in 30 files, 32 bound and 74 open.

- The bootstrap's `Cargo.toml` pin (`EXPECTED_CARGO_PACKAGE_SHA256`, renamed
  from `EXPECTED_CARGO_MANIFEST_SHA256`) hashes the `[package]` table, not the
  whole file. The whole-file pin made every Dependabot dependency bump fail CI on
  "bootstrap Cargo manifest digest drifted" (#439 is the open case; the merged
  bumps #306, #307 and #308 carry a hand-made edit to `bin/ensure-binary.sh`),
  though nothing in marketplace mode builds from the dependency tables: the
  launcher installs the attested release asset and only reads `Cargo.toml` in a
  source checkout, where the pin is not checked. The
  table still binds package name, version and metadata to the reviewed release;
  a release re-pins with `scripts/repin_bootstrap_digests.py` as before.
  `scripts/bootstrap_pins.py` is now the one definition the shell launcher, the
  identity gate and the re-pin script share (the script's claim that a
  pre-commit hook applies the re-pin automatically named a hook this repository
  does not carry; the claim is removed). The launcher extracts the table with
  `LC_ALL=C` awk and treats a failed extraction as fatal rather than comparing
  its output: in a UTF-8 locale macOS `/usr/bin/awk` aborts on a byte that is
  not UTF-8 after printing the lines before it, so a tampered table whose
  tampering followed such a byte hashed to the pinned digest. A manifest holding
  a NUL byte (BSD awk drops the rest of the line) and a manifest with no
  `[package]` table are refused on both sides; the gate and the re-pin script
  never pin `sha256("")`. The unit-test step of the coverage job ran under
  `bash -e` with a `| tail -5` and no `pipefail`, so a failing unit test could
  not fail the job; it now can.

- `get_impact` no longer counts, as open call sites naming the target, the
  sites whose spelling names another owner (#392). The count took every
  unresolved call site by the bare method name, so `io::BufWriter::new` and
  `Vec::new` were counted for `TaskSet::new` (dy-wcet v4.1.6). For a Rust
  method of a struct or enum the repository defines, a site is now left out when
  its path names another type (`Vec::new`, `io::BufWriter::new`, another type of
  the repository) or its receiver hint is another type; the number left out is
  the new field `unresolved_callsites_excluded_other_owner`. A site whose owner
  is unknown (`x.new()` without a receiver type), `Self::`, the owner, an alias
  of it, a smart pointer or a type with a `Deref` impl stays, and for a trait
  impl a path that may name its trait (`Default::default`) stays, so the count
  remains a lower bound. Other languages keep every site: a C or C++ callee is
  recorded as its last segment and a receiver of another type may inherit the
  method. The new field is additive; no field changed meaning.

- `get_impact` no longer reports as `production` a caller in a file only a
  `#[cfg(kani)] mod` declares (issue #423). Such a file is compiled out of a
  default build and is Kani-only code, as a `#[cfg(test)] mod` file is test-only
  code; its `File.target_context` was `production` because the module walk
  looked only at `cfg(test)`, and a helper without `#[kani::proof]` inherits
  its file's context. The file is now `proof`, so its helpers are `proof`
  callers (dy-wcet `kani/response_bounds.rs::two_tasks_terminate`), and
  `check_doc_claims` keeps counting the harnesses of such a file. A module a
  Cargo feature compiles out stays `production`, a build with the feature
  compiles it.

- `#[cfg]` twins under `kani`, `miri`, `doc` or `doctest` are decided by the
  default build profile (issue #391). A plain `cargo build` never sets those four
  options (`cargo kani`, `cargo miri` and rustdoc do), so the profile now fixes
  them to false: the `cfg(not(kani))` twin is `active`, the `cfg(kani)` twin
  `inactive`, and a call to the pair resolves to the compiled twin as
  `cfg-selected`. On dy-wcet v4.1.6 the three twin sets (`BUSY_PERIOD_CAP`,
  `ITERATION_CAP`, `MAX_TASKS`) had 6 members, all `unknown`. The rule is on the
  predicate, three-valued: `all` with a false option is false, `any` with a false
  option is decided by its other branches, `not` inverts, and a conjunction with
  an unknown option stays `unknown`. `test`, `unix`, `windows`, `target_os` and
  every other option stay `unknown` (`cargo test` sets `test`, `cargo build` does
  not, so the source does not say which the reader means), as do twins of a file
  no Cargo manifest describes. A Kani profile is the `BuildProfile` with `kani`
  true. Two consequences of the profile are decided the same way. A module under
  `#[cfg(kani)]` is compiled out under the default profile, so its twins are
  `inactive`, not `active` (issue #420; `feature_gated`, the coverage reading,
  still reads features only). A lone `#[cfg(kani)]` caller has no gate in its id,
  so the graph now records `cfg_gate` on every gated Function and Method, and a
  call from one to a twin pair stays open (`cfg_twins`) instead of resolving to
  the twin the profile compiled (issue #419). Graphs written before this change
  lack that property until reindexed.

- Rust receivers typed through four more forms, each declining when the file does
  not prove the type (issue #390). `let t = self.clone();` and `let c = s.clone();`
  give the receiver the type of `self` or of `s`, only when the file proves the
  type is the std `Clone` (a plain `#[derive(Clone)]` or an ungated
  `impl Clone for T`, no other `clone` method, no `cfg_attr`). `if let Some(x) =
  f(..)`, `if let Ok(x) = f(..)` and `while let` type `x` from the declared return
  type of the free function `f`, like `let Some(x) = f(..) else`. The one untyped
  parameter of a closure that is the sole argument of `is_some_and`, `is_none_or`,
  `map`, `and_then` (`Option`) or `is_ok_and`, `map`, `and_then` (`Result`) takes
  the payload type of `f(..)`'s declared return type. `mk(..).m()` types a call on
  the result of a local untyped closure `mk` from its written return type or its
  tail (a constructor, or a binding whose type is known), also inside
  `assert!` and other macros. On dy-wcet 4.1.6 (`8bb83ad`) the seven calls of
  `TaskSet::is_schedulable` that rust-analyzer resolves (`lib.rs:953,1482,1485`,
  `exhaustive.rs:120,196`, `properties.rs:241,246`) now resolve to
  `TaskSet::is_schedulable`; no edge of the previous graph is lost or changed and
  no other edge is added.

- `index_status` no longer reports `reasons_recorded: true` over call-site rows
  that predate the current parser form (#408). Every `resolve_graph` pass wrote
  the marker, although a resolve pass re-evaluates rows and never re-parses a
  file: after an `index_incremental` on an older graph, the files that did not
  change kept rows written by the old parser (no `callee_shape`, no indirect
  call), and a standalone `resolve_graph` then vouched for them. The marker is
  now written only on a graph carrying `callsite_rows_form`, which a full index
  writes last (like `body_kind_form`); on any other graph the pass withdraws it.
  `callsite_reason_form` is now 3, so a form-2 marker written over old rows is
  no longer believed: `reasons_recorded` reads false until the next full index
  (`index_codebase` with `full: true`, or `analyze_codebase`).

- A C++ member call is bound only through a receiver whose type the source
  states (#406). The parser reduced `p->empty()`, `ru.empty()` and `width(1U)`
  to a bare name, so each bound to any method of that name in the repository:
  on ETLCPP, `pb->empty()` bound to `umap::empty`, and `width(2)` in a free
  function bound to `bloom::width`. The parser now records the receiver as
  `receiver_hint` with `receiver_hint_via`: `cpp-this` (`this`, `*this`),
  `cpp-declared` (a parameter, local, range variable or condition declared
  with a written type; `auto`, fields and globals give none) and
  `cpp-qualifier` (`a::b::f`). The resolver then follows C++ lookup: through
  `this` or a declared type only the methods of that class and of its bases
  (by name, at any depth) can be named; an unqualified call names a method of
  the caller's own class or of one of its bases, else a function or a
  constructor, never a method of another class; a qualified call names no
  method of a class the qualifier does not designate. A member call on a
  receiver of unknown type stays open as `no_receiver_type`, a call the scope
  refuses as `declined_by_scope` (`cpp_receiver_class`, `cpp_unqualified_call`,
  `cpp_qualifier`). The graph holds no arity, so overloads of one class stay
  `ambiguous_candidates`. A receiver declared with a `using` alias or a
  `typedef` reaches the class the alias names, through chains of aliases, an
  alias of the caller's own file winning over a namesake elsewhere. To make
  that possible the C++ parser now records what an alias names: `using X = T;`
  wrote it under `type_annotation`, a column `TypeAlias` does not have, so it
  was dropped (it is `target_type`); `typedef T X;` gains `type_annotation`
  when `T` is a written class name. A base written `public_base` or
  `virtual_base` is no longer read as an access specifier. A qualified free
  function (`std::next(...)`, `ranges::next(...)`) binds only to a function of
  the namespace the qualifier names, where it used to bind to the only function
  of that name in any namespace. Measured on ETLCPP (oracle 61045 call edges):
  52390 after; the removed edges are calls the graph no longer guesses (fields,
  chains, `auto`, and the classes of headers that tree-sitter recovers badly
  around macros, which lose their namespace and class scope); FreeRTOS is
  unchanged at 3829.
- A C or C++ `static` function is named by the files that include the file it
  is defined in, not by the extension of that file (#404). The rule made every
  `static` in a header visible to every file, so two headers each defining a
  `static inline` of one name left every caller `ambiguous_candidates` even
  when it included only one of them; and it made no `static` in a `.c` file
  visible to anyone, so a unity build (`#include "impl.c"`) was declined as
  `file_local`. Visibility now follows the caller's `#include` directives,
  directly or through other includes, for `.c` and headers alike. An include
  path is read against the includer's directory first, then as a trailing part
  of the repository's file ids (the include directories are not in the graph);
  every file such a path matches counts as included. FreeRTOS-Kernel dbf7055
  keeps its 3829 edges, none gained, none lost.
- A C or C++ call through a function pointer is a call site again, left open
  as `indirect_call` (#401). The parsers dropped every callee that was not a
  name, so `(*fp)()` and `table[i]()` left no trace in the graph; and in C,
  which has no methods, `s->cb()` was cut down to `cb` and could bind by bare
  name to an unrelated repository function `cb`. Every C and C++ call site now
  records `CallSite.callee_shape` (`direct`, `member` or `indirect`); an
  indirect call, and in C a member call, stays open with the reason
  `indirect_call` (detail: the shape), counted among the reasons no static
  resolver should resolve. C++ member calls resolve as before (their precision
  is #406). The reason set changed, so `callsite_reason_form` is now 2: a graph
  resolved before reads its reasons as not recorded until the next full index.
  The site of an indirect callee takes a per-file sequence number, so the ids
  of later definitions in the same file move by one on reindex. A cast, a
  literal or an assembler operand in call position is not a call site: the
  grammar reads `(T)(x)` with an undeclared `T` as a call, so a parenthesized
  name followed by one operand is a call only if the file declares that name
  (`(name)(x)` with `name` declared only in a header stays unrecorded, as
  before).

- A C++ library whose headers are `.h` is indexed as C++ (#399). Every `.h`
  was parsed with the C grammar by default, and `language: "cpp"` dropped
  `.h` files from the walk entirely, although the docs recommended it for
  such trees. Now `language: "c"`, `"cpp"` or `"objc"` keeps `.h` files and
  parses them with that grammar; without a language, a `.h` is C++ when it
  contains a C++ construct (`namespace`, `template <`, a `class` definition,
  an access specifier, a qualified name) outside comments, literals, `[[...]]`
  attributes and `#if` groups that test `__cplusplus`, and C otherwise, so a
  C header guarded with `extern "C"` and the GCC asm operands of FreeRTOS
  stay C. On ETL 20.49.0 (`include/etl` and 6 test files, default mode):
  Method nodes 6 to 10,030, `.h` files with parse errors 355 to 230 (84,103
  errors to 8,939), resolved call sites 3,700 to 5,599. FreeRTOS-Kernel
  dbf7055 is unchanged, nodes and call edges identical byte for byte in both
  modes. A `.h` that changes dialect between two indexes is fully replaced by
  an incremental index.
- A Rust call written with a path names what the path names (#398). The
  qualifier is read with the rules receiver types already follow: `crate::`,
  `self::`, `super::` and a library of the repository name an exact module;
  one other segment is what the caller's module binds (a type, a child module,
  a `use`, a glob), else a child module or type; several are a path from the
  caller's module; and the item of each owner follows that owner's `use`s
  (`pub use b::dup;` in `a`). `a::dup()` and `crate::a::dup()` next to a
  crate-root `dup` were ambiguous and now resolve to `a`'s. A call declines
  (`declined_by_scope` / `written_path`) only when the path names nothing of
  the repository: `Set::new()` in a module that sees `Set` only through
  `use ext::*`, or `Opts::default()` for a derived `Default`, which took a
  namesake (on this repository, 142 `X::default()` calls resolved to
  `SearchOptions::default`). A path to a type reaches the `impl` blocks of
  that type wherever they sit: `impl Gc` under `use crate::g::Gc;` or `impl
  crate::g::Gc` in another module is read in its own file; another module's
  own type of the same name is not that type, so `crate::e::Cfg::load()`
  declines when only `f`'s `Cfg` has a `load` (it took that `load` before),
  and so does an `impl Cq` in a file that defines no `Cq` and sees one only
  through the glob of another module. When the owner of a candidate cannot be
  read (its parent is not under its own file), the lookup by name still
  decides. A file a `#[path]` places, gated or not (`#[cfg_attr(.., path =
  ..)]` included), is read at the module path it is compiled at: `moved::tick()`
  for `#[path = "placed.rs"] mod moved;` resolves to `placed.rs`, where it was
  ambiguous with a stray `moved.rs`. Two items one path names (two globs that
  each bring a `pick`) stay open as `ambiguous_candidates`,
  a file no module tree of a target reaches is never the target of a path, and
  a `use` that names the very path it is read at (`use crate::service;` in the
  root) keeps that path instead of naming nothing.
- A method call on the result of a call, written inside a macro argument,
  keeps its whole receiver chain (#389): `assert!(build(x).is_schedulable())`
  was recorded as `(x).is_schedulable`, `s.get(i).is_some()` as
  `(i).is_some`, and `self.tasks.is_empty()` as `tasks.is_empty`, a form that
  reads the field `tasks` as a local of that name. The text now reads as the same
  call written outside a macro, and only a receiver that is one plain name
  gets a receiver type.
- A Rust path callee that lives outside the repository no longer resolves to a
  repository item of the same last segment (#393). With one `Set::new` in the
  repository, `Vec::new`, `String::new` and `io::BufWriter::new` each got a
  `unique-match` edge to it; such a call is now open with the reason
  `external_callee`.
- A file a crate root reaches through a `#[path]` that climbs out of the
  target's directory is part of that target (#393). dy-wcet's `src/lib.rs`
  declares `#[cfg(kani)] #[path = "../kani/response_bounds.rs"] mod proofs;`,
  so the harness file is in the library under the `cfg(kani)` gate; it was
  reported in `outside_build_targets` because `src/../kani/response_bounds.rs`
  was never folded to `kani/response_bounds.rs`, and no declaration was read
  for files outside a target directory. The file now carries the gate `kani`,
  its module path and its owning target.
- A C call to a function defined in another file resolves to that definition
  (#400). The header prototype the call goes through was emitted as a
  `Function` too, so the call saw two candidates and stayed open as
  `ambiguous_candidates`; in FreeRTOS, `pvPortMalloc` resolved only from its
  own file. `Function` and `Method` now carry `body_kind` (`body`, `prototype`,
  or `macro` for a function-like `#define`) and `linkage` (`internal` for a
  function its file declares `static`, including a later definition that does
  not repeat the keyword, C11 §6.2.2p4). Before any evidence is weighed the
  resolver drops every prototype and every `static` function of another `.c`
  file; a `static` in a header stays visible to the files that include it, and
  a file that declares the name `static` never reaches an external namesake,
  even when its own definition is not in the graph. A
  name the repository only declares stays open as
  `not_found`/`declaration_only`, a `static` of another file as
  `declined_by_scope`/`file_local`. A function-like macro and a body of one
  name, like several bodies of one name (FreeRTOS `heap_1.c` to `heap_5.c`),
  stay ambiguous: only the build decides which one exists. C only: the
  columns are written by the flat C walker, the one language row with a
  C-family table; C++ and Objective-C files are parsed as before (a `.h`
  parsed as C, see #399, is C here too). On
  FreeRTOS-Kernel dbf7055 (static index), resolved call sites go from 3440 to
  3820 of 8574, and no call reaches a `static` of another `.c` file. **A graph written by an earlier build needs one full
  reindex**: an incremental refresh, a bootstrap fill and an artifact import
  over it are refused with "full reindex required" (a `body_kind_form` marker
  row, written last by a full index, as for #354). Reads are unaffected: a
  graph without the columns resolves as before.

## [0.14.0] - 2026-09-26

This is a minor release. The resolver now types a Rust receiver from what the
code names (the live binding, the written path, the `use` that brings the type
in, a constructor, the return type of `Type::assoc`) and declines when that is
not provable, so fewer calls resolve to a homonym. `#[cfg]` twins get their own
nodes and are selected by the default build profile, across files and through
`cfg_attr(path)`. `get_impact` tells production callers from test, bench and
example callers. A graph written by an earlier version needs one full reindex
before an incremental refresh or a bootstrap fill: the tools refuse otherwise
and say so, and a full reindex through `index_codebase` or `analyze_codebase`
works because it removes the old graph first.

### Fixed

- A receiver whose type the caller's module names through a `use` resolves to
  the owner that `use` names (#380, #373). `use b::Set;` next to an inline
  `mod a { struct Set }` of the same file resolved `s.m()` to `a::Set::m`
  through the same-file preference; the one-segment hint (`Set`, `S` for
  `use b::Set as S`) is now read as the path of the `use` of the caller's
  module, from that module, with no same-file preference, for a type written
  at the binding, in `Type::assoc(..)` or in a constructor. A return type keeps
  its own rules, since it is named in the module of its function. An exact path
  (`crate::Set`, `super::..`, `<lib>::Set`, or one read from a `use`) now
  follows the `use` declarations of the module it ends in: `pub use task::Set;`
  at the root makes `crate::Set` and `fx::Set` the type of `task`, a glob adds
  its path beside the definition, and `pub use ext::Set;` leads to a crate the
  repository does not hold, so a library module's `use crate::Set;` (on a
  binding or a return type) no longer reaches an unrelated `Set` of the
  repository. The name is read in Rust's order, from the caller's module
  outwards: a type the module defines keeps the lookup by name; one explicit
  `use` gives its path; two distinct explicit `use`s (two `#[cfg]` arms)
  decline; only `use super::*` globs read the parent module the same way; other
  globs (`use b::*;`) give `b::Set` when exactly one glob has a candidate and
  decline when two do; when none does, the lookup by name is kept only if
  every glob reads a module of the repository, and a glob of a crate outside
  it (`use ext::*;`, which may give the name) declines (a tree without Cargo
  facts keeps the lookup by name). `super::`
  and `self::` are read from the caller's module, file module included:
  `super::Set` in `src/a.rs` names the root's `Set`, and `self::b::Set` names
  one module, not every module ending in `b`. A tree without Cargo facts keeps
  its old lookup when a `use` starts with a name that may be a crate. `CRATE_EVIDENCE_FORM` goes to 4, so a
  graph needs one full reindex before an incremental refresh. Not covered:
  `use` inside a function body (not indexed), `#[path]` layouts.

- Twin items spread over two files that one `mod` declaration picks between are
  now recognised as twins (#366, part B). `#[cfg(unix)] #[path = "unix.rs"] mod
  imp;` next to `#[cfg(windows)] #[path = "windows.rs"] mod imp;` gives two items
  whose ids share only their name, so a call to `imp::pick()` was a bare
  ambiguity with no reason. The module walk now gives every Rust file the gate
  and the logical module path of the `mod` declarations that lead to it, and
  follows `cfg_attr(pred, path = "..")` as an alternative path under `pred`
  (a nested `cfg_attr` counts as undecided); the declaration's own `#[path]` or
  default-name file then exists only when no such `pred` holds, so a
  single-sided `#[cfg_attr(feature = "x", path = "x.rs")] mod imp;` makes
  `imp.rs` and `x.rs` twins under `not(feature = "x")` and `feature = "x"`. Three `File` columns carry these
  facts: `cfg_gate`, `module_path` and `cfg_active`, rewritten on every index
  pass, full or incremental. Two candidates whose files carry a gate and the same
  module path are twins; a call to them resolves to the file the default
  features compile (`cfg-selected`, 0.85), or stays open with the reason
  `cfg_twins` when the build does not decide (`unix` against `windows`). A
  caller inside a gated file reaches the twin under its own file's gate. The
  file gate is never folded into an item's `cfg_active`, so same-file twins
  inside a `cfg(unix)` file are still decided by their own gates. Two
  differently named gated modules are not twins. A file reached in more than one
  way keeps no module path, so its items stay an ordinary ambiguity. The
  language-server reset of part A also scans the rows into the items of a gated
  or compiled-out file, whose ids carry no gate, so a stale `lsp-definition` row
  into the compiled-out twin FILE is deleted and its site decided again. Not
  covered: a `#[path]` file
  that is not a `mod.rs` still resolves its own nested `mod` declarations from a
  directory named after its stem. A graph written before the columns reads
  `''`, which behaves as before this change.

- The language-server pass no longer records a call against a `#[cfg]` twin
  the build compiles out (#366, part A). The server answers from its own cfg
  set, so a site could get an `lsp-definition` row to one twin next to the
  `cfg-selected` row the resolver writes to the other. Both passes now read
  one verdict (the caller's own gate first, then the default-feature
  `cfg_active`): a definition in a twin that verdict rules out gets no row and
  the site keeps the reason `cfg_twins`; a twin the verdict leaves undecided is
  kept, because the server's cfg decided it. `resolve_graph` also deletes the
  `lsp-definition` rows an earlier run wrote to a twin that is now compiled
  out, caller-level and per-site, and reopens those sites, so an edit of
  `Cargo.toml` features cannot leave a site with rows to two twins. Rows of
  other methods, and rows to nodes that are not twins, are untouched. Not
  covered yet (part B): twins in different files, files selected by
  `#[cfg_attr(.., path = ..)]`, and a module gate inherited from a `mod`
  declaration in another file.
- A receiver typed by a path written with more than one segment resolves to
  the owner that path names (#368). The static pass kept only the last segment
  (`let s = b::Set::new();` reached the resolver as `Set`), so a file that also
  defines `a::Set` got an edge to `a::Set::m` through the same-file preference.
  The hint now keeps the path as written (`CallSite.receiver_hint` holds
  `b::Set`) and the resolver keeps only a method whose owner the path names:
  `crate::R` from the root of the caller's crate, `self::R` like `R`,
  `super::R` from the parent of the caller's inline module, `<lib>::R` from the
  root of that library of the repository, and any other path as a suffix of
  the owner's module path within the caller's crate. The module path of an
  owner is the one its file's location gives (`src/a.rs` and `src/a/mod.rs`
  are `a`, `lib.rs`, `main.rs` and every target entry file are the root),
  followed by its inline modules. When several owners match, the call is
  ambiguous: no same-file preference applies to a written path. Paths that do
  not resolve (a `super` from the root of a file, a `#[path]` layout, a module
  re-exported by `pub use`, a module of another crate reached by a relative
  path) give no edge: those edges are lost, none is made wrong. A one-segment
  hint (`Set`, including one imported by `use b::Set;`) keeps today's
  behaviour: the case of a `use`-imported name next to a namesake in the same
  file is #380. Graphs written before this change carry last-segment hints, so
  the crate evidence form goes to 3 and an incremental refresh, a bootstrap
  fill or an artifact import asks for one full reindex.
- `index_status` reads through the cache's handle like the other read tools
  (#379). It only reads (its counts and its `#[cfg]` twin summary are MATCH
  queries), yet it opened the graph exclusively, and since #352 an exclusive
  open releases the cached read handle first: every status call evicted the
  read cache, and a call made while a running request held the handle was
  refused with `graph_handle_in_use`. It is no longer refusable and no longer
  in the list of tools whose schema documents the refusal. A total that
  cannot be read is still an error, never zeros (#361), and a missing graph
  path is an error that creates nothing.
- A receiver bound by `let x = Type::assoc(..)` is typed as `Type` only when
  `assoc` returns it (#370). The static pass read the type off the written
  path, so `let o = Opt::new(); o.m()` got an edge to `Opt::m` at 0.87 even when
  `new` returns `Option<Opt>`, `Result<Opt, E>`, `Box<Opt>`, `impl Trait` or
  another type. The parser now records the associated function beside the hint
  (`receiver_hint_via = "assoc:new"`) and the resolver keeps a candidate only
  when that function of the candidate's type declares `Self`, the type or the
  type with generic arguments as its return type, or when it is a variant of
  the candidate enum (`Response::Refused(..)` builds a `Response`). The type and
  its impl may sit in another file than the call: the check reads the declared
  return type the graph already stores. When the type's impl blocks are split
  over several files, a function found in another file than the type is not
  seen, and the call does not resolve (lost, not wrong). `#[cfg]` twins of the function must all agree. What no longer
  resolves: a `Box<Type>` constructor (its method calls go through `Deref`, so
  the edge was right; it is lost, not made wrong), a constructor inherited from
  a trait, a derive or a macro, and one with no declared return type in the
  graph. `Gen::<u8>::new()` and `Self::new()` still give no hint, as before. `?`,
  `.unwrap()` and `.expect(..)` stay outside the receiver hint. On dy-wcet
  v4.1.6 the 101 `TaskSet::response_of` sites resolve as before (99, none to a
  wrong target) and the 403 rows of the `receiver-local-binding` tier are
  unchanged. A graph written before this change holds hints no pass checked, so
  the crate evidence form goes to 2: an incremental refresh, a bootstrap fill
  and an artifact import of such a graph are refused until one full reindex
  (`index_codebase` with `full: true`), which rebuilds it.
- A graph whose totals cannot be read is no longer reported as an empty one
  (#361), and the note on the handle refusal says what each tool has already
  written when it arrives (#363). `index_status` read its counts through a
  helper that turned any failure into zeros, so while a running request held
  the graph's handle it answered `status: ok` with `node_count`, `edge_count`
  and `call_site_target_count` at 0. It now fails with the reason when the
  counts cannot be read (#379 then made it read through the cache, so a
  held handle no longer refuses it); the bootstrap responses of `index_codebase` report
  `counts_unavailable` with the reason instead of zeros, and the incremental
  export skips the artifact rather than record zero totals in it. The note
  appended to the schema of the tools that can be refused said that nothing
  was written: that holds for the eight tools that open the graph once,
  before any write, but `analyze_codebase` can be refused when its resolve
  stage opens the graph (the graph is then indexed but unresolved) or at its
  final LSP check (after every stage wrote), and `lsp_resolve` when it
  reopens the graph to count its rows; each now says so. The list of those
  tools was kept by hand; a test now holds
  a handle on a real graph, calls every graph tool through the dispatch table
  and requires the tools that return the refusal to be exactly the listed
  ones. That test found `ingest_traces` writing its `OBSERVED_CALLS` edges
  through the read cache's shared handle, the one a running request may hold,
  instead of the guarded open every other write tool uses, so it was never
  refused. It now opens the graph like the other write tools and is refused
  while another request holds the handle. The read cache's open is the only
  other open that does not release the cache, and every tool that uses it
  only reads. The probed tools are those whose input schema names or builds a
  graph, read from the registry, so a new graph tool without probe arguments
  fails the test instead of being skipped; the list and each tool's note are
  one table.
- `get_impact` points at the call sites that sit outside every compiled Cargo
  target even when the symbol has resolved callers (#318). The entry of
  `next_steps` that names them was only reached when `callers` was empty, so on
  dy-wcet `Response::meets`, which has library callers and four sites in the
  Kani harness `kani/response_bounds.rs`, it never appeared. It now appears
  whenever `unresolved_callsites_outside_targets` is above 0: it names the
  files, says the language server never loads them, and hands out a read-only
  `query_graph` statement that lists exactly the sites that count covers (the
  same filter), plus `query_graph(graph="missed")` for the file list. When every
  unresolved site is outside the targets, the hint no longer advises running
  the language server again.
- A receiver typed through `use crate::X` in a test, bench, example or binary
  target no longer reaches a library namesake (#357). In such a target, `crate`
  names the target, not the library: a test file whose root re-exports an
  external type (`pub use some_ext::Set;`) and reaches it through
  `use crate::Set;` got an edge to the library's unrelated `Set::answer` at
  0.85, because a `crate::`, `self::` or `super::` import counted as proof the
  type was local and the lookup went by last segment. The parser now records
  the whole path of such an import (`return-type-local-import:crate::Set`; a
  type defined in the module keeps `return-type`), and every index pass records
  each target's entry file, with its crate name for a library, and in
  `File.target_owners` the entries whose module tree reaches each file. For a
  file one of whose targets is not a library, a candidate is kept only when that
  target's own tree defines it, or, for exactly `crate::X`, when the target's
  root imports `X` from a library crate of the repository (then only that
  library's candidates); a re-export of any other path gives no edge, and a file
  reached by several targets must pass for each. A file owned only by library
  targets is resolved as before. **When the Cargo facts are unknown** (no
  `Cargo.toml`, `cargo` missing or failing) **or no target reaches the file,
  the lookup is not restricted**, as before: without cargo there is no
  non-library target to confuse, and declining would lose every `crate::` edge
  of a cargo-less tree. Not covered: a library root that re-exports an external
  type (#373), and a type re-exported more than one module away from the
  target's root, which declines. Graphs written before need the full reindex
  described for #358.
- A receiver typed through `use <crate>::X` is decided from the Cargo facts of
  the latest index pass (#358). The parser marks such a hint
  `return-type-import:<crate>`, and the indexer used to rewrite an accepted mark
  into a plain `return-type`, which no later run could check again: after a
  crate rename, an incremental pass kept the edge of every file it did not
  reparse, while a fresh full index of the same tree declined it, so the graph
  depended on the order of the runs. The mark now stays as written; every index
  pass, full or incremental, records the workspace's library crate names in a
  `GraphMarker` row (`crate_evidence`), and the resolver accepts the hint only
  when its crate is among the names recorded by the latest pass. Each
  `resolve_graph` first deletes every row of the `receiver-return-type` tier and
  opens its call sites again (rows of every other tier are untouched), so each
  site is decided again from the current facts. The language-server pass still
  resolves a site the static pass declined, from rust-analyzer's own
  definition, as it does for any open site. No Cargo facts (no `Cargo.toml`,
  `cargo` missing) still means no crate name, so such a hint is declined, as
  before. **A graph written by an earlier build needs one full reindex**: an
  incremental refresh, a bootstrap fill, an artifact import and a library full
  index over it are refused with "full reindex required" (a `crate_evidence_form`
  marker row, written last by a full index, as for #354), since an earlier pass
  may have rewritten a hint as accepted. Reads are unaffected.
- `scripts/check_moved_fn_bodies.py`, the proof that a code move changed no
  function body, could pass a change it should catch (#362). It now fails with
  exit 2 when either side has no function, so a mistyped ref or path no longer
  compares nothing with nothing and passes. The compared text of a function
  starts at its outer attributes and doc comments and includes its visibility
  and qualifiers, so dropping `#[test]` or changing `#[should_panic(..)]`,
  `#[cfg(..)]`, `///` or `pub(crate)` is reported. Whitespace is collapsed
  outside literals only: string, raw string (`r#".."#`, any number of `#`),
  byte string and char literals are compared byte for byte, and the scanner
  reads raw strings, nested block comments and char literals such as `'\''`
  while leaving lifetimes such as `'a` alone. CI now also runs the script end
  to end on a fixture pair kept in `scripts/tests/fixtures/moved_fn_bodies`: a
  pure move must pass and a copy without its `#[should_panic]` and with one
  space removed inside a string literal must fail; the script before this
  change passed that copy; the step requires exit 1 exactly, so a broken
  fixture path (exit 2) cannot pass for a caught change. A `;` inside an array
  type of a signature (`[u8; 4]`) no longer ends the declaration early, which
  let a changed body pass. On the real split of `src/graph_cache.rs` in #352
  (commit `560bc83`) the hardened script still exits 0, 16 functions on each
  side.
- The benchmark no longer carries a label for a deleted file, and a label that
  names a deleted path now fails `cargo test` (#359). Label q9 of the
  `rust-self` corpus queried `security_gates.rs`, which #262 split into
  `security_gates/mod.rs` and `security_gates/gates.rs` on 2026-08-25; the
  harness refused every full run with exit 3 since then. The label is replaced
  by one label per new file, each re-derived from the file's `use` statements
  and checked against the imports a fresh index reports (they agree). The
  staleness guard of #132 only ran inside a full benchmark run; a unit test of
  the benchmark crate now loads every corpus under `benches/corpora` and
  asserts that every source path and fixture path a label names exists. The
  guard also read only `.rs` paths out of queries, so the `f.path = 'app.ts'`
  labels of the TypeScript corpus were never checked; it now reads the
  extensions of the languages the corpora cover (Rust, TypeScript,
  JavaScript, Python, Go, Kotlin), and it flags an absolute path, which
  passes only on the machine that wrote it. Measured with `bench_end_result
  --all` on the same server binary, before and after: exit 3 (stale label)
  becomes exit 1 (score below target), the aggregate goes from 0.747 to 0.753,
  `rust-self` from 0.613 to 0.624 (its q9 from 0.672 to 0.793) and
  `typescript-small` stays at 0.881. The gap to the 0.85 target remains and is
  the subject of #214.
- A call that names a type gets a per-site row (#356). A call to a tuple-struct
  constructor such as `Tier(1)`, or a class instantiation, was marked
  `is_resolved` and had its symbol-level `Uses_Function_Struct` or
  `Uses_Method_Struct` edge, but no row in any `Calls_CallSite_*` table, because
  none targeted a Struct: a consumer that counts per-site rows to measure
  resolution undercounted those sites, and a purge could not reopen them. The
  new table `Calls_CallSite_Struct` holds the row, written by the static resolver
  and by the language-server pass beside the symbol-level edge, which stays as it
  is. `edge_count` does not move (a per-site table counts in
  `call_site_target_count`, by the shape rule of #338), and the table list of
  the purge is derived from `REL_TABLES`, so a constructor site whose struct file
  is deleted is reopened; the accepted gap noted in #353 stays open only for macro
  sites and for language-server sites that point at a Trait or an Enum.
  `get_impact` on a Struct lists the functions and methods that construct it
  under `users`. A graph written by an earlier build gets the table when it is
  opened for an incremental refresh, a bootstrap fill, `resolve_graph` or
  `lsp_resolve`, empty, and the next resolve pass backfills every row: no
  reparse, no marker, no full reindex. A qualified call whose qualifier is
  `Self`, or names only enums and type aliases (`Kind::A(1)`, `type K = Kind;
  K::A(1)`), no longer resolves to a struct `A` found by name elsewhere: it
  builds a variant, which the index does not hold, and the by-name lookup used to
  take it for a lone struct (an edge that already existed in the graph, now
  refused). A qualifier that also names a module, a struct or a trait keeps the
  lookup open. `Self` is not resolved to the enclosing impl type. Not covered: a
  call that resolves to an Enum, a Trait or a TypeAlias still has no per-site
  row; a variant brought in with `use Kind::*` and called bare, and a type alias
  or enum renamed by `use x as K`, are not told from a struct; an incremental
  refresh or a bootstrap fill creates the table but does not resolve, so its
  rows appear at the next `resolve_graph`.

- A receiver that spells its own type is typed statically (#355). The static
  resolver typed a receiver bound by `let t = Type::new(..)` but not a tuple
  constructor `Tier(1)`, a struct literal `Named { n: 3 }`, or a receiver written
  in place (`Tier(1).join(..)`, `Tier::new(1).join(..)`, `Named { n: 3 }.get()`),
  although the type is in the expression; `lsp_resolve` resolved them all. The
  parser now reads the type off the expression, as a third source tried after
  the binding and the return type of a free function. A tuple constructor or a
  struct literal, bound by one untyped `let` or written in place, resolves at
  `receiver-local-binding` (0.87). `Type::assoc(..)` written in place resolves at
  `receiver-return-type` (0.85), only when the file holds exactly one inherent
  impl of the type with exactly one function of that name, not `async`, declared
  to return `Self` or the type. For an in-place receiver the resolver reads the
  method name after the last dot of the callee text, and only when the hint
  comes from this source. Everything here declines on doubt: the type must be
  defined once in the file, in a scope the call sees (the caller's module, an
  enclosing block, or the parent module through `use super::*;`), with no type
  parameters, and with no function, `const`, `static`, alias, `use`, local
  binding or macro that may bind the same name. A struct reached only through a
  `use`, a path before the name, `Self`, an enum variant, a turbofish, a trait
  impl, an impl in another file, or an associated function returning
  `Option<Self>`, `Result<Self, _>`, `Box<Self>` or another type gives no hint.
  For this source the resolver keeps a candidate only when it is a `Method` whose
  owner, the qualified name before the last `::`, is a `Struct` or `Enum` defined
  in the caller's own file, because the hint is the last path segment (#368): a
  namesake type in another file, a `trait Tier { fn join }` or a `mod Tier` of
  the same file, and an `impl other::Tier` are never candidates. The price is
  recall: an impl in a module other than the one that defines the type, an impl
  in another file, and a `union` are not resolved by this source (the language
  server still resolves them). The method of a trait implemented for the struct
  in the same file is a method of that struct and resolves. Two structs of the
  name in one file decline in the parser. A site of these shapes had no hint before, and its callee text (`t.join`, `Tier(1).join`, `Tier::new(1).join`) names no entry by
  name, so the by-name path had no target to give it. A hint that finds no
  candidate ends the resolution of the site, as for every other hint. Inside a macro argument (`assert_eq!(Tier(1).join(..), 3)`) the scan
  rebuilds `(1).join` from the token tree and finds no receiver, so those sites
  stay unresolved. `let t = Tier::new(..)` is unchanged (its type is still taken
  from the path alone, #370). Files that did not change keep the empty hint they
  were indexed with until a full reindex, because an incremental refresh is keyed
  on the content hash: edges are missing on them, none is wrong.
- `get_impact` tells production callers from test, bench and example callers
  (#354). Until now the list held every caller of a function in one list and
  `callers_total` counted them all, so on a well-tested function most of the
  number was test code. Each caller now carries a `context`: `production`,
  `test`, `bench`, `example`, `proof`, or `unknown`. Two facts decide, and a
  caller is non-production when either says so. The source: a function is `test`
  code when it has a test attribute (`#[test]`, `#[rstest]`, `#[test_case]`,
  `#[wasm_bindgen_test]`, or the `test` macro of `tokio`, `async_std`,
  `actix_rt`, `actix_web`, `sqlx`, `test_log`, `futures_test` or `smol_potat`,
  with or without arguments; a `#[other::test]` from a crate not in that list
  stays unmarked, because calling production code a test would hide its callers)
  or when a `#[cfg]` that reaches it requires
  `cfg(test)` (an item, `mod`, `impl` or `fn` under `#[cfg(test)]`, an inner
  `#![cfg(test)]`, `cfg(all(test, ..))`); `#[bench]` marks `bench`,
  `#[kani::proof]` marks `proof`; a function nested in one of those belongs to
  it. `cfg(any(test, ..))`, `cfg(not(test))` and `cfg_attr(test, ..)` decide
  nothing. The Cargo package: from `cargo metadata` and the module tree, a file
  is `test`, `bench` or `example` when it is reached only from `tests/`,
  `benches/` or `examples/` targets and the modules they declare, or only through
  a `#[cfg(test)] mod x;`; it is `production` when a lib, bin or build target
  reaches it, and any production path wins. A file called `tests.rs` that
  `lib.rs` declares as a plain `mod tests;` is production: no name is guessed.
  Nothing is decided by reachability, so a helper that production and test code
  both call keeps the context of where it lives. The answer adds
  `callers_by_context` (a count per context), `callers_production_total` and
  `dependents_production_total`, and `code_context_basis` (`cargo+source`,
  `source_only` when there is no Cargo map, `absent` on a graph without the
  columns). `callers`, `callers_total`, `dependents_total` and `counts` keep their
  meaning and still count every caller; the tabular projection of every section
  gains a last column, `context`, null outside `callers`. `unknown` (nothing
  decided: a Python or TypeScript caller, a Rust file no target reaches, a
  `kani/` directory outside every target) counts as production in
  `callers_production_total`, so the count only shrinks when a caller is proven
  non-production, never on missing evidence. The reproduction of the issue
  (`fx2b`) now gives `callers_total: 7`, `callers_production_total: 1`.
  `entry_kind` now also marks `#[tokio::test]` and the other test attributes
  (with or without arguments), so those functions are entry points of the test
  processes like a plain `#[test]`; helpers keep an empty `entry_kind`. The
  graph gains `Function.code_context`, `Method.code_context` and
  `File.target_context`, and a `code_context_form` marker row written last by a
  full index. **A graph written by an earlier build needs a full reindex before
  an incremental refresh or a bootstrap fill** (the tool says so and refuses),
  because an unchanged file would keep an empty `code_context`; `get_impact` on
  such a graph still answers, with `code_context_basis: "absent"` and every
  caller `unknown`. `File.target_context` is rewritten on every index pass, so
  a `Cargo.toml` edit that adds a test target changes it without touching a
  file. `#[cfg(test)]` modules declared inline inside another inline module are
  not followed for the file class (the source still marks their functions).
  Limits: a file that lib code pulls in through `include!` or `cfg_if!` and
  that a `tests/` file also loads with `#[path]` is classed as test, because
  the lib path is not followed, so its production callers would be counted as
  non-production; the module walk follows `mod x;` declarations only. Each
  caller now carries a `context` string, so a byte-capped page of `callers`
  holds fewer callers than before; the totals and `next_offset` are computed
  before the cap and stay correct. An incremental pass over no Rust file
  clears `File.target_context`, and every caller then reads as `unknown`,
  which counts as production.
- A receiver name bound more than once in a function is typed through the
  binding that is live at the call (#350). `let s = Set::new(); ..; let s =
  Set::new(); s.answer(3)` was left unresolved by the static pass even when
  every binding had the same type, because a name bound twice was declined
  wherever it was used. The live binding is the one whose scope holds the call
  and whose binding point ends before the call starts, the latest such point
  winning: a `let` reaches the rest of its block, a function or closure
  parameter its body, a `for` pattern its loop body (not the iterated value),
  an `if let` or `while let` pattern the rest of its condition and its
  consequence or body (never the `else`), a match arm pattern its arm. On the
  local clone of `dy-wcet` v4.1.2 (the crate of the issue, whose file is
  `tests/adversarial.rs`) the three `response_of` sites of the function that
  binds `s` three times go from unresolved to resolved, each to
  `TaskSet::response_of`, and no `response_of` site of the crate has another
  target. The tiers and their confidences are unchanged (0.87 for a receiver
  typed by a constructor or a written type, 0.85 through a return type),
  chosen by how the live binding gets its type. Nothing is guessed: no hint
  when no binding reaches the call, when the live binding has no type (a
  closure parameter without a type, a destructuring pattern, a `for`, `match`
  or `if let` pattern, a `let` that is not a constructor call), when a
  binding has a form outside that list, or when a macro or an item (`const`,
  `static`, `use`) may bind the name; a name used in a match guard is still
  declined. The path of a name bound once is unchanged. The change is in the
  parser, so an incremental refresh, which is keyed on the content hash of a
  file, keeps the old empty hints of files that did not change until a full
  reindex: edges are missing there, none is wrong.

- A call to twins of one item under mutually exclusive `#[cfg]` gates is
  resolved to the twin the build compiles when the build decides it (#353,
  second of two changes). On the reproduction of the issue (`fast` off by
  default) the call from `caller` now has one edge, to
  `src/lib.rs::pick#cfg(not(feature=fast))`, with
  `resolution_method: "cfg-selected"` at confidence 0.85; the twin under
  `feature = "fast"` has none. Two facts decide, both without guessing. First,
  the caller's own gate: a caller whose id carries a gate (a twin, or an item in
  a twin `mod`, `impl` or `trait`) reaches the twin whose gate it contains, and
  never one it contradicts; a caller under `#[cfg(kani)]` that has no twin has
  no gate in its id and decides nothing. Second, the default features:
  each index pass (full, incremental, bootstrap fill) writes `cfg_active`
  (`active`, `inactive` or `unknown`) on every twin from the features `cargo
  metadata` reports as enabled by default for the package that compiles its
  file. Only `feature = "..."` leaves are decided, so a twin behind `kani`,
  `test`, `unix` or a `target_*` option stays `unknown`; a file reached only
  through a `mod` the default features compile out holds only `inactive` twins;
  no readable `Cargo.toml`, a file two packages compile with different
  features, or an unreadable gate give `unknown`. A twin is chosen only when
  exactly one twin is not ruled out and that one is shown compiled; otherwise
  the site stays open with the reason `cfg_twins`, as in the first change. The
  0.85 is a policy value, not a measurement: it sits below
  `import-scope-lookup` and never above 0.9, because the choice also assumes
  that the build under analysis is the default one. Every resolve first
  deletes the `cfg-selected` rows of the earlier run and reopens their sites,
  so an edit of `Cargo.toml` moves the edge without any file being reparsed.
  `get_impact` and `get_symbol` accept the bare name of a twinned item and
  resolve it to the twin that is `active`, or list the twins; an answer for a
  twin carries `cfg_gate`, `cfg_active` and `cfg_twins`, `get_impact` adds
  `unresolved_callsites_cfg_twins` and is never `exact` for a twin, and
  `index_status` reports `cfg_twins` and lists the twins the default build
  compiles out under `coverage.feature_gated.items`. `cfg_active` belongs to
  the default profile only: `BuildProfile` is where a Kani profile would plug
  in, and none is written. Not covered: twin files chosen by `#[cfg_attr(..,
  path = "..")]`, twins in different files (an ordinary ambiguity), and the
  language-server tier. The language server may still point a site at a twin
  the default build does not compile, and a site that a resolve chose a twin
  for and that the language server also pointed at another twin ends with both
  edges after the next resolve (the reset reopens the site, the language-server
  edge is not removed). Dependency feature unification is not modelled either:
  a caller in crate B into a twin of crate A is judged by A's default features
  while the build of B may enable other features of A, so the chosen twin can be
  the one B's build drops; 0.85 is a policy value, not a measurement. A graph
  written by the first change has no `cfg_active` column: an incremental
  refresh or a bootstrap fill adds it before the nodes are written, its twins
  read as `unknown` until then, and the ids do not change.

- Two Rust items of one name under mutually exclusive `#[cfg]` predicates are
  two nodes, and a call to that name is no longer resolved to either (#353,
  first of two changes). A file with `#[cfg(feature = "fast")] fn pick` and
  `#[cfg(not(feature = "fast"))] fn pick` used to give one `pick` node (the
  first) and an edge at 0.95 from every caller to it, whichever twin the build
  compiles. Now each twin is a node whose id ends in `#cfg(<gate>)` (for
  example `src/lib.rs::pick#cfg(not(feature=fast))`) and carries a new
  `cfg_gate` column. The gate is the item's own `#[cfg]` together with those of
  its enclosing `mod`, `impl`, `trait` and `fn` and the inner `#![cfg]` of its
  file or module, in a canonical order, without comments; `cfg_attr` is not
  expanded. Only items that collide in one file are renamed. The parse output of
  a file without twins is unchanged. A check that is run by hand shows it:
  `python3 scripts/check_parse_identity.py` fingerprints the 406 Rust files of
  `src/`, `tests/` and `crates/` with the parser of main and with this one and
  finds no difference; `--mutate` alters one file and makes it fail. An earlier
  ad hoc run also walked `benches/`, `benchmarks/`, `fuzz/` and `scripts/` and
  counted 424; the script fixes the corpus so the number is reproducible. It is
  not part of CI, because it needs a worktree of the base ref and two builds. A
  unit test shows that the twin logic does nothing on those files. What does change for every graph is that each node of
  ten tables gains the `cfg_gate` column, empty unless the node is a twin, and a
  `GraphMarker` table records the version of the canonical form of the gates.
  A call whose candidates are all twins of one
  item gets no edge and the reason `cfg_twins` on its call site, and so does
  every other edge that a name lookup would have pointed at the first twin
  (`Implements`, `Uses`); an `impl` for a twin type owns its methods only when
  its own gate is exactly the gate of one twin. A graph indexed before this
  change has already lost its twins, and one with the columns but no current
  marker names them by an older form, so an incremental refresh of it, an
  artifact import and a re-index over its directory ask for a full reindex
  (`index_codebase` with `full: true`). A call site whose resolution edge the incremental purge takes away (its
  target file deleted, renamed or rewritten without the target) is now reopened
  by the purge itself, in the same refresh; a site with no edge but a legitimate
  resolution (a tuple-struct constructor call, a macro or language-server site)
  keeps its flag. Choosing the twin the build compiles
  is left to the second change.

- A graph queried before `lsp_resolve` no longer loses the rows the pass writes
  (#352). The read cache keeps a graph handle open between requests, and a
  write tool opened its own handle to the same graph in the same process.
  LadybugDB gives each handle its own view: closing one runs a checkpoint of
  that handle's state (`Database::~Database`, lbug 0.20.4), so the handle that
  closes later writes its view over what the other one committed. So
  `lsp_resolve` answered `completed`, and the cache's next refresh or the end of
  the session removed its edges and per-site rows while every `is_resolved` flag
  stayed true. Every open, rewrite or removal of a graph, and the artifact
  import, now releases the cached handle for that graph first, whatever the
  spelling of its path; if a running request still holds that handle the open is
  refused with `graph_handle_in_use` naming the graph, and a release that finds
  the cache busy fails with `graph_cache_busy`. `lsp_resolve` and the LSP phase
  of `analyze_codebase` then close their handle, reopen the graph and count the
  `lsp-definition` rows again: `lsp_resolve` returns `persisted.lsp_rows` and
  fails with `lsp_rows_not_durable` on a difference, and `analyze_codebase`
  reports `lsp_status.state: failed` with that error. The count itself fails on
  a schema drift instead of reading zero. That check covers a loss that happens
  before the call returns; the release is what stops the later one. The server
  must stay single-threaded for the release to reach the cache, and a test now
  fails if production code starts a thread or joins a pool outside the LSP
  frame reader, wherever it sits relative to a `#[cfg(test)]` block. The two
  refusal codes are documented in the description of the eight tools that open,
  rewrite, remove or import a graph, and the bridge logs a sibling graph it
  skips instead of skipping it silently. `scripts/check_moved_fn_bodies.py`
  checks that a code move changed no function body.

## [0.13.0] — Per-site call rows, one edge count, one target per macro call

This is a minor release: the graph gains a column (`CallSite.macro_arg_shape`), the
responses gain fields (`call_site_target_count`, `analyze_codebase.graph`,
`macro_sites_count`, `row_limit`), and `edge_count` is now defined without the
per-site rows, so it reads lower than 0.12.0 on the same code.

### Fixed

- The per-site call tables are now written (#335). `Calls_CallSite_Function`,
  `Calls_CallSite_Method` and `Calls_CallSite_StdlibSymbol` were declared in the
  schema but no writer existed, so a resolved `CallSite` had `is_resolved = true`
  and no row naming its target. The static resolver, the macro-expansion pass and
  the language-server pass now each write the per-site row beside the
  definition-level `Calls_*` edge, with the same confidence and method. These
  rows restate a resolution and are not counted in `resolve.total_edges`.
  `get_context` leaves them out of `calls` and `called_by`, and a macro call site
  that resolved now has `is_resolved` set. A bare call in Python is now resolved
  by Python's scoping and never to a method (a module function that shares a
  name with a method was dropped as ambiguous, and a call whose only same-named
  symbol was a method got a false edge). The accuracy scorer counts a resolution
  once, against the symbol-level edge.
- `query_graph` now reports `truncated: true` when the row bound cut a result
  (#334). A query with no `LIMIT` ran with `LIMIT 500` and returned 500 rows with
  `total_count: 500` and `truncated: false`; only `limit_injected` hinted at the
  cut, and no offset could reach row 501. The injected bound now reads one probe
  row past the window, so a continuing result is reported and `next_offset` is
  the end of the window. The response carries `row_limit: 500` whenever the bound
  was injected, and `total_count` is a lower bound in that case.
- A macro call site now gets the one target its expansion calls, or none (#339, #342).
  The macro layer wrote every target of an expansion as a call, whatever the
  receiver: `write!` on a `fmt::Formatter` also got `io::Write::write_fmt`,
  `writeln!` on a `BufWriter` also got `fmt::Write::write_fmt`, and `vec![0; n]`
  got `Vec::new`, `Vec::push` and `Vec::with_capacity`, all at 0.85 on a site
  marked resolved. `write!` and `writeln!` are now decided by the declared type
  of their first argument, placed in the scope of the file that holds the site
  (confidence 0.8, method `macro-expansion-receiver-type`). A type defined in the
  file, or imported from a path that is not std or core (tokio `File`, futures
  `Sink`), is never the std one; a name imported from std or core, or written as
  a std path (`std::fs::File`, `fmt::Formatter` with `use std::fmt`), is; an
  alias resolves through its original path; a prelude name (`String`, `Vec`) is
  std unless the file redefines it. A `Formatter` defined in one file does not
  affect a std `Formatter` in another. Everything else is undetermined: a field,
  `impl Trait`, `dyn Trait`, a generic parameter, a local with no declared type
  or whose initialiser is not a constructor call of its own type,
  a name that nothing in the file places, a name that two `use` items bind to
  different origins, and a destination whose function body holds a `use`
  mentioning its type. The write traits a file imports do not decide anything:
  what is in scope says what the file may call, not what the destination is, and
  no class of sites makes that guess right by construction. A local built by
  `T::new(..)`, `T::create(..)`, `T::open(..)`, `T::with_capacity(..)` or
  `T::connect(..)` takes the type `T`, also through `?`, `.unwrap()` and
  `.expect(..)`, which return the value the constructor makes; any other
  wrapper, `x.map(..)` for one, does not. `vec![]` is
  `Vec::new` and `vec![x; n]` is `vec::from_elem`; a `vec![a, b]` list has no
  stable target. A site with no determined target gets no edge and no per-site
  row, stays unresolved and is reported as `destination type not determined` or
  `callee depends on the arguments of the macro` or
  `expansion calls compiler internals whose paths change between versions`.
  Every resolve first deletes the
  macro-expansion rows of earlier runs, so a graph written by an older build is
  corrected on its next resolve. Macro sites are no longer sent to the language
  server, which answered with the macro's own definition; `lsp_resolve` and
  `lsp_status` report them as `macro_sites_count`. The CallSite table gains a
  `macro_arg_shape` column. Only Rust sites are macros: Ruby keeps the `!` of
  `user.save!` in its callee name, and the plain call phase, the reset and the
  language server query no longer take such a call for a Rust macro. A graph
  indexed before this change stores the last segment of the type only: its
  qualified destinations such as `fmt::Formatter` lose their edge until the next
  index, and a bare name can still be placed wrongly, for example a `File` read
  as std because the file imports `std::fs::File`, when the source wrote
  `tokio::fs::File` in full. Re-index to get the qualified type.
- The Rust macro table names only a callee that every form of the macro reaches
  (#344, #346). `println!` and `eprintln!` also listed `Arguments::new_v1`, an
  internal the compiler no longer emits, and `assert!`, `debug_assert!`,
  `panic!`, `todo!`, `unimplemented!` and `unreachable!` listed one
  `core::panicking` function although the callee is `panic` or `panic_fmt` by
  the arguments and the edition. Each callee was compared with the expansion of
  rustc 1.93 to 1.98 and the std source of 1.95. `new_v1` is gone. The six
  macros whose callee depends on the arguments have no target: a site of one is
  an unresolved reference with the reason "callee depends on the arguments of
  the macro", not a resolved edge to a guess. The list form of `vec!` keeps no
  target, now with its own reason, "expansion calls compiler internals whose
  paths change between versions". The four comparison asserts keep
  `assert_failed`, which every form calls, and `debug_assert_ne!` gains its
  entry. `resolution_rate` can move either way on the same code. It goes down
  where a site that used to be resolved to a guess is now reported unresolved:
  `panic!`, `todo!`, `unimplemented!`, `unreachable!`, `assert!`,
  `debug_assert!`, a `write!` or `writeln!` whose destination type is not
  determined, and a list `vec!`. It goes up where a macro that calls nothing
  leaves the count (#345 below). The next resolve also deletes the
  `StdlibSymbol` nodes that the purge of old macro rows leaves with no
  relationship, so a graph written by an older build loses `new_v1` and the
  old `panic` node; a node any edge still uses stays.
- A macro that calls nothing is no longer an unresolved reference (#345, #346).
  `matches!`, `include_str!`, `include_bytes!`, `concat!`, `stringify!`, `env!`,
  `option_env!`, `cfg!`, `line!`, `file!`, `column!` and `module_path!` expand to
  a `match` or a literal. Their sites had no table entry and counted against
  `resolution_rate`. They are now in neither `total_refs` nor `unresolved`, get
  no edge, keep `is_resolved = false`, and are reported as `no_call_macro_sites`
  in the `resolve_graph` result and the `analyze_codebase` `resolve` block. They
  no longer count in `lsp_status.macro_sites_count`. A call written inside the
  arguments (`matches!(f(x), ..)`) is still a call site of the enclosing function.
- `edge_count` no longer counts the per-call-site rows (#338, #341). Since #335 filled
  the `Calls_CallSite_*` tables, `index_status.edge_count` summed them and grew
  by about 3 percent with no new call in the code, while `analyze_codebase`
  reported an `index.edge_count` taken before resolve ran, so one graph gave two
  different totals. An edge is now a relationship row that states a fact of its
  own; the per-site rows restate a resolution the symbol-level `Calls_*` edge
  already records and are reported as their own figure, `call_site_target_count`,
  beside `node_count` and `edge_count` in `index_status`, `analyze_codebase` and
  the history export. `analyze_codebase` gains a `graph` block read after the
  last phase, so it agrees with `index_status`; its `index` block stays the
  snapshot taken at the end of indexing. On a graph written after #335,
  `edge_count` is lower than the value 0.12.0 reported by the number of
  per-site rows. `resolve.total_edges` keeps its name and counts resolved
  references. An artifact sidecar exported before this change still records the
  old `edge_count`, per-site rows included. A relationship table that cannot be
  queried counts as empty, so on a damaged graph the totals are a floor.
- A bare function call inside macro arguments is now extracted (#328).
  `assert_eq!(helper(1), 2)` produced no `CallSite`, so `get_impact` on `helper`
  missed the test and reported no gap. The macro token-tree reconstruction now
  also matches an identifier directly followed by a `(` group. Look-alikes are
  rejected, each checked against the pinned tree-sitter-rust grammar: a nested
  macro (`vec![..]`), an index or block group, a name after `.` or `::`, an item
  being defined, an attribute body, and keywords that parse as names inside
  macros. A name bound locally and called like a closure inside a macro is
  deliberately not emitted, because the resolver binds a closure call to an
  unrelated top-level function of the same name. Calls headed by `self`,
  `super` or `crate`, and bare turbofish calls, are still not extracted inside
  macros.
- A `fn` declared inside a function body is now indexed (#327). It got no node,
  and its calls were credited to the enclosing function. A nested fn is a
  `Function` named `{enclosing qualified name}::{name}` (for example
  `src/lib.rs::S::m::gcd`), and calls in its body belong to it. This also removes
  a false caller edge: when the file imported a function of the same name, calls
  to the nested one resolved to the import. The resolver now lets an unqualified
  call reach a nested fn only from the function that declares it or one that
  encloses it, as Rust shadowing does, and removes nested fns from every other
  candidate set. A `#[test]` on a nested fn is not an entry point (rustc never
  runs it). Fn-local `impl`, `struct`, `mod` and `const` items are still not
  indexed.
- A receiver bound once and used inside a closure now keeps its
  `receiver_hint` (#329), so `(0..3).map(|i| x.m(i))` resolves statically to
  `T::m` when `x` is bound once by `let x = T::new()`. The scope search stopped
  at the nearest closure, and untyped closure parameters (`|x|`) were not counted
  as bindings, so a closure parameter that shadows an outer name would have
  received a false hint had only the first cause been fixed. A name bound once
  outside a closure and again inside it counts as bound twice and gets no hint.
  Closure parameters such as `i` are no longer emitted as call sites by the
  argument scan, which removes false caller edges to unrelated functions of the
  same name.

### Changed

- The README is rewritten around what this server does, with the operational
  detail moved under `docs/` (#340). The changelog notes for 0.12.0 were
  corrected (#333).

## [0.12.0] — Honest coverage for Rust builds; static receiver-call resolution; read-tool freshness receipt

Minor, not patch: this release adds backward-compatible functionality — new
response fields, new coverage buckets, a new `lsp_status.state` value, static
receiver-call resolution, doc-content search — alongside a large set of
correctness and security fixes. Most of the fixes come from a partner
verification of the server against a real Rust corpus (DYResearch/dy-wcet
@ `1e93ccd`), which found the server answering "exact, 0 callers" and
"`status: ok`" about code it had never resolved or never seen. The common thread:
**an absence of evidence is no longer reported as evidence of absence.**

Two changes an integrator should act on:

- **Re-index graphs built by 0.11.x.** A saved graph without the
  `Function.entry_kind` column (#273) is refused by the incremental, artifact
  import and fill paths with an actionable error; `index_codebase` rebuilds it
  from source. A graph whose freshness sidecars predate `meta.json` schema 3
  reports `graph_freshness.state: "unknown"` until re-indexed (see Security).
- **`get_impact`'s `epistemic: "exact"` is now earned, not defaulted** (#299,
  #316). It requires a coverage record with zero gaps in every bucket and a
  known Cargo target map. Expect `lower-bound` more often, each time with a
  reason naming the cause.

New MCP-contract fields at a glance (all additive; no existing field changed
shape):

| Surface | Field | Issue |
|---|---|---|
| `search_codebase`, `get_symbol`, `get_impact` | `graph_freshness` `{state, dirty_files, checked_files, commits_behind, commits_ahead}` | fleet-watch#112 |
| `index_codebase`, `analyze_codebase`, artifact bootstrap | `meta_write_error` (present only on failure) | fleet-watch#112 |
| `search_codebase` | hits with `kind: "File"`; `label_filter: "File"` | fleet-watch#112 |
| coverage (`analyze_codebase`, `index_status`, `query_graph(graph="missed")`) | `outside_build_targets`, `feature_gated`, `unlinked_file` `{count, files}`; `pruned_dirs` `{count, dirs: [{path, reason}]}`; `cargo_attribution` `{status, detail}` | #284, #291, #292, #300, #316 |
| `analyze_codebase.lsp_status`, `lsp_resolve` | `state: "completed_unresolved"`; `server_health` `{health, message, readiness}`; `outside_targets_count`; `unlinked_file_check`; reason `lsp_workspace_load_failed` | #282, #284, #292, #315 |
| `get_impact` | `unresolved_callsites_naming_target`, `unresolved_callsites_outside_targets` | #283, #284 |
| Calls edges | `resolution_method: "receiver-type"` (Rust, Python, TypeScript), `"receiver-local-binding"` (Rust) | #283, #290 |
| graph schema | `CallSite.unresolved_reason` (`"outside_compiled_targets"`), `Function.entry_kind` | #284, #273 |
| `check_security_gates` | `report.assessment_complete` | #276 |

### Added

- Query-time staleness guard (fleet-watch#112): `search_codebase`, `get_symbol`,
  and `get_impact` now report a `graph_freshness` object (`state: "fresh" |
  "stale" | "unknown"`, `dirty_files`, `checked_files`, `commits_behind`,
  `commits_ahead`) so a silently stale graph — the working tree has moved since
  the last index — becomes a visible, reasoned-about condition instead of a
  wrong answer presented with full confidence. It rides on EVERY response these
  tools return — `symbol_not_found`, `query_failed`, and a failure to open the
  store or run the query alike, the last being exactly what an in-progress
  re-index looks like from a read tool. That is structural, not a matter of
  remembering: the receipt is stamped at each tool's single exit, so a future
  `?` anywhere in a handler body is covered by construction. The key is
  deliberately NOT `graph_state`, which
  `index_codebase` / `index_history` already use for a plain string
  (`"fresh"` / `"accepted_stale"` / `"filled_to_working_tree"`) — one key with
  two shapes would break any client that types the field once. The commit
  signal is
  bidirectional: `commits_ahead` counts commits the indexed sha has that HEAD
  does not, so a checkout BACK to an older revision is reported as stale
  instead of scoring 0 like an unmoved HEAD. Re-stats the
  `file_manifest.json` sidecar's tracked files (no re-hashing, no directory
  walk) — `O(manifested files)` `stat` calls per read-tool call, documented on
  `count_dirty` — plus one `git rev-list --left-right --count` when the indexed
  root is a git working tree. `meta.json` moves to schema 2, adding
  `commit_sha`, and is now written atomically (temp file + rename, the temp
  file named per writer) so neither a concurrent reader can be handed a torn
  sidecar nor two concurrent indexers of one `output_dir` interleave through a
  shared temp path; a schema-1 sidecar from an older index still parses, just
  without the commit signal. The write goes through the repository's existing
  `handler_util::atomic_write` rather than a local reimplementation of it, which
  restores the `fsync` a hand-rolled version had dropped — without it a crash
  between the write and the rename could publish an empty or truncated sidecar.
- `write_graph_meta` reports a failed sidecar write instead of logging it and
  carrying on (fleet-watch#112). That was defensible while the sidecar was only
  a convenience for path reconstruction; it is not, now that the staleness
  receipt reads it. On Windows a rename over a destination another process holds
  open can fail with a sharing violation, and a swallowed failure there leaves
  the PREVIOUS `meta.json` in place while the caller is told a fresh index
  completed. `index_codebase` now carries a `meta_write_error` field on the
  response when this happens; the index itself still succeeds.

- BM25 doc/prose content search (fleet-watch#112): `search_codebase` now also
  finds matches in the full text of markdown/plain-text/similar doc files —
  previously BM25 covered symbol nodes only, so a query whose only evidence
  lived in README/skill/doc prose returned nothing a code-symbol match could
  ever satisfy. Doc files (extension in a small allowlist: md, markdown, mdx,
  txt, rst, adoc; capped at 256 KiB) get a `File`-labeled hit carrying their
  content in a new, unstored `body` field, read directly from the indexed root at
  search-index build time (the parser never turns them into symbols, so the
  graph itself never stores their bytes). `label_filter: "File"` restricts a
  query to doc-content hits specifically — and requires that index, so on a
  graph built without one the filter is refused with an explanation instead of
  returning an empty result indistinguishable from "no doc matched".
  `search::build_search_index` and `bm25::build_index` now take the indexed
  codebase root as a parameter.

  Scope, stated rather than implied: doc content reaches the **lexical** half of
  hybrid retrieval only. BM25 indexes doc bodies; the TF-IDF vector index still
  covers symbol nodes exclusively, so a doc hit is fused into RRF from one
  ranking rather than two. A query that matches a doc semantically but shares no
  term with it lexically will not surface it. Extending vector indexing over doc
  bodies is deliberately left to its own change.

- Static receiver-call resolution for Rust (#283). The resolver looked the
  WHOLE callee spelling up as a symbol name, receiver included
  (`idx.by_name["self.response_of"]`), so every Rust method call made through
  a receiver was structurally unresolvable — 0 of 52 on the dy-wcet corpus —
  and `get_impact` answered "no callers" for methods called only that way. The
  receiver's type is already in the graph: a method's qualified name is
  `{impl_qn}::{method}`, so the caller's own name minus its last segment is the
  type `self` denotes. Two new `resolution_method` tiers on `Calls` edges:
  `"receiver-type"` (confidence 0.93) binds `self.m()` / `Self::m()` inside an
  `impl` method, by exact impl-type key or else the single candidate whose
  parent type matches; `"receiver-local-binding"` (0.87) binds `x.m()` where `x`
  is bound exactly once in the enclosing function by a typed parameter, a typed
  `let`, or `let x = T::assoc(..)` (the parser now records this as
  `CallSite.receiver_hint`). Two or more candidates land as ambiguous, zero as
  not found; a receiver-shaped callee never falls back to a bare-name lookup,
  which is what keeps the false-caller count at zero. Measured on dy-wcet:
  `response_of` call sites resolved 3/52 → 44/52, distinct callers found
  3/38 → 35/38, zero false positives. The 8 still unresolved bind their
  receiver with `let s = generate(&mut rng, n);`, a free-function initializer
  that carries no type name, a receiver shape the local-binding tier does not
  claim.
- The same receiver resolution for Python `self.m()` and TypeScript `this.m()`
  (#290). Both languages share Rust's `{type_qn}::{name}` method naming, so the
  `self`/`Self` tier was generalized rather than copied: the only per-language
  fact, the receiver spelling, is now a `LanguageProvider` property
  (`self_value_prefix` / `self_type_prefix`), and a language that does not opt
  in is unchanged. Python and TypeScript edges resolved this way carry
  `resolution_method: "receiver-type"`. The `"receiver-local-binding"` tier
  stays Rust-only. The accuracy gate's ground truth gains 83 same-class
  method-to-method `Calls` edges the fixtures had omitted, each checked pair for
  pair against CPython's `ast`.
- `get_impact.unresolved_callsites_naming_target` (#283, #285): the count of
  unresolved `CallSite` nodes whose callee names the target (bare, receiver, or
  qualified spelling). Previously this evidence existed only as prose inside
  `epistemic_reasons`, so an empty `callers` list could not be told apart from
  "genuinely has no callers" without parsing a sentence. When `callers` is
  empty and the count is non-zero, `next_steps` points at `lsp_resolve` /
  `analyze_codebase(lsp: true)` and `query_graph(graph="missed")`.
- Files outside every compiled Cargo target are attributed, not silently absent
  (#284). A Kani proof harness, a `fuzz/` directory excluded from the workspace,
  or any `.rs` file the walker indexes but Cargo never compiles now lands in a
  new `outside_build_targets` coverage bucket, computed from
  `cargo metadata --no-deps --offline`. The LSP pass no longer queries call
  sites in those files — no `textDocument/definition` answer is possible there —
  and counts them in a new `outside_targets_count` on `lsp_resolve` and
  `analyze_codebase.lsp_resolve`, kept out of both `failed` and `skipped`;
  `resolved + failed + skipped + outside_targets == total` holds by
  construction. Each such site is stamped `CallSite.unresolved_reason =
  "outside_compiled_targets"`, and `get_impact` reports
  `unresolved_callsites_outside_targets` with the file named in its reason.
  Measured on dy-wcet: `kani/response_bounds.rs` is attributed, `failed_count`
  drops 382 → 329 by exactly the 53 outside-target sites, and
  `get_impact(TaskSet::response_of)` reports 5 of them.
- `feature_gated` coverage bucket (#291). A module declared behind
  `#[cfg(feature = "x")]` for a feature the default build leaves off sits inside
  a compiled target's directory, so `outside_build_targets` calls it compiled;
  and when the static resolver binds every call in it, no LSP pass opens it, so
  `unlinked_file` never sees it either. On the issue's own fixture the coverage
  report came back empty. The indexer now walks each crate's module tree from
  its target entry files (`mod name;` edges), evaluates each declaration's
  `#[cfg]` against the package's default feature closure (the `features` table
  of the same `cargo metadata` call), and flags files reached only through a
  false declaration. Evaluation is three-valued: only `feature = "..."` leaves
  are decided, so `cfg(test)` or `cfg(unix)` never flag a file. Recomputed on
  every incremental pass, since editing `[features]` changes the verdict without
  touching a `.rs` file.
- `unlinked_file` coverage bucket and `unlinked_file_check` (#292).
  rust-analyzer's own `unlinked-file` diagnostic — "this file belongs to no
  crate in the crate graph", the exact condition #282 and #284 reconstruct by
  other means — is now read and cross-checked against the `cargo metadata`
  attribution. **The issue asked for the push channel
  (`textDocument/publishDiagnostics`); measurement against rust-analyzer 1.95.0
  showed that channel never carries the code — the notifications it pushes for
  the same files arrive with an empty list — while the pull request
  `textDocument/diagnostic` does return it. The pull channel is what is wired,**
  once per file the LSP pass opens, when the server advertises
  `diagnosticProvider`. `lsp_resolve` and `analyze_codebase` report
  `unlinked_file_check` `{pull_supported, files_checked, unlinked_count,
  unlinked_files: [{path, cargo_attribution}],
  linked_despite_outside_build_targets_count,
  linked_despite_outside_build_targets}` — disagreement in either direction
  stays visible. An unlinked file never fails the phase. Because only an LSP
  pass can recompute it, an incremental pass drops the bucket rather than
  carrying a stale verdict forward.
- `coverage.cargo_attribution` `{status, detail}` (#316). When `cargo metadata`
  failed (the #282 nested-workspace shape) or `cargo` was not on `PATH`, the
  target map was unknown and attributed nothing, so `outside_build_targets` and
  `feature_gated` rendered as `{count: 0, files: []}` — byte-identical to a
  clean Rust corpus. `status` is now `known`, `unknown` (with cargo's stderr,
  "cargo not found on PATH", or the parse error in `detail`), or
  `not_applicable`; a sidecar written before this release renders
  `not_recorded`, never `unknown`. `get_impact` no longer reports `exact` under
  an `unknown` status, and names the cause.
- `lsp_status.server_health` / `lsp_resolve.server_health`
  `{health, message, readiness}` (#282): rust-analyzer's own
  `experimental/serverStatus` health and message, previously discarded, plus why
  the readiness wait ended.
- Rust test and proof entry points (#273): `#[test]` and `#[kani::proof]`
  functions are recorded exactly (`Function.entry_kind`, surfaced on
  `get_processes` rows) and become process entry points. Classification needs
  the exact attribute; a test-like name alone no longer qualifies. Measured on
  dy-wcet: test processes 0 → 49, proof processes 0 → 5.
- `check_security_gates` reports `report.assessment_complete` separately from
  its zero-critical-flags verdict (#276), so an empty or unknown input, or a
  skipped check, can no longer read as a clean pass.
- `query_graph` admits schema introspection: `CALL` is classified per procedure
  against a read-only allowlist (`TABLE_INFO`, `SHOW_TABLES`) instead of being
  refused wholesale (#263). See Security for why the allowlist is per procedure.

### Changed

- The walk ingests what its blanket dot-prefix rule used to hide, and names
  every path it refuses (#300, #301). Measured on this repository before the
  change: 818 tracked files, 549 indexed, 270 absent from the manifest, none of
  them recorded anywhere, and the run reported `status: ok`. Dot-prefixed
  directories and files are now indexed (`.github`, `.claude`, …); the machine
  state the rule was there for is named explicitly instead (`.hg`, `.svn`,
  `.cache`, `.next`, `.terraform`, … alongside the existing `.venv`,
  `.gradle`, …). `bin` leaves the prune list — Cargo compiles every
  `src/bin/*.rs`, and this repository's own `src/bin` was invisible to its own
  index; a compiled binary is still rejected by extension. A directory holding
  its own `.git` is pruned by structure as `nested_repository`, which keeps
  agent worktrees from indexing a codebase once per checkout. Every prune is
  recorded in the new `coverage.pruned_dirs` with a reason from a closed set
  (`vcs`, `tool_artifact`, `dependency_or_build_dir`, `nested_repository`),
  outside the gap buckets — a declared policy is not a coverage gap, and
  counting `.git` as one would make `exact` unreachable everywhere. Expect more
  files, and more `File` nodes, on a re-index.
- `lsp_status.state == "completed_unresolved"` (#282, broadened by #315). A
  pass that resolved nothing but had sites to resolve used to report
  `completed`, the same value as "there was nothing to resolve". The rule is
  now `resolved_count == 0` with any failed, skipped **or outside-target** site.
  The last clause is #315: a `[workspace] members = []` root whose only crate is
  not a member attributed all 461 of its sites outside the targets and still
  reported bare `completed`. Any resolution at all keeps `completed`, so a Kani
  proof file beside a working crate is not by itself a failure. One rule, shared
  by `analyze_codebase.lsp_status` and the standalone `lsp_resolve`.
- `query_graph` refuses `;`-chained statements with the named reason
  `multi_statement_not_supported` instead of the engine's message under a
  generic `query_failed`; a single trailing `;` is still accepted (#261).
- Contributors: every commit must now carry a DCO `Signed-off-by:` line
  (`git commit -s`), checked on every pull request by a workflow using no
  third-party action (#310). The dependabot exemption keys on the pull
  request's GitHub login first and the author name second, so a commit merely
  authored as `dependabot[bot]` is not exempt.
- Internal refactors and CI maintenance with no behavior change: files and
  functions split under the size caps (`search/mod.rs`, `tool_schemas.rs`,
  `indexer/incremental.rs`, and others), the marketplace pin-gate scripts
  re-synced byte-for-byte with their canonical copy (#314), and GitHub Actions
  bumps.

### Fixed

- `analyze_codebase` writes the file manifest, not just `meta.json`
  (fleet-watch#112). It and `index_codebase` are documented as interchangeable
  entry points over one `output_dir`, so an analyze run on top of an earlier
  index froze that index's manifest in place and every file added afterwards was
  permanently invisible to the staleness check — the graph read `fresh` while
  missing them, with no race involved.
- `file_manifest.json` is written through the same atomic helper as `meta.json`,
  which adds the `fsync` and the per-writer temp name it previously lacked. The
  two sidecars are compared against each other, so the pairing defence was only
  as strong as the weaker of the two writes. That helper now lives in one place
  (`atomic_file`) instead of being reimplemented per call site.
- A failed sidecar write is reported by every path that writes one — the two
  bootstrap paths and `analyze_codebase` previously logged it and carried on, so
  only `index_codebase` surfaced it to the caller.

- The query-time staleness receipt no longer reports a verdict it cannot stand
  behind (fleet-watch#112). Three cases now read `"unknown"` instead: the graph
  artifact itself is gone (previously `"fresh"` alongside the tool's own
  `status: "error"`); the two sidecars do not belong to the same index; and the
  manifest is empty with no git provenance, where nothing was examined at all.
- `meta.json` and `file_manifest.json` are written in one order by both indexing
  paths — manifest first, `meta.json` last — making `meta.json` an index's
  commit point, and it now records which manifest it accompanies. The full
  re-index wrote them the other way round from the incremental path, so a read
  landing between the two paired a fresh commit sha with the previous manifest
  and called a just-rebuilt graph stale, single-process, with no concurrent
  writer involved. `meta.json` moves to schema 3; a schema-1/2 sidecar still
  parses and simply skips the pairing check.

- The LSP pass fails loudly when the language server loads no workspace
  (#282). A crate nested under a parent Cargo workspace that does not list it
  as a member makes rust-analyzer report `experimental/serverStatus`
  `health: "error"` — it loaded no crate graph. The server discarded that, sent
  every `textDocument/definition` anyway (634 of them on the reproduction), got
  `[]` for each — individually indistinguishable from a legitimately
  unresolvable call — and reported `state: "completed"`, `status: "ok"`. The
  pass is now gated on the server's health before a single request is sent:
  `lsp_status.state` is `"failed"`, the error starts with
  `lsp_workspace_load_failed:` and carries the server's own message plus the
  Cargo-level remedy (add the package to the parent's `members`, or analyze the
  workspace root), and `lsp_resolve` answers with reason
  `lsp_workspace_load_failed`. Static analysis is unaffected and the graph is
  still written. `health: "warning"` does not gate: it also accompanies zero
  resolution for reasons that are not this failure.
- A chained method call split across lines now resolves through LSP (#317).
  `lsp_position` added the byte offset of the method's name within the callee
  text to the stored column but kept the stored line; the callee text is the
  verbatim source from the call's start, so for `Task::new(..)\n    .deadline(..)`
  the request went to a column past the end of the FIRST line and silently never
  resolved. The position now advances one line per newline before the
  identifier and counts the column from the last one. Reported as a regression
  between two dy-wcet measurements; it was not one — the edges that disappeared
  had come from speculative argument sites that #294 removed by design, and
  every multi-line chain site had been unresolved in both graphs. On dy-wcet,
  13 multi-line chain sites move from unresolved to resolved, none the other
  way.
- `lsp_resolve` resolves receiver method calls at all (#267). Measured on
  dy-wcet: `resolved_count` 0 (615 failed) → 188. Three independent causes: the
  indexer hardcoded `CallSite.col` to 0 for every call site (every parser now
  emits the 0-based column LSP positions require); the column pointed at the
  receiver (`self`), which rust-analyzer resolves to the receiver's binding,
  not the method (the request now targets the method identifier); and the pass
  queried before rust-analyzer had loaded its workspace, so every request raced
  it and got `[]` (the client now waits for `experimental/serverStatus`
  `quiescent: true`, with a `workDoneProgress` quiet-window fallback for
  servers that do not send it).
- `lsp_resolve` inserted zero edges on every run (fleet-watch#18, #261): the
  definition URI was compared as an absolute percent-encoded path against node
  keys relative to the codebase root, so every lookup missed. URIs are now
  decoded (including the RFC 8089 `file://localhost/` form) and both sides
  canonicalized; definitions outside the root yield nothing rather than a wrong
  key. Unresolved sites are now selected per call site rather than per caller
  (a caller with one resolved site used to have its other nine skipped); edge
  insertion checks the exact `(rel, from, to)` triple so an interrupted or
  repeated run cannot duplicate edges; the skipped count is the identity
  `total - resolved - failed` instead of a subtraction that saturated to zero
  past the first file; and a graph indexed by an older build (no
  `CallSite.is_resolved` column, or NULL values) is migrated instead of taking
  the tool down or reporting a successful zero-site run.
- LSP no longer fabricates edges from a line collision (#271). The definition
  answer was matched onto graph nodes by (file, line) with a ±3-line fallback;
  rust-analyzer resolving a call ARGUMENT to its own parameter declaration,
  which shares a line with the enclosing method's signature, produced a false
  self-edge (`total → total`, confidence 0.9) — 11 of 119 LSP-derived edges
  (9.24%) on an external corpus. The fallback is gone, `linkSupport` is
  declared so the server can return the precise name span, and the resolved
  node's own name must match the call site's identifier.
- The LSP client's timeout is real, and it cannot mistake a server request for
  its own answer (#263, #264). The timeout was consulted between blocking reads,
  so a server that wrote a partial header and stopped held the whole indexing
  run for as long as the child lived; reads now happen on a reader thread and
  the caller waits on a channel that enforces the deadline. Responses are
  matched by `id` AND the absence of `method` — JSON-RPC's two id spaces are
  independent, so a server-initiated request sharing our id (e.g.
  `window/showMessageRequest` during the handshake) used to be taken as the
  answer. One malformed notification no longer fails a request the server
  answers a frame later; `shutdown` is bounded; a timeout is classified by an
  exact prefix rather than by the word "timeout" appearing anywhere in an error.
- `get_impact` resolves its input before answering (fleet-watch#19, #261). A
  `src/main.rs::foo` spelling (the README's own form) matched no node and
  returned empty callers labelled `epistemic: "exact"`. The target is now
  resolved the way `get_symbol` / `get_context` resolve it, a genuine miss
  returns `symbol_not_found` with suggestions, File targets
  (`get_impact("src/main.rs")`) work, and the co-change section and
  `next_steps` key off the resolved target instead of the raw input.
- `get_impact`'s `exact` requires positive evidence (#268, #299). The boundary
  was derived from the ABSENCE of known uncertainty, so a symbol whose call
  sites were never extracted had nothing unresolved and was reported complete —
  `get_impact(Response::meets)` answered `exact, 0 callers` for a method with
  eight call sites, four of them in Kani proof harnesses. `exact` now needs a
  coverage record and zero gaps across `parse_incomplete`, `skipped`,
  `quarantined`, `outside_build_targets`, `unlinked_file` and `feature_gated`,
  and any unresolved call site naming the target downgrades it too. The rule
  can only weaken a claim.
- Rust extraction, both directions (#272, #294). Calls inside a macro's
  arguments were invisible — tree-sitter does not expand macros, so
  `assert_eq!(s.slack_of(1), None)` yielded only the `assert_eq!` site; they are
  now reconstructed from the token tree for `x.m(..)`, `T::m(..)` and a method
  on a call result (`f(..).meets(..)`), with a comma between two tokens refused
  as a receiver. Conversely, a parameter or `let` binding passed as an argument
  was emitted as a speculative call site, and one named `t` collided with a real
  `tests::t` helper to report 20 callers that do not call it; names bound in the
  enclosing function (including shorthand struct-pattern fields) are no longer
  emitted.
- A struct field and a method sharing a qualified name are both kept (#269,
  #270). Node dedup was keyed on the qualified name alone, so
  `TaskSet::len` the field silently replaced `TaskSet::len()` the method, which
  was then invisible to every tool. Dedup is now keyed on (label, qualified
  name), and the label lookup records every label per name, so a legal Rust
  namespace collision (`mod foo` beside `fn foo`) is treated as ambiguous
  instead of routing an edge into whichever label was parsed last.
- `analyze_codebase` persists its coverage receipt and surfaces an optional LSP
  phase's failure in `lsp_status` instead of dropping it (#273).
- Verification tools no longer return false-clean results (#276).
  `check_security_gates` ignored unresolved imports because it queried a
  property that does not exist, and `verify_semantic_diff` counted every
  `Import` node whether or not its resolution changed. Both now read the actual
  unresolved status and propagate query errors instead of reading them as
  "nothing found"; a newly unresolved import scores at least `concerning`.
  Semantic-diff evidence is sorted before truncation, so the details returned
  are reproducible.
- `query_graph` no longer refuses queries over this schema's own `Import` table
  (#261): the keyword gate treated the node label `:Import` as the `IMPORT`
  statement. A keyword introduced by `:` or `.` is a label, relationship type or
  property, never a clause.
- `query_graph` bounds a query whose only `limit`/`order by` is inside a string
  literal or comment (#263). `WHERE n.name = 'limit'` looked like a query that
  had declared its own `LIMIT`, so none was injected and the `MATCH` ran
  unbounded; a literal `order by` advertised `order_stable` for a page with no
  ordering at all.
- Community and process lookups agree across tools (#263, #264): an empty
  community id or process name is not an answer at any of the readers, and a
  real community always wins over a degenerate one, so `get_impact`,
  `get_context`, `cluster_graph` and `query_graph` report the same membership
  for one symbol.
- A use-after-free on shutdown of the graph store (#312): the lbug `Database`
  was dropped before the `Connection` and prepared statements pointing into it,
  which a cold build on a new CI runner image turned into a deterministic
  SIGSEGV.

### Security

- The sidecar-pairing check can no longer be switched off by the sidecar
  (fleet-watch#112). It trusted a `schema_version` the sidecar declares about
  ITSELF, inside a module whose whole threat model is that the sidecar is
  attacker-writable — so a forged `meta.json` carrying nothing but a root, a
  commit sha and `"schema_version": 2` bypassed the entire round-4 pairing
  defence with one field and no race at all. The version is no longer consulted:
  a sidecar that records no manifest identity does not pair, whatever it says
  about itself. A graph indexed by an older build therefore reads as
  `"unknown"` until re-indexed — the honest answer, rather than a bypass
  reporting `"fresh"`.

- The staleness check no longer trusts `meta.json`'s `root` as a filesystem
  join base (fleet-watch#112). `root` is the base for every `stat` and the `-C`
  argument to `git`, so an unvalidated value walked straight past the manifest-key
  containment below it: `"root": "/"` with an ordinary key like `"etc/shadow"`
  resolved to an absolute system path and the dirty count reported whether that
  file matched the attacker's guess. The root must now be absolute, resolvable,
  a directory, and not one of the system paths the server already refuses
  elsewhere.

  The blacklist is matched against the CANONICAL form of each entry as well as
  its literal one. Comparing a canonicalized root against literal strings did
  not work and silently did not: on macOS `/etc`, `/tmp`, `/var` and `/home` are
  themselves symlinks, so `"root": "/etc"` canonicalized to `/private/etc` — a
  path the literal list never named — and was accepted, reopening the oracle for
  a real directory rather than the degenerate `/`.

  This is a BOUNDED mitigation, not a closure, and the residual is exactly
  this: **an attacker with write access to `output_dir` can still direct `root`
  at any real, absolute, resolvable, non-blacklisted directory on the host and
  use `dirty_files` / `state` as an existence, size and mtime oracle for files
  under it.** What no longer works is a non-existent, non-canonicalizable,
  non-directory, or blacklisted-system-root value. No on-disk sidecar can
  authenticate the root; the two real closures — a caller-supplied
  `codebase_path` on the read tools, or a signed sidecar — are a breaking
  schema change and a break of the portable-artifact use case respectively, and
  are deliberately deferred as design decisions. See the note on
  `validated_root`.
- The query-time staleness check no longer resolves `file_manifest.json` keys
  that escape the indexed root (fleet-watch#112). `Path::join` discards its base
  when handed an absolute component, so a crafted sidecar key — `/etc/shadow`,
  or a `../` traversal — was `stat`ed outside the indexed tree, and the reported
  dirty count then told the caller whether that file's mtime and size matched
  the value they had planted: an existence-and-attributes oracle over the host
  filesystem, one guess per read-tool call. Manifest keys must now be relative
  paths of ordinary components, which is what the indexer has always written;
  anything else is refused before the `stat` and counted as unverifiable rather
  than silently treated as evidence of freshness.

- `query_graph`'s read-only guarantee is enforced at two layers, because
  neither covers the other (fleet-watch#15, #261, #263). The engine's own
  `is_read_only()` now refuses database mutations however they are spelled. It
  does NOT refuse filesystem writes: lbug's read/write analyzer leaves
  `COPY … TO`, `EXPORT DATABASE`, `IMPORT DATABASE`, `ATTACH`, `DETACH` and
  `USE` at a no-op, so on a read-only handle `COPY (…) TO 'file'` executes and
  writes an attacker-named file (measured on lbug 0.19.1). The lexical gate
  therefore refuses all six — `DETACH` and `USE` passed both gates before a
  re-audit from lbug's own headers. The lexical gate and the engine are
  differential-tested against each other on quoting, escaping and comment
  grammar, so a future lbug lexer change breaks a test instead of opening a
  hole. `CALL` is admitted per procedure only: the engine classifies
  `CALL threads = 8`, a configuration write, as read-only, so relaxing the
  keyword wholesale would leave nothing standing in front of it. Queries carry
  a 30-second bound, applied before prepare so binding and planning are bounded
  too.
- Cypher injection closed on the lookups that still interpolated a caller value
  (fleet-watch#16, #261, #263). `lookup_community` / `lookup_processes` built
  `= '{node_id}'` by string formatting; the hot read lookups (community
  membership, impact-target file resolution, LSP caller-label lookup) now bind
  the value as a parameter instead of escaping it into the text. The mechanical
  guard `tests/no_naive_cypher_escape.rs` now also rejects the `CONTAINS` /
  `STARTS WITH` / `ENDS WITH` / `IN` forms, one of which the impact-target
  lookup was using.

### Dependencies

- `tree-sitter` 0.26.11 → 0.27.0 (#306), `lbug` 0.19.1 → 0.20.4 (#308), `zstd`
  0.13.3 → 0.14.0 (#307); patch bumps of `blake3`, `tantivy` and `clap` (#274,
  #313). The `graph_accuracy` gate passes on this release with all of them.
  `tree-sitter` 0.27's `Node::child_count()` returns `u32`, which only removed
  a now-redundant cast in a test. `lbug` 0.20
  reversed its Windows OpenSSL link-library naming; the Windows build and
  release workflows now provide both names.

## [0.11.1] — Ingestion must never abort on graph size

Patch: a backwards-compatible bug fix — no API change, no new feature.

### Fixed

- Ingestion no longer aborts when the graph outgrows 8 GiB: the production
  `max_db_size` default moves from the 8 GiB cap (issue #25) to lbug's own
  8 TiB VM-region ceiling — the engine's behavior when `max_db_size` is left
  unset. `max_db_size` sizes an mmap address-space reservation, not an
  allocation, so disk and memory still grow only with real data. Multi-TiB
  corpora now index to completion; operators who need a bound set
  `AP_LBUG_MAX_DB_SIZE` (validation unchanged: power of two, 8 MiB floor).

## [0.11.0] — User-controlled directory exclusion; graceful unreadable-directory degrade

Minor, not patch: this release adds backward-compatible functionality (a new
optional `exclude_dirs` parameter on two tools, plus a strictly more tolerant
walk on permission-denied subdirectories) with no breaking change to any
consumer-facing behavior.

### Added

- `exclude_dirs` (array of strings) on `index_codebase` AND `analyze_codebase`
  (#249, #250): a bare name (no path separator) prunes every matching
  directory anywhere in the tree, like the built-in skip list; an entry with a
  separator prunes exactly one subtree relative to the indexed path. Exclusion
  wins over every `dependency_scope` tier, including `full` — it is for
  directories that must never be read, not a performance prune. No glob
  support. Entries are canonicalized (`./`-prefixes, doubled and trailing
  separators), and validated at the MCP boundary: absolute paths and `..`
  components are rejected. Changing `exclude_dirs` on an existing graph
  requires `full=true` (the manifest does not capture it, same caveat as
  `dependency_scope`).
- Coverage honesty (#57 follow-through): pruned directories are reported in
  the coverage sidecar as skipped with reason `user_excluded`, unreadable ones
  with reason `unreadable`, and the response receipt carries a distinct count
  for each. Nothing is silently dropped.

### Fixed

- A single `PermissionDenied` subdirectory no longer aborts the whole index
  (#249, #250): the directory is recorded and skipped and the walk continues.
  An unreadable walk *root* stays fatal, and every other `read_dir` error
  remains fatal.
- Test-suite disk hygiene (#251): removed a `mem::forget` tempdir leak
  (`tests/uses_edges_92.rs`) and converted the last raw
  `std::env::temp_dir()`-based fixture (`tests/kotlin_ambiguous_calls.rs`) to
  the managed RAII guard from #236. A passing full `cargo test` now leaves
  zero new directories in `$TMPDIR` — leaked LadybugDB test databases were
  ~368 MB each and contributed to filling a developer machine's disk on
  2026-08-13.

### Changed

- Behavior-preserving test refactors (#250, #251): test functions across nine
  test files split to the coding-standards §4.2 50-line cap; the workspace
  bench binaries migrated to the new `IndexOptions` signature and their
  `main`s split along phase boundaries.

## [0.10.0] — Fix the MCP Registry publish path; generalize parsers to a data-driven engine

`v0.9.1`'s `server.json` shipped a 144-character `description` — the MCP
Registry rejects anything over 100 with HTTP 422, so that tag can never be
published, and `io.github.cdeust/ai-architect-mcp-codebase` has had no
registry entry at all since the rename (only the pre-rename
`io.github.cdeust/automatised-pipeline` at 0.8.4 was discoverable). This
release ships a 86-character description that satisfies both the registry
and this repo's own doc-claims gate.

Minor, not patch: this release adds backward-compatible functionality (new
parser conventions, new language coverage, full-AST persistence, registry
publish automation) with no breaking change to any consumer-facing
behavior — see "Changed" for the two candidates considered and ruled
non-breaking.

### Added
- **Data-driven `LanguageConventions` parser engine**, proven on Go (#222)
  then rolled out to Java (#223), with a generic tree-sitter tags-query
  extraction engine (#225), generic descent/heritage-hop/fieldless-fallback
  introspection (#226), and generic keyword-driven import extraction (#230).
  Elixir, Zig, and Bash complete the global structural vocabulary on the
  same engine (#231); the prior test-only structural engine is now dead
  code and was deleted (#234).
- **Full AST persistence.** `index_codebase` now persists the complete
  parsed AST per file — a parsed file is entirely indexed, not just the
  symbols the resolver currently reads (#236).
- `publish_registry` job in `release.yml`: publishing `server.json` to the
  official MCP Registry is now automated, running after the GitHub Release
  is public and every asset verified, authenticated via `mcp-publisher
  login github-oidc` (no stored credential). Computes the real
  `packages[0].fileSha256` from the verified public `.mcpb` asset at
  publish time rather than trusting the committed placeholder. A
  `workflow_dispatch` recovery path publishes an already-tagged, already
  public release — including the first publish under the current
  `io.github.cdeust/ai-architect-mcp-codebase` identity, which the registry
  has never served (#242).
- `scripts/repin_bootstrap_digests.py`: one command to re-pin
  `bin/ensure-binary.sh`'s `Cargo.toml`/`plugin.json` digest pins, applied
  automatically by the pre-commit hook — every dependency bump used to fail
  CI on "bootstrap Cargo manifest digest drifted" until re-pinned by hand
  (#237).
- `PENDING_SELF_PINS` in `scripts/marketplace_pins_self.py`: the marketplace
  pin gate's self-hosted-plugin check had no escape valve for a release
  genuinely in flight, unlike the equivalent `PENDING_PINS` valve its
  github-source sibling check already had. A release PR is structurally
  guaranteed to bump this repo's own pin ahead of its tag (the tag names the
  PR's merge commit, which does not exist until after merge), so every
  self-hosted release PR's own CI run of `check_marketplace_pins.py` failed
  with `PIN_VERSION_UNPUBLISHED` before this fix — caught while cutting this
  very release. Same audited-allowlist contract as `PENDING_PINS`: named,
  printed as a NOTICE, never silent.

### Changed
- **`get_impact` returns TypeScript `implements` clauses and heritage edges
  across every language declaring explicit `extends`/`implements`.**
  Previously these were resolved only for a subset of languages; the fix
  widens coverage without changing the response shape (#215, #221).
- **On-disk artifact directory renamed** `.automatised-pipeline` →
  `.ai-architect-mcp-codebase`, self-healing on every real touchpoint
  (`artifact_exists`, `export_artifact`, the hook-augment graph-presence
  check, `index_codebase`) so an existing install migrates transparently on
  next use — never a silent dual-read (#241, issue #195). Considered as a
  breaking change and ruled non-breaking: the migration is one-shot and
  automatic, and the compatibility-alias binary (`[[bin]] automatised-
  pipeline` in `Cargo.toml`, pre-existing from the earlier package rename)
  is untouched.
- `community.rs` split under the 500-line cap along its real seams (#240) —
  behavior-preserving.

### Fixed
- Marketplace pin gate restored to byte-identity with its canonical copy in
  `cdeust/Cortex` after the pin-gate module split (#243, #247).

### Dependencies
- `tree-sitter-rust` 0.23.3 → 0.24.2 and `tree-sitter-c` 0.23.4 → 0.24.2
  (#245, #246): grammar bumps, confirmed inert for this repo's extraction
  by a `node-types.json` diff and the accuracy gate.
- `toml` 0.8.23 → 1.1.3+spec-1.1.0 (#183); the `cargo-minor-patch` group
  (#227); the `github-actions` group (#229); `lbug` 0.18.3 → 0.19.1 (#244).
  No functional change observed in this repo's behavior.

## [0.9.1] — Release-skew fix: ship the deps/ prune the published 0.9.0 binary was missing

Issue #209: the marketplace 0.9.0 binary was built before #199 merged, so every
install downstream of that release still walked vendored dependency trees the
fix on `main` had already excluded. #209 closes that skew and ships two other
merged-pending fixes alongside it.

### Fixed

- **Elixir/Erlang `deps/` pruned from the indexer walk (#199).** `should_skip`'s
  prune list had no entry for `deps`, the standard Mix/rebar3 fetched-dependency
  directory (also used ad hoc as a vendored-packages dir). Indexing the Cortex
  repo walked into its gitignored `deps/` — 1.1 GB of vendored Python
  site-packages including numpy's C headers — flooding the log with
  duplicate-id warnings and timing out the Cortex→AP MCP client. Measured
  impact on Cortex: **20.6 minutes / 28,124 files** on the pre-fix 0.9.0
  release binary versus **43 seconds** with the fix applied. `deps` is now
  pruned under `DependencyScope::None` and descended under `Full`, with
  `test_dependency_scope_walk` extended to assert both.

- **Live-mount source symlink accepted under `AI_ARCHITECT_SOURCE_CHECKOUT=1`
  (#206, PR #208).** The marketplace-cache digest pin in `bin/ensure-binary.sh`
  died FATAL when a dev-symlink montage pointed the installed binary at a
  locally rebuilt dev binary, because the existing source-checkout escape
  hatch required `$ROOT/.git` and a marketplace cache never has one. The same
  explicit opt-in now also accepts a binary that is a symlink resolving
  (outside `$ROOT`) into its own `.git`-bearing source tree, announcing the
  resolved dev path on stderr exactly as the existing hatch does. The default
  path (opt-in unset) is unchanged: digest pin, provenance verification, and
  every other marketplace check still apply byte-for-byte. This also removes
  the operational need to run unreleased dev builds through the montage just
  to pick up merged fixes — the live-mount workaround is exactly how the
  #199/0.9.0 skew went unnoticed.

### Added

- **File-level `References_File_File` edges from markdown and shell sources
  (#205, PR #207).** Markdown and shell files were `File` nodes with no
  cross-reference extraction, so fan-in queries were blind to the doc/script
  hubs that dominate doc/script-heavy repos (undershoot by ~17x measured on
  zetetic-team-subagents). Three markdown extraction methods (inline links,
  backtick-quoted paths, bare relative-path mentions) and three shell
  extraction methods (`source`/dot-command, direct invocation, `$VAR`/`-`
  prefixed paths) are each resolved exact-match-only (no fuzzy suffix
  guessing) and emitted as `References_File_File` edges distinct from the
  code-only `Imports_File_File` edges.

### Lesson

- **A dev-symlink montage can make "43s on Cortex" describe a binary nobody
  downloaded.** The bench that motivated #199 ran against a live-mounted dev
  rebuild labeled 0.9.0, not the published 0.9.0 release artifact. Once the
  #206 interim workaround was rolled back to the release binary, the
  pre-#199 behavior resurfaced in production — the fix existed on `main` but
  had never shipped. Release-skew is now a named failure mode: a bench number
  is only evidence for the artifact it actually ran against, and cutting a
  release is the only way to close the gap between a merged fix and an
  installed one.

### Added

- **Canonical AI Architect Codebase distribution identity.** The repository,
  crates.io package, MCP Registry entry, release assets, MCPB manifest, Claude
  marketplace, Codex marketplace, and Gemini extension now converge on
  `ai-architect-mcp-codebase` / `io.github.cdeust/ai-architect-mcp-codebase`.
  The MCP invocation remains `ai-architect`, the previous
  `automatised-pipeline` executable remains available as a compatibility alias,
  and existing `.automatised-pipeline` graph artifacts remain readable without
  migration.

- **Native Codex plugin and Gemini workflows over the unchanged eight-tool
  `core` profile.** A repo marketplace now exposes an isolated
  `plugins/ai-architect-mcp-codebase` package with its own MCP manifest, while the Gemini
  extension version tracks the crate and discovers the same three portable
  skills: codebase understanding, impact analysis, and structural change-plan
  validation. Distribution tests lock versions, profile arguments, marketplace
  paths, skill parity, and the existing Claude/full project manifest.

- **Functional host migration checks.** Claude Code, Codex, Gemini, crates.io,
  and MCPB metadata now expose the same `ai-architect-mcp-codebase` identity.
  CI validates the real Claude plugin manifest, launches the shipped Claude,
  Codex, Gemini, and staged MCPB commands through initialize, tools/list, and
  health_check, and rejects a return of the retired public plugin names. The
  README documents the exact Claude tool-prefix and host migration commands.
  Fresh Claude marketplace installs fetch and checksum-verify the matching
  release binary before MCP startup, avoiding a cold Rust build inside the
  handshake timeout. They now fail fast when that release is unavailable;
  unreleased source checkouts retain the build fallback. A machine-readable
  `mcp-contract.json` publishes the Claude plugin, server key, and tool prefix,
  and the identity gate derives the prefix from the actual manifests.
  Release publication now stays draft until every archive, checksum, Sigstore
  attestation, SBOM, and MCPB has been verified; only then is it published and
  fetched once through the same anonymous URL used by the plugin bootstrap.
  The bootstrap fixes the trusted repository and signer workflow independently
  of plugin metadata, requires a GitHub CLI 2.68+ verifier with `--source-ref`, rejects
  archive link types by streaming one member into a regular file, and persists
  and rechecks the installed version and binary digest on every marketplace
  launch to detect cache corruption or partial replacement. The adjacent
  digest is not a trust boundary against an actor able to rewrite both files.

### Fixed

- **The windows-x86_64 asset ships again, and a broken windows build can no
  longer hide (issue #176).** `v0.8.2` published a windows tarball; `v0.8.3`
  did not, and the release still went green. Two independent causes had to line
  up for that: the leg builds only on a `v*` tag, so nothing tested it before a
  release existed, and it was `continue-on-error`, so its failure did not redden
  the release either. A platform disappeared and nothing announced it.

  The break itself was **`lbug` 0.15 → 0.18**. lbug 0.18's Kuzu core asks the
  linker for `ssl` and `crypto` — Unix-style names MSVC resolves to `ssl.lib`
  and `crypto.lib`, filenames no OpenSSL distribution for Windows ships (the
  runner image provides `libssl.lib`/`libcrypto.lib`), so `link.exe` failed
  `LNK1181`. No OpenSSL *crate* is involved — `cargo tree -e normal -i
  openssl-sys` matches nothing — so the dependency-graph claims in
  `ASSURANCE-CASE.md` are unaffected; this is a native-side link requirement.

  It was invisible in the obvious place to look: `Cargo.lock` did not exist at
  `v0.8.2` (added later in `73569fb`), so `git diff v0.8.2..v0.8.3 -- Cargo.lock`
  renders every package as an addition and buries the one line that moved.

  Fixed on three levels rather than one: the import libraries are copied under
  the names the linker asks for and exposed via `-L native=` (additive, unlike
  overwriting `LIB`, which would clobber the MSVC paths cc-rs discovers); a new
  `windows-build.yml` builds the target on **every pull request**, so a break
  now costs a red check instead of a published release; and the leg is promoted
  out of `continue-on-error`, with the dead `matrix.experimental` expression
  removed rather than left implying an exemption.

### Security

- **Release integrity: the provenance a release page shows, not just the one an
  API remembers (issue #158).** The attestation and SBOM jobs had been merged
  since before `v0.8.2`, but no published release carried either, because no
  tag had been cut since. Cutting one was necessary and, on its own, would not
  have been sufficient: `actions/attest-build-provenance` records the
  attestation in GitHub's attestation API and leaves **nothing on the release**,
  while OpenSSF Scorecard's `Signed-Releases` check scores by the presence of a
  release *asset* matching `*.sigstore.json` / `*.intoto.jsonl` / `*.sig` /
  `*.asc` (ossf/scorecard `docs/checks.md`, read 2026-07-28). A release cut from
  the workflow as it stood would have produced verifiable artifacts and still
  scored **0**.

  Each attest step now captures its `bundle-path` output and publishes the
  Sigstore bundle beside the artifact it signs — `<asset>.sigstore.json` for
  all four platform tarballs, the `.mcpb`, and the CycloneDX SBOM. That also
  keeps the signed provenance statement with the artifact and avoids a Rekor
  transparency-log lookup. Verification can still require network access to
  refresh Sigstore's TUF trust root on a cold cache.

- **Tag-signing is configured, and `v0.8.3` is still unsigned — stated rather
  than implied.** `v0.8.0` was annotated but unsigned and `v0.8.1`/`v0.8.2` were
  lightweight, so nothing ties a tag to the maintainer rather than to whoever can
  push; that is still true of `v0.8.3`. The repository now sets `gpg.format=ssh`,
  `tag.gpgsign=true` and `gpg.ssh.allowedSignersFile`, and the authorized key ships as
  `.github/allowed_signers` and `SECURITY.md` documents the verification —
  including why a key committed to the repository it verifies is a continuity
  guarantee rather than, by itself, an identity one. What is missing is
  `user.signingkey` on the maintainer's machine — tracked as **#174**. Earlier
  tags are **not** retro-signed: re-tagging would change objects users have
  already fetched.

### Fixed

- **`manifest.json` had been stuck at `0.8.0` for two releases.** The pin gate
  (`scripts/check_marketplace_pins.py`) covers `.claude-plugin/marketplace.json`,
  `plugin.json` and `server.json` — its `SERVER_JSON_SPLIT` class exists for
  exactly this failure — but not the root `manifest.json`, so the drift passed
  every check while shipping a wrong version inside every `.mcpb` bundle. Bumped
  with the rest; closing the gate hole is filed as **#172**, because the gate is
  a byte-identical copy of the canonical file in `cdeust/Cortex` and CI fails on
  any local divergence, so the fix has to land there first.

### Added

- **The five MCP handler modules that no test executed are now covered
  (issue #169).** Four modules behind advertised tools sat at **exactly 0%**
  line coverage and a fifth at 43.83% — together 1,242 uncovered lines, 23% of
  every uncovered line in the workspace. These are not helpers: they are the
  bodies behind `get_symbol`, `resolve_graph`, `cluster_graph`,
  `search_codebase`, `get_context`, `index_history`, `prepare_prd_input`,
  `validate_prd_against_graph`, `check_security_gates`,
  `verify_semantic_diff`, and the whole `start` → `append` → `finalize` /
  `abort` verification lifecycle. Every error arm, early return and degraded
  mode in them was unasserted.

  134 new tests (947 → **1081**), and the modules now measure:

  | Module | Lines | Missed | Line coverage |
  |---|---|---|---|
  | `verification_ops.rs` | 401 | 1 | 0.00% → **99.75%** |
  | `verification_core.rs` | 136 | 1 | 0.00% → **99.26%** |
  | `prd_handlers.rs` | 363 | 7 | 0.00% → **98.07%** |
  | `search_context_handlers.rs` | 308 | 26 | 43.83% → **91.56%** |
  | `symbol_handlers.rs` | 342 | 33 | 0.00% → **90.35%** |
  | *workspace* | 27,999 | 3,688 | 81.07% → **86.83%** (macOS); 81.56% → **87.73%** on the Linux CI runner, which is what the badge answers to |

  Two things are asserted throughout rather than "an error happened": the
  **reason code**, because an agent picks its next move from it (`no_session`,
  `already_finalized`, `unanswered_question` and `no_clarification_round` are
  four different instructions), and, wherever a handler writes, **whether the
  file appeared** — a response claiming `verified: true` while no receipt was
  persisted is the exact bug stage 2 exists to prevent.

  Found and fixed while writing them: `rel_table_triples()` is mirrored by hand
  from `graph_store`'s private `REL_TABLES` and `collect_edge_rows` swallows
  query errors by design, so a row naming a table that does not exist would
  silently drop that whole edge class from `get_symbol`'s answer. A test now
  executes every triple's own query against a real graph.

  The coverage badge moves 81% → 87% and the test badge 900+ → 1000+; the
  #161 gate is what required both.

- **Every numeric claim in the README is now machine-checked, and four of them
  were wrong (issue #161).** The coverage badge got a gate in #160; the rest of
  the README's numbers were still hand-typed, and hand-typed numbers rot. As
  measured on 2026-07-28: the tool badge advertised **24** against a registry of
  **26**, the language badge **10** against **11**, and the "hidden tools" note
  **16** against **18**. The tool *list* was worse than the count — it documented
  24 tools while the server registered 26, so `index_status` and `ingest_traces`
  were shipped but undocumented. Both are now listed. The same four counts were
  stale in `server.json`, `manifest.json`, `.claude-plugin/plugin.json`,
  `.claude-plugin/marketplace.json` and `docs/ASSURANCE-CASE.md`, none of which
  anything read; all five are now gated too.

  The test count was the one claim that held up: **947**, exactly what `cargo
  test` reports. Worth recording why it briefly looked wrong — `cargo test
  --workspace` reports **1035**, because it pulls in the benchmark and `zera`
  workspace members that the documented command does not. The gate measures the
  log of the same `cargo test` the required CI job runs, so the advertised
  number answers the command a reader is told to type.

  `scripts/check_doc_claims.py` grew from one claim to six, split at the
  measurement seam into `scripts/doc_claim_sources.py` (what the repository
  produces) and the checker (what the README asserts, and how the two are
  compared). 51 unit tests, stdlib-only, every arm exercised.

  Two comparison policies, chosen by how often the quantity moves. **Exact** for
  tool, core-profile, hidden-tool and language counts — each changes only when
  someone deliberately adds a tool or a language, which already owes a doc update
  in the same PR. **Floored** for coverage and test count, which move on nearly
  every commit: the README advertises a round value that floors the measurement,
  so the badge stays honest for a whole bucket and needs a human only when the
  true value leaves it. The test badge now reads **900+** against a measured 947.

  Counting is not enough on its own, so the gate also compares tool **names**
  against `FULL_TOOL_NAMES` — a count-only check would have been satisfied by
  editing the heading to 26 while leaving two tools undocumented — and checks
  that every path in the Repository-layout tree exists. That tree had shown
  `src/graph_store.rs`, `src/indexer.rs`, `src/resolver.rs` and
  `src/clustering.rs` as files for months after each became a directory.

  Runs in the `cargo test (graph accuracy gate)` job, which is a required status
  check on `main`.

### Changed

- **The Scale table is re-measured on the dependency actually in use (#161).**
  It cited `lbug 0.15.3` while `Cargo.toml` has depended on `0.18`. Re-running
  the `dba` agent's nine probes (`cargo test --release --test
  lbug_bulk_investigation`, 199 edges per strategy, 2026-07-28, rustc 1.95.0,
  macOS 26.5.1 arm64) confirms the ranking that drove the design and replaces
  every figure: UNWIND + typed `LogicalType::Struct` at **0.127 ms/edge** against
  **9.658** for the naive raw-string path — **76× faster**. The absolute numbers
  are not comparable to the 0.15.3 run, since both the engine and the machine
  changed, and the table now says so.

- **OpenSSF Best Practices answers, and the documents the silver criteria
  require (`.bestpractices.json`).** Every passing and silver criterion is
  answered with a status and a justification that cites a file in this
  repository or a dated measurement: 115 criteria, 94 Met / 6 Unmet / 15 N/A.
  Passing is 60 Met / 0 Unmet / 7 N/A; silver is 40 Met / 6 Unmet / 9 N/A. The
  answers are read by bestpractices.dev for project 13845, whose badge is now in
  the README badge row.

  Three documents the questionnaire asks for did not exist and were written
  rather than logged as gaps: `GOVERNANCE.md` (who decides, roles, continuity of
  access, and the contribution-licensing position), `docs/ROADMAP.md` (what the
  next year holds and what this project will not do), and
  `docs/ASSURANCE-CASE.md` (threat model, six trust boundaries, five claims each
  with its evidence and its stated limit, and a weakness-class table).
  `CONTRIBUTING.md` gained an explicit, mandatory testing policy.

  Two criteria were answered Unmet with a filed issue rather than argued
  around: the private disclosure channel SECURITY.md points at was disabled
  (#159, a passing MUST — now closed, see below), and no published release
  carries a provenance attestation, an SBOM or a signed tag (#158, the only
  silver MUST not met). Also filed: the ungated coverage measurement (#160),
  README claim drift (#161), and the three disabled repository security
  settings (#162).

- **Cross-language type-usage (`Uses`) edges for return types and type
  construction (issue #92).** The code graph now captures a function/method that
  names a type in its **return-type annotation** (`func F() OrderConfig`,
  `fn f() -> OrderConfig`, `function f(): OrderConfig`) or **constructs** it
  (Go composite literal `OrderConfig{..}`, Rust struct literal `OrderConfig{..}`,
  TS `new OrderConfig()`) as a reverse-`Uses` dependency, so
  `change_impact` / `get_impact(...).users` surfaces those callers. Previously
  `Uses_*` edges came only from **Field** type annotations and from **calls**
  whose callee resolved to a type — which is why Python (constructs via a plain
  call) passed the #64 eval's D4 row while Go/Rust/TS did not.

  Implemented once at the spec level: three new `LangSpec` data fields
  (`type_construction_kinds`, `return_type_field`, `construction_type_field`),
  consumed by one shared walker helper (`parser::spec::walkers::type_uses`) across
  the Go generic, Rust, and TypeScript lanes. The parser records the referenced
  types as `return_type` / `constructed_types` properties on Function/Method
  (new schema columns); the resolver's `resolve_callable_type_uses` binds each to
  its type node, emitting `Uses_<caller>_<Type>` edges (existing tables — TS
  classes are covered because AP already folds `Class → Struct`, so no
  `Uses_*_Class` table is needed). Adopting the feature for another language is a
  data row, not walker code: an empty slice adds no property and no edge, proven
  by every untouched language's parity suite passing unchanged.

  Closes the last open recall gap from the #64 head-to-head eval: `benchmarks/
  eval_headtohead/reproduce.sh` GRAPH recall **0.90 → 1.00** (go-D4 0.0→1.0,
  rs-D4 0.5→1.0, ts-D4 0.5→1.0; py-D4 stays 1.0), reaching parity with the Grep
  baseline. Regressions: `benchmarks/eval_headtohead/tests/recall_gaps_87.rs`
  (`gap2_*_d4_*`) and `tests/parser_fidelity.rs` (`uses92_*`).

- **Fuzzing harness for the parser (Scorecard Fuzzing).** `parse_file` is the
  tool's only untrusted-input boundary — the indexer walks a user's repository
  and hands whatever it finds to it — so a panic there is a denial of service on
  `index_codebase`: one malformed file would abort the whole indexing run.

  Two cargo-fuzz targets in `fuzz/`, both exercising all eleven languages via a
  selector byte: `parse_file` feeds lossy-converted arbitrary bytes (reaching
  UTF-8 boundary edges, which matter because the walkers slice source by AST
  byte offsets), and `parse_file_utf8` takes only valid UTF-8 so libFuzzer's
  coverage feedback can evolve inputs toward real code structure. Both assert
  the parser's stated contract rather than merely "does not panic": 1-based
  line numbers, non-inverted spans, ordered error ranges, and non-empty
  qualified names (a QN is a primary key).

  Verified by running them, not just building them: **222,531** and **278,747**
  executions with 0 crashes, 2130 coverage edges. `.github/workflows/fuzz.yml`
  keeps them alive — a 120s smoke run per PR (catches a broken harness without
  failing a PR over an unlucky search) and a 900s scheduled run for the real
  search.

  The `fuzz` crate is deliberately **excluded** from the workspace: libFuzzer
  needs nightly, and this workspace is pinned to stable 1.95.0, so the split
  keeps the targets real without making the primary build depend on nightly.
  Verified that `cargo clippy --workspace --all-targets -- -D warnings` and
  `cargo fmt --check` are unaffected.


### Fixed

- **Documentation claims that had drifted from the code.** The README advertised
  434 tests in three places against a suite that runs 947 (`cargo test`, measured
  2026-07-27), and both the README and CONTRIBUTING.md named "Rust 1.94+" while
  `rust-toolchain.toml` pins 1.95.0 for local builds, CI and releases.
  CONTRIBUTING.md referenced a `tests/integration/` directory that does not exist
  — the integration suites are `tests/*_integration.rs`. The README badge row now
  also carries the measured line coverage (81.59%, `cargo llvm-cov --workspace`,
  2026-07-27). Remaining drift is tracked in #161.

- **Parser: bound recursion depth (and input size) at the parse boundary
  (issue #148).** The scheduled 900 s `Fuzz` job OOMed (used 4136 MB > the
  4096 MB limit) — pre-existing on `main`, not introduced by any feature PR.
  Root cause: the recursive definition walkers (`walk_defs`, `walk_c_defs`,
  `walk_cpp_defs`, …) descend one stack frame per parse-tree level with **no
  depth bound**, and tree-sitter's error recovery on adversarial input produces
  pathologically deep trees — a 1 KiB run of unbalanced C punctuation parses to
  tree depth 853, a 4 KiB run to 3403 (measured), while the deepest real source
  file in the eval corpus is depth 26. On the fuzzer's platform the unbounded
  walk either overflows the stack (a local ASAN run reproduces this in
  `walk_c_defs` at a 4 KiB input) or, on a larger stack, recurses deep enough to
  exhaust the heap one frame at a time — the OOM. The existing 5 s timeout bounds
  a single parse's *time* and the new byte cap bounds its *size*, but the
  offending inputs are small (≤ 4 KiB, libFuzzer's ceiling) and parse in well
  under 5 s, so neither catches them — a **depth** bound does. `parse_file` now
  rejects any tree deeper than `MAX_TREE_DEPTH` (512, a ~20× margin over real
  code) with a clean `Err` **before** the walk, at all three entry points
  (`parse_with_spec`, `parse_shallow`, embedded re-parse). Complementary
  hardening: a byte-size cap (`MAX_PARSE_BYTES`, 1 MiB) rejects oversized inputs
  before tree-sitter — the same bound the indexer already applied on its
  file-read path, now hoisted to the parse boundary so a direct caller of
  `parse_file` gets the same defense-in-depth and the indexer references one
  canonical constant. No behavior change for real files: graph_accuracy stays
  41/41 and the largest corpus file (47 KB, depth 26) is far inside both bounds.
  The libFuzzer artifacts from the failing runs are committed as permanent
  regression seeds under `fuzz/corpus/`.

- **Rust extraction: module-scoped `impl` method QNs, and trait default-body
  call scanning (issues #130, #131).** Two defects the phase-8 LangSpec migration
  (#136) preserved for exact parity are now deliberately corrected:
  - An `impl` block nested inside a module now scopes its methods to the enclosing
    MODULE's QN, not the file path — `mod helpers { impl Inner { fn toggle } }`
    yields `src/lib.rs::helpers::Inner::toggle` with its `HasMethod` edge from
    `src/lib.rs::helpers::Inner`, the same QN the `Struct` node already declares.
    Before, the `Struct` and its `Method` disagreed on the owning type's QN, so
    `HasMethod` pointed at a QN no node owned and `get_context`/`get_impact` on a
    module-scoped type missed its methods. This is how Python and Java already
    scope nested definitions (#130). BREAKING for consumers of Rust method nodes
    in modules: re-index any Rust repository — a graph built before this release
    carries the old file-scoped method QNs.
  - A trait method with a DEFAULT body now has that body scanned for calls exactly
    as an `impl` method's body is — `fn describe(&self) -> String { String::from(..) }`
    emits a `CallSite` keyed by `Handler::describe`. A bodiless requirement
    (`fn handle(&self);`) still emits none. Before, every call a default trait
    method made was invisible and `get_impact` on a function called only from a
    trait default reported zero callers. This is the same asymmetry Swift #100
    (unscanned computed-property getters) and TypeScript #142 (unscanned
    object-literal bodies) closed, in a different grammar (#131).

- **TypeScript extraction: bare type annotations, abstract methods, and
  object-literal call scanning (issues #140, #141, #142).** Three defects the
  phase-9 LangSpec migration (#144) preserved for exact parity are now
  deliberately corrected:
  - A class field, interface property, or `const`'s `type_annotation` no longer
    carries the grammar's leading `: ` — `age: number` yields `number`, not
    `: number` — aligning TypeScript with the bare `type_field` convention the
    clike/constants/types walkers already use (#140).
  - An `abstract` method declared in an `abstract class` body
    (`abstract compute(): number;`) now emits a `Method` + `HasMethod` like a
    concrete method (bodiless, so no calls are scanned), so abstract members are
    visible in the graph — the same modeling Swift's bodiless
    `protocol_function_declaration` (#98) and Java's `abstract`
    `method_declaration` already use (#141).
  - An object-literal `const` (`const api = { get(u){ fetch(u) }, post: u => send(u) }`)
    now has its method and arrow-property bodies scanned for calls, keyed under
    the enclosing const's QN, so `fetch`/`send` produce `Calls` edges (#142).

- **C++ declaration names, and five C++ extraction-shape gaps (issues #123,
  #124). BREAKING for consumers of C++ nodes: names, labels, and qualified names
  change.** Re-index any C++ repository — a stored graph built before this
  release carries the old names and QNs.

  **Names came from the last parameter, not the declaration (#123).** The name
  search was a right-to-left DFS over the whole declarator, so it returned the
  deepest-rightmost identifier: `int freeFunction(int a, int b)` was named `b`,
  `Shape operator+(const Shape& other)` was `other`, and `void add(T item)` was
  `item`. Names now come from what the declarator BINDS, following the
  `declarator` field chain and never descending into the parameter list. This is
  the same fix #106 made for C, and it is now literally the same code: the search
  lives once in `walkers/declarator` and both C-family walkers drive it with a
  `DeclaratorNaming` row, so the skip stays data. `operator+` and `~Point` keep
  their declared spelling (an `operator_name` / `destructor_name` node IS the
  name; descending into it yielded `Point`, colliding with the constructor).

  **Enum members were dropped.** `enum Color { RED, GREEN, BLUE };` emitted a
  bare `Enum` with no members. Each member is now a `Constant` (`enum_entry=true`)
  scoped under its enum, matching the C model. `enum class` behaves identically.
  A member's name comes from its `name` field, so `GREEN = 5` resolves to `GREEN`.

  **Constructors and destructors were dropped.** In a class body the grammar
  spells them as a bare `declaration` (no return type), not a `field_declaration`,
  so the walker never saw them. They are now prototype `Method`s attached to their
  class.

  **`using X = Y;` was dropped.** An `alias_declaration` is a different node kind
  from the `using_declaration` the walker matched, so C++ type aliases were
  invisible. It is now a `TypeAlias` carrying the aliased type as
  `type_annotation` — the label this graph already uses for the same construct in
  TypeScript, Rust, and Go. `using namespace std;` remains an `Import`.

  **Data members were `Constant` + `Defines`; they are now `Field` + `HasField`**
  with a `type_annotation`, matching the flat C model. Every declarator is
  emitted, so `int a, b;` yields two fields (it previously yielded one, named `b`).
  Pointer and reference declarators unwrap to the bare member name.

  **Out-of-body definitions were scoped to the file.** `double
  geometry::Circle::area() const { … }` became a file-level `Function` named
  `area`, detached from its class. It is now a `Method` re-attached to the owner
  its qualifier names, with the matching `HasMethod` edge and `receiver_type`.

  Also fixed while in these files (boy-scout rule): a bodiless class/struct/enum
  specifier — a forward declaration such as `class Shape;` — emitted a duplicate
  node on the SAME qualified name as the real definition, spanning only the
  declaration line. A forward declaration declares no type and now contributes
  nothing, at file scope and in a class body alike. This is the guard #107 added
  for C, which C++ lacked.

  C++ ground truth: 41 nodes / 44 refs → 52 / 55. Every changed row was verified
  in both directions against an issue clause (the derivation is documented in
  `cpp_ground_truth.rs`); per-edge-kind F1 is 1.000, and `graph_accuracy` stays
  41/41.

- **A C++ function-pointer data member is a `Field`, not a method prototype
  (issue #135); the identical C defect is fixed too.** A member such as
  `void (*cb)(int);` has a `function_declarator` as its OUTERMOST declarator, so
  the prototype discriminator classified it as a `Method` (`is_prototype=true`).
  But a `pointer_declarator` sits between that `function_declarator` and the name
  (`(*cb)`), which makes it a pointer TO a function — data. Classification is now
  positional: a member is a prototype only when a `function_declarator` is reached
  with NO pointer/reference wrapper between it and the name, so `void (*cb)(int);`
  is a `Field` + `HasField` (`type_annotation="void"`) while `void f(int);` and a
  pointer-RETURN prototype (`int *g();`) stay `Method`s. **Consumer-visible for
  C:** the identical looseness misclassified a file-scope function-pointer
  variable (`int (*signal_handler)(int) = 0;`) as a prototype `Function`; the flat
  C walker does not model file-scope variables, so it now emits NOTHING for it —
  the single `Function|signal_handler#13` node and its `Defines` edge are removed
  from the C graph (`#13` was the highest `seq`, so no other QN shifts). The
  discriminator lives once in `walkers/declarator::binds_function_prototype`,
  driven by each family's `DeclaratorNaming` (`indirection_declarator_kinds`).

- **Objective-C: a typedef of an inline struct no longer drops the struct and
  its fields (issue #127).** `typedef struct Node { int v; } NodeT;` emitted ONLY
  `Constant|NodeT` — the walker never recursed the inline type in the typedef's
  `type` field, unlike the C walker (#107). It now also emits `Struct|Node` +
  `Field|v` (`HasField`), and an anonymous body (`typedef struct { int v; } T;`)
  is emitted under the alias with no duplicate `Constant`. **Consumer-visible:**
  the ObjC graph gains the previously invisible inline-struct types and fields
  (2 nodes / 2 refs on the parity corpus).

- **Objective-C: a keyword-selector method name is now the full selector
  (issue #128).** `- (int)areaWithWidth:(int)w height:(int)h;` extracted as
  `areaWithWidth` — only the first keyword — while message SENDS already
  reconstructed the full selector, an asymmetry. tree-sitter-objc shapes the
  selector as bare `identifier` keywords interleaved with `method_parameter`
  nodes (no `keyword_declarator`); the name is now reconstructed exactly as a
  send is, joining each keyword with a trailing `:` when there is at least one
  argument. **Consumer-visible/BREAKING for ObjC method names:** a keyword method
  is renamed to its full selector (`areaWithWidth:height:`) and a single-keyword
  selector keeps its colon (`shapeNamed:`); a unary selector (`start`) is
  unchanged. QNs and `HasMethod`/`Calls` edges re-key on the full selector.
  Re-index any Objective-C repository.

- **C preprocessor macros and inline struct definitions reach the graph
  (issue #107).** `#define MAX 10` and `#define SQUARE(x) ((x)*(x))` produced
  nothing at all, so macro-defined symbols were invisible to the graph and to
  cross-file resolution. They are now a `Constant` and a `Function`
  respectively — an object-like macro is a value, a function-like one is
  callable — both marked `macro=true` so a consumer can tell a preprocessor
  construct from a real C object. No `Calls` edges are invented from a macro
  body: a replacement list is unexpanded tokens, not an expression.

  A struct defined INLINE — `typedef struct { int x; } T;` or
  `struct Foo { int x; } var;` — carries its body in the outer node's `type`
  field, which the flat top-level scan never reached, so its fields were
  missing entirely. Both shapes now contribute their `Struct` and `Field`
  nodes. An anonymous body is emitted under its typedef alias (the alias is the
  only name that type has), and in that case no separate `typedef` `Constant`
  is emitted — two nodes on one qualified name would be a duplicate primary
  key.

  Guarded against the obvious over-correction: `typedef struct Point PointT;`
  REFERENCES an existing struct rather than defining one, and must not re-emit
  it. `struct_specifier` is the same node kind either way; only the presence of
  a `body` field distinguishes them. An earlier draft of this fix emitted a
  duplicate one-line `Point`, so that case is now a pinned negative control.

  `macro_object_kinds` / `macro_function_kinds` are `CFamilySpec` fields, so
  C++ and Obj-C inherit macro extraction as data when they migrate onto the
  same sub-table. Additive to the graph schema (existing labels reused); the C
  parity ground truth gained seven rows and lost none.


- **C functions are named by their declarator, not their last parameter
  (issue #106).** `int add(int a, int b)` extracted a `Function` named `b` —
  and so did its prototype. The old `find_identifier` was a LIFO stack-DFS that
  reached the parameter list before the declarator's own name and returned the
  deepest-rightmost identifier; the #60 phase-6 migration preserved it
  byte-for-byte to hold parity. Name resolution now follows the `declarator`
  field chain (pointer/array/parenthesized/function wrappers) to the identifier
  leaf and never descends into `parameters`, which is added to `CFamilySpec` as
  `parameters_field` so the skip is spec DATA that C++/ObjC inherit when they
  migrate onto the same sub-table.

  **Consumer-visible:** C `Function` names and their qualified names change
  (`app/main.c::b#3` → `app/main.c::add#3`), and call sites re-scope under the
  corrected QN. Resolver name-based lookups for C symbols were previously keyed
  on a parameter name. An already-indexed C repository keeps the old names until
  it is re-indexed; the graph is derived, so no migration exists or is needed.

  The defect was invisible on parameterless signatures (`int f(void)` always
  resolved correctly), so the regression tests pin the shapes that can observe
  it — named parameters, prototypes, pointer returns, storage-class specifiers —
  and keep `int f(void)` documented as the case that masked it. The C parity
  ground truth was updated by intent: exactly two `Function` rows and five
  `CallSite`/`Calls` QNs, every other row byte-identical.


### Added

- **Ruby support, and the shallow spec path that makes language count
  unbounded (issue #60, ADR-0056).** Adds `ShallowSpec` — a language described
  by node-kind lists and a grammar factory, nothing else — plus one generic
  walker that interprets it. Ruby is the first language added this way and the
  proof of the model: `src/parser/spec/ruby.rs` is a **data literal with no
  Rust logic at all** (no walker, no conventions impl, no trait, and no
  conditional anywhere in the extraction path that mentions Ruby), against
  143–265 lines of per-language Rust for each deep-path language. `.rb` files
  now index, yielding `Function`/`Method`/`Struct`/`CallSite` nodes and
  `Defines`/`HasMethod`/`Calls` edges.

  This closes #60's Done criterion ("one NEW language added purely via spec
  entry"), which the five ADR-0055 migrations did not: `LanguageConventions`
  declares six **required** methods, so an eleventh language could not compile
  without Rust. It also builds ADR-0055 §2's specified-but-unbuilt Tier 2.

  Two deliberate design choices, both asserted by negative tests:
  - **Shallow rows carry no visibility and no inheritance edges.** A name-case
    guess (uppercase ⇒ public) is right for Go and *wrong* for
    Java/Swift/Kotlin/C#, which carry visibility in modifier keywords; a
    plausible-but-false property is worse than an absent one (§13.1 F2).
  - **Ruby's `require` surfaces as a `Calls` edge, not a synthesised import.**
    Ruby has no import statement node — `require` is an ordinary call — so the
    graph reports what the grammar supports instead of inventing an edge.

  The walker stays free of per-language conditionals by two devices: import
  keywords are stripped by reading only **named** children (tree-sitter marks
  keywords unnamed, so no per-language keyword list is needed), and a
  grammar's callee position is named in the row (`callee_field`) rather than
  branched on — Ruby models `foo.bar` as `receiver` + `method`, so "first named
  child" would have recorded the receiver. That invariant is machine-checked:
  `shallow_walker_has_no_language_conditionals` fails if the module ever
  mentions a `Language` variant, with a companion test proving the check is not
  vacuous. This is the discipline the reference implementation lacks — measured
  at HEAD `97ce23f`, **126 of its 163 languages (77%) appear in `lang ==
  CBM_LANG_*` conditionals**, 176 sites across ~12,130 lines of extractor.

  Shallow rows get the **same** executable §8 validation as deep ones: the spec
  guard checks every Ruby node kind and field against
  tree-sitter-ruby 0.23.1's `node-types.json`, with a non-vacuity test so an
  empty registry cannot make it pass silently. No existing gate moved — five
  language parity suites, `graph_accuracy` 41/41, and `parser_fidelity` are
  unchanged, since the change is purely additive.

### Changed

- **Table-driven language specs — Rust migration (issue #60 phase 8,
  ADR-0055).** Migrated Rust off its hand-written walker onto the
  `src/parser/spec/` seam at exact parity, deleting `src/parser/rust/`
  (`mod.rs` + `extract/g1..g4.rs` + `extract/mod.rs`, 1649 LOC — the largest
  per-language walker in the tree) and the dead `src/rust_parser.rs`
  backward-compat shim. Parity is full 7-tuple node parity **in emission
  order** plus per-EdgeKind `F1 = 1.000` on Defines/HasMethod/HasField/
  HasVariant/Extends/Imports/DeriveImplements, pinned by
  `rust_parity_corpus.rs` + `rust_parity_tests.rs`: **61 nodes, 66 refs, 0
  parse errors**, captured from the hand-written walker before it was deleted.

  Rust fits none of the three existing structural shapes, so it carries a new
  `RustFamilySpec` sub-table + `rust_family` discriminator routed to
  `walkers/rust.rs` + `walkers/rust_types.rs` — the #109 (`clike`, flat C) and
  #125 (`cpp`, hybrid) precedent. `walk_defs`/`clike`/`cpp` and the seven
  languages riding them are untouched. What made Rust its own shape: derive
  attributes accumulate across siblings (and survive an intervening comment);
  an `impl` block emits no node and re-scopes its methods to the FILE, not the
  enclosing module; a trait requirement's body is unscanned while an `impl`
  method's is; `use` and `extern crate` emit *different* edge kinds from one
  language; and one call node can emit several call sites.

  Calls, imports and supertraits still ride the SHARED generic walkers. Three
  backward-compatible seam changes made that possible: `import_ref_kind` now
  receives the import statement (so `use` → `Defines` and `extern crate` →
  `Imports` can coexist), a new defaulted `extra_call_entries` hook lets one
  call node yield several call sites (the issue #87 higher-order-argument
  capture), and `WalkCtx` gained the host `file_path`. All seven prior
  languages' parity suites are unchanged. The spec guard now validates every
  `rust_family` node kind and field name against tree-sitter-rust 0.23.3's
  `node-types.json`, and was proven to fail loudly on a wrong kind before being
  reverted.

  Two pre-existing extraction behaviors are preserved deliberately (parity is
  the gate) and filed as separate behavior-changing follow-ups: an `impl` inside
  a module scopes methods to the file rather than the module (#130), and a trait
  requirement's default body is never scanned for calls (#131).
- **Table-driven language specs — TypeScript migration (issue #60 phase 9,
  ADR-0055).** Migrated TypeScript off its hand-written walker onto the
  `src/parser/spec/` seam at exact parity, deleting `src/parser/typescript/`
  (`mod.rs` + `extract/g1..g4.rs` + `extract/mod.rs`, 1089 LOC) — full 7-tuple
  node parity and per-EdgeKind `F1 = 1.000` (durable pin
  `typescript_parity_tests/`: 62 nodes, 78 refs). TypeScript is class-model-
  shaped but fits none of the existing lanes: six structural divergences the
  generic class-model arms cannot express without perturbing the six languages
  that ride them — class members are `Field`s (not `Constant`s as Java models
  them); a `variable_declarator` is polymorphic (arrow → a call-scanning
  `Function`, `const` → `Constant`, `let` → nothing); a call site emits TWO refs
  (`Defines` to the call-site node AND `Calls` to the callee); a getter/setter
  pair shares ONE QN with no dedup; a `type_alias_declaration` → `TypeAlias`;
  and a bare enum member → `Variant`. So TypeScript gets a dedicated
  `walkers/typescript/` walker driven by a new `TsFamilySpec` sub-table
  (`ts_family: Some(_)` routes `walk_defs` to it), exactly as C++ (#125) and
  Objective-C (#138) did for grammars that fit neither the flat `clike` walker
  nor the class-model arms. It is also the only language whose grammar depends
  on the file extension: a new `ts_language_by_ext` selects the `tsx` grammar
  for `.tsx`/`.jsx`/`.js`/`.mjs`/`.cjs` (JSX is only there) and `typescript` for
  `.ts`. The behavioral escape hatch lives in a `TsConventions` override (the
  recorded Risk-1 watch signal), and imports route through the generic
  `walk_imports` (edge kind `Defines`). The spec-validation guard now covers
  tree-sitter-typescript 0.23.2, including the `TsFamilySpec` node kinds. The
  schema file `lang_spec.rs` was split under the §4.1 cap: the four family
  sub-tables moved to `families.rs` (pure move, re-exported, no consumer import
  changed). Pre-existing defects in the deleted walker are preserved for parity
  and tracked separately: field/constant `type_annotation` includes the leading
  `: ` (#140), abstract method signatures inside a class body are dropped
  (#141), and object-literal method bodies are not scanned for calls (#142).
- **Generic walker split under the §4.1 size cap (issue #101, ADR-0055).**
  `src/parser/spec/walkers.rs` had grown to 880 lines across the
  Go/Python/Java/Kotlin/Swift migrations, over the 500-line hard cap. Split
  along concern boundaries into `src/parser/spec/walkers/`: `mod.rs` (WalkCtx,
  `parse_with_spec`, shared helpers, wiring), `defs.rs` (the `walk_defs`
  dispatcher + `emit_class`/`emit_def`/`emit_method_recv`/`emit_decorated`),
  `calls.rs`, `imports.rs`, `embedded.rs`, `types.rs` and `constants.rs`.
  Largest file is now 265 lines. Pure move — all 29 function bodies are
  byte-identical to the pre-split source modulo the visibility markers the
  module boundary requires and module-qualified call sites; no logic change,
  no public-contract change. Proven by the unchanged gates: five language
  exact-parity + per-EdgeKind F1 suites, `graph_accuracy` 41/41,
  `parser_fidelity`, 761 tests green.
- **Table-driven language specs — C migration (issue #60 phase 6,
  ADR-0055).** Migrated C off its hand-written walker onto the
  `src/parser/spec/` seam at exact parity, deleting `src/parser/c/`
  (`mod.rs` + `extract/g1..g2.rs` + `extract/mod.rs`, 465 LOC) — full 7-tuple
  node parity and per-EdgeKind `F1 = 1.000` (durable pin `c_parity_tests.rs`:
  37 nodes, 37 refs). C is the first **flat C-family** language: it does not fit
  the class-body-recursion model the generic walkers were built around (structs
  carry *fields*, not methods; names hide under wrapped declarators; enum members
  and typedefs are `Constant`s; prototypes are filtered `declaration`s;
  preprocessor conditionals wrap declarations). Rather than shoehorn it, C
  introduces a shared flat walker `walkers/clike.rs` driven by a new
  `CFamilySpec` sub-table (`c_family: Some(_)` routes `walk_defs` to it) — the
  reusable abstraction the future C++/ObjC migrations land on as two more data
  rows. The C-specific behavior lives in a `CConventions` override (147 code LOC,
  the recorded Risk-1 watch signal — in the Go–Java band): `#include` shaping,
  member-access callee extraction (`a->b`/`a.b` → `b`), and the `#{seq}` QN.
  `clike.rs` itself (≈290 code LOC) is **shared C-family infrastructure**, not a
  per-language override, and is the honest ADR Risk-#1 signal that C-family
  grammars need a structural (not just behavioral) escape hatch. The
  spec-validation guard now covers tree-sitter-c 0.23.4, including the
  `CFamilySpec` node kinds. Pre-existing defects in the deleted walker are
  preserved for parity and tracked separately: function/prototype names resolving
  to the last parameter (#106) and unextracted `#define` macros / inline struct
  bodies (#107).
- **Table-driven language specs — Swift migration (issue #60 phase 5,
  ADR-0055).** Migrated Swift off its hand-written walker onto the
  `src/parser/spec/` seam at exact parity, deleting `src/parser/swift/`
  (`mod.rs` + `extract/g1..g2.rs`, 523 LOC) — full 7-tuple node parity and
  per-EdgeKind `F1 = 1.000` (durable pin `swift_parity_tests.rs`: 51 nodes,
  51 refs). Swift's grammar diverges structurally from the JVM family and is
  handled by gated spec data plus a `SwiftConventions` override (184 code LOC,
  the recorded Risk-1 watch signal — between Kotlin's 173 and Python's 228):
  the `class_declaration` umbrella (class/struct/actor/enum/extension) refined
  by the `declaration_kind` field (`refine_class_label`), extensions marked
  `is_extension` with no conformance edges (`class_inheritance`);
  `init`/`deinit`/`subscript` routed through `function_node_kinds` with
  synthetic names + `member_kind` (`def_name`/`function_props`), the
  field-less subscript body reached via `function_body_kinds:
  ["computed_property"]`; `enum_entry` → `Variant` with `Defines`/`internal`
  and multi-name binding (`variant_edge_kind`/`variant_visibility`);
  `property`/`typealias` → `Constant` (`member_constants`). The generic walkers
  gained backward-compatible hooks (`def_name`, `variant_edge_kind`,
  `variant_visibility`), a multi-name `emit_variant`, and a body-field-first
  `call_scan_of` that confines the whole-node call-scan fallback to grammars
  with no named body field. The spec-validation guard now covers
  tree-sitter-swift 0.7.3 (ABI-15, unbumped). Pre-existing extraction gaps in
  the deleted walker are preserved for parity and tracked separately: no
  conformance/inheritance edges (#97), dropped protocol requirements (#98), the
  `Defines`/`internal` enum-member model (#99), and unscanned computed-property
  getter calls (#100).
- **Table-driven language specs — Kotlin migration (issue #60 phase 4,
  ADR-0055; PR #95).** Migrated Kotlin off its hand-written walker
  (`src/parser/kotlin/`) onto the spec seam at exact parity. Kotlin's
  ground-up `tree-sitter-kotlin-ng` grammar diverges from Java: one
  `class_declaration` kind for interface/enum/class disambiguated by content
  (`refine_class_label`), child-node bodies rather than a `body` field
  (`class_body_kinds`/`function_body_kinds`), a single supertype list →
  `Extends` (`class_inheritance`), `enum_entry` → `Constant` marked
  `enum_entry=true` (`member_constant`/`member_constants`), node-based
  visibility (`node_visibility`), and navigation-tail call callees (#29).
- **Kotlin `property_declaration` names extracted (issue #93, PR #96).** Class
  `val`/`var` and top-level vals — whose name is nested under a
  `variable_declaration` child below the direct-child identifier scan — are now
  emitted as `Constant`s. `member_constant` became `member_constants` (returns
  a `Vec`, supporting destructuring `val (a, b)`); the generic
  `emit_member_constant` iterates it.
- **Table-driven language specs — Java migration (issue #60 phase 3,
  ADR-0055).** Migrated Java off its hand-written walker onto the
  `src/parser/spec/` seam at exact parity, deleting `src/parser/java/`
  (`mod.rs` + `extract/g1..g2.rs`, ~440 LOC). Java is the first migrated
  language carrying the full OO spread the spec model must express as data:
  interfaces and annotations (→ `Trait`), enums with constants (→ `Enum` +
  `Variant`/`HasVariant`), records (→ `Struct`), and class-member fields (→
  `Constant`). The generic walkers gained five (empty-for-Go/Python) spec
  slices for that spread — `interface_node_kinds`, `enum_node_kinds`,
  `variant_node_kinds`, `variable_field_kinds`, `body_wrapper_kinds` (plus
  `variable_declarator_kind`) — so the class emitter now maps a node kind to a
  Struct/Trait/Enum label, recurses transparently through wrapper members
  (Java's `enum_body_declarations`), and emits enum variants and member-field
  constants, all as data-gated arms (no bespoke walker). The two genuinely
  *behavioral* divergences live in a `JavaConventions` override (152 code LOC
  vs Go's 112 and Python's 248 — the recorded Risk-1 watch signal: between the
  two, richer than Go but simpler than Python, the data/behavior split held):
  modifier-keyword visibility (`public`/`private`/`protected`, read from the
  node, not the name — the generic `node_visibility` hook, defaulting to the
  name-based rule) and a SPLIT inheritance model (`extends` one superclass →
  `bases`/`Extends` vs `implements` an interface list → `implements`/
  `Implements`, via the new `class_inheritance` conventions hook whose default
  reproduces Python's single-list `bases`/`Extends`). Per-EdgeKind parity held
  at F1 = 1.000 (Defines/HasMethod/Imports/Calls/Extends/Implements/HasVariant)
  against a full-7-tuple committed parity test that is the pre-migration
  walker's exact output; Go's and Python's parity are unchanged. The spec-
  validation guard now covers tree-sitter-java too. No graph-schema, MCP-API,
  or consumer change; the remaining seven languages stay on their hand-written
  walkers (strangler-fig, one language per step).
- **Table-driven language specs — Python migration (issue #60 phase 2,
  ADR-0055).** Migrated Python off its hand-written walker onto the
  `src/parser/spec/` seam at exact parity, deleting `src/parser/python/`
  (`mod.rs` + `extract/g1..g3.rs`, ~780 LOC). Python is the ADR's "richer-than-
  CBM" language (Risk #1): its underscore visibility, `UPPER_SNAKE` constant
  filter, `is_async`/decorator properties, `@property`/`@setter` QN dedup, and
  three-kind import structure (import / from / `__future__`, with dotted /
  aliased / wildcard children) all live in a `PythonConventions` behavioral
  override (248 code LOC vs Go's 112 — the recorded Risk-1 watch signal: ~2.2×,
  richer but still one behavioral trait through the shared walkers, no bespoke
  walker), while the structural node kinds are a data row. The generic walkers gained context-based methods
  (a free-function node inside a class body is a method), class-body recursion
  with base-class `Extends`, decorator unwrapping, and a field-based constant
  path — each gated by (empty-for-Go) spec slices, so no per-language walker is
  added. Per-EdgeKind parity held at F1 = 1.000 (Nodes/Defines/HasMethod/
  Imports/Calls/Extends) across all 41 `graph_accuracy` Python fixtures plus a
  full-tuple committed parity test; Go's parity is unchanged. The spec-
  validation guard now covers Python's grammar too. No graph-schema, MCP-API,
  or consumer change. The phase-1 `walk_value_decl` `||`→`&&` equivalent-mutant
  note is removed: Python's `UPPER_SNAKE` filter makes that guard observable, so
  the mutant is now killed by a lowercase-module-assignment negative assertion.
- **Table-driven language specs — scaffold + Go migration (issue #60 phase 1,
  ADR-0055).** Introduced `src/parser/spec/`: a `LangSpec` data row (structural
  node kinds per concern + grammar factory + embedded list), a
  `LanguageConventions` behavioral trait, a registry, and generic walkers
  (`walk_defs`/`walk_calls`/`walk_imports`/`walk_embedded`) that produce the
  unchanged `ParseResult`/`ExtractedNode`/`ExtractedRef` contract. Go is the
  first language migrated: its hand-written `src/parser/go/extract/*.rs` walkers
  are deleted and replaced by one spec row plus two Go-specific predicates, at
  exact per-EdgeKind parity (Defines/HasMethod/HasField/Imports/Calls F1 =
  1.000, unchanged). A spec-validation guard loads each grammar's
  `node-types.json` and asserts every node-kind string in every spec is real,
  turning a stale row from a silent symbol-drop into a loud test failure. No
  graph-schema, MCP-API, or consumer change; the other nine languages stay on
  their hand-written walkers (strangler-fig, one language per step).

### Added

- **Falsifiable head-to-head evaluation — graph tools vs Grep/Glob/Read baseline
  (issue #64).** New `benchmarks/eval_headtohead/` benchmark crate: a
  **pre-registered** (`PRE_REGISTRATION.md`, committed before execution),
  two-condition evaluation answering the same 20 questions (5 capability
  dimensions × 4 languages: Python, TypeScript, Go, Rust) with (a) AP graph tools
  and (b) a competent `Grep`/`Glob`/`Read` baseline, over a committed,
  content-hashed corpus. Drives the real library (index → resolve → cluster →
  search / impact / processes / query). Reports precision / recall / F1 (vs a
  ground truth authored into the corpus), token proxy, and tool-call count —
  **each with dispersion** (mean ± sample stdev), aggregate and per-dimension /
  per-language. Published numbers (`results.json`, `raw_results.json`,
  regenerable by `reproduce.sh`, no network / no API key): graph precision
  **1.00 ± 0.00** vs baseline 0.65; **17.4×** fewer tokens; **5.2×** fewer tool
  calls. Pre-registered H1/H2/H3 **SUPPORTED**; **H4 (recall) FALSIFIED** and
  reported as such (graph recall 0.83 vs 1.00 — AP misses a Go entry point, some
  cross-language type-usage edges, and a Rust higher-order call; the four lost
  questions are in `raw_results.json`). The blinded LLM-as-a-Judge answer-quality
  leg is **config-gated** (`AP_EVAL_JUDGE_CMD`); its absence is reported loudly,
  never silently stubbed, and its blinding + un-blinding are unit-tested with a
  mock judge. README gains a "Falsifiable evidence" section tracing every claim
  to a `results.json` field (§8). Timing stays out of CI (issue #74 lesson);
  `cargo test` gates only harness correctness + determinism.
- **Infrastructure-as-code indexing (issue #63).** The indexer now maps a
  repository's deployment surface into the graph as first-class material, in a
  post-pass that mirrors `light_link` (runs after every File node exists; never
  touches File nodes). New `src/indexer/iac/` module (dependency-free parsers —
  no new YAML crate; a hand scan gives precise parse-gap control, matching
  DeusData/codebase-memory-mcp `pass_infrascan.c` / `pass_k8s.c`):
  - **Dockerfiles** → an `IacResource` (kind `Dockerfile`) carrying base image,
    stages, exposed ports, entrypoint/cmd, workdir; `IacImage` nodes per `FROM`
    image; `COPY`/`ADD` local sources linked to their `File`.
  - **Kubernetes manifests** → one `IacResource` per `---`-separated document
    (`apiVersion`/`kind`/`name`/`namespace`), container `image:` as `IacImage`,
    and heuristic `ConfigMap`/`Secret`/`Service` name-matches + image→Dockerfile
    directory matches as reference edges.
  - **Kustomize overlays** → an `IacModule` per `kustomization.yaml`, with
    `IMPORTS` edges to referenced resources/bases/patches (overlay→base as
    module→module, resource paths as module→File).
  - All reference edges carry `(confidence, resolution_method)`: heuristic
    resolutions are `< 1.0` and unresolved references produce no edge (misses
    reported, not faked). `get_impact`/`change_impact` traverse them (the
    `Imports_*` naming plugs into the existing reverse-dependency walker).
  - Multi-document YAML is enumerated; Helm-templated (`{{ }}`) and malformed
    manifests are recorded as `parse_incomplete` gaps in the `#57` coverage
    sidecar (visible in `query_graph(graph="missed")`), never silently dropped.
  - Integrated with incremental re-indexing (`#62`): IaC nodes are
    `<file-rel>::`-prefixed, so editing one manifest re-processes only that file
    via the existing per-file symbol purge; cross-file edges target stable File
    nodes so an unchanged referencer's edge is never collaterally dropped.
  - Fixed a latent `get_impact` bug surfaced by this work: the reverse walker
    bound `qualified_name` on every edge endpoint, which raised a hard lbug
    Binder exception (silently dropping the whole query) for labels lacking that
    column — so File-targeted/-sourced dependents, including plain
    `Imports_File_File` light-links, never surfaced. The walker now gates the
    `qualified_name` reference on `graph_store::label_has_qualified_name`.

- **Team-shared graph artifact (issue #55).** `index_codebase` gains three
  optional booleans (all default `false`, so existing behavior and the
  `core`/`core8` profiles are unchanged):
  - `export_artifact` — after a successful index, write a `tar → zstd`
    snapshot of the graph to `<path>/.automatised-pipeline/graph.zst` plus a
    `graph.meta.json` sidecar (schema version, git sha, tool version,
    node/edge counts), and append a `.gitattributes`
    `.automatised-pipeline/graph.zst binary merge=ours` entry so the committed
    blob never produces merge conflicts. Single high-compression tier (zstd-9);
    the reference's fast zstd-3 tier is deferred until AP grows a file watcher
    to call it (no caller-less code). Export failure is logged but does not fail
    the index.
  - `bootstrap` — when there is no local graph but a committed artifact is
    present, decompress the snapshot instead of cold-indexing so a fresh clone
    skips the full index. **Staleness contract:** the artifact's git sha is
    compared with the repo's current HEAD — (a) equal → import; (b) different →
    by default REFUSE and run a full index, logging how many commits behind the
    artifact is (`git rev-list --count`) and returning a `bootstrap_skipped`
    object; (c) with `accept_stale: true` → import anyway and return a
    `stale_artifact` `{artifact_sha, head_sha, commits_behind}` report so a
    stale graph can never be mistaken for a fresh one. Import failure falls back
    to a full index explicitly (logged), never a silent partial graph.
  - `accept_stale` — opt in to importing a stale snapshot (see above).
  - New `src/artifact.rs` (infrastructure module; std + `tar` + `zstd` +
    `serde` only, no `lbug`/`GraphStore` coupling). Decompression is capped at
    64 GiB and `tar` unpack rejects `..`/absolute paths, so a malicious
    committed artifact cannot path-traverse or exhaust disk on bootstrap. The
    sidecar `commit` field is validated as a hex sha before it reaches
    `git rev-list` (arg-injection guard). Reference shape:
    DeusData/codebase-memory-mcp `src/pipeline/artifact.c`.
  - Integration test `tests/artifact_bootstrap.rs` (fresh-clone import matches
    the cold index query-for-query; staleness computation) plus handler tests
    `src/main.rs::artifact_bootstrap_tests` for the refuse-and-reindex (b) and
    accept-stale (c) paths.
  - **Known gap (tracked, not silent):** the reference's *incremental fill after
    import* is blocked on AP having no incremental (changed-files-only) indexer;
    filed as #62. Until then, a stale artifact triggers a full re-index (or an
    explicit `accept_stale` import), which is correct but not yet optimal.

### Security

- **A private disclosure path that survives a settings change (issue #159).**
  SECURITY.md named exactly one way to report a vulnerability — GitHub's
  private advisory form — and that feature was switched off, so a reporter
  without write access who followed the instructions arrived at a page they
  could not use. Private advisories are now enabled
  (`gh api repos/cdeust/ai-architect-mcp-codebase/private-vulnerability-reporting`
  → `{"enabled":true}`), and SECURITY.md names a **fallback that does not
  depend on a GitHub feature flag**: `hello@ai-architect.tools`, under the
  same per-severity SLA. The disclosure timeline accepts either channel.

  No OpenPGP key is advertised alongside the address. Publishing one the
  maintainer cannot reliably decrypt with would turn a working plaintext
  channel into a broken encrypted one, so the document says so explicitly
  rather than leaving a reporter to guess.

  `.bestpractices.json`: `vulnerability_report_private` cites the fallback,
  and `achieve_passing` no longer names it as the outstanding exception —
  every passing-level criterion is now Met or N/A. The criterion tally in
  the entry above was corrected with it (93/7 → 94/6 overall, and the
  passing tier from 59 Met / 1 Unmet to 60 Met / 0 Unmet).

- **GitHub-native supply-chain controls enabled on the repository (issue
  #162).** Three controls that were switched off are now on, each verified
  through the API rather than the settings page:
  - **Secret scanning** and **push protection** — the previous evidence for
    "no leaked credential" was a manual scan run on one day, which is a
    snapshot. Push protection is the standing control: it rejects the push
    that would introduce a secret, instead of finding it afterwards. The
    first full-history scan raised **zero** alerts.
  - **Dependabot alerts** and **Dependabot security updates** — the daily
    `cargo audit` / `cargo deny` job stays the load-bearing advisory gate,
    but it only runs on its schedule; GitHub's security-update PRs are
    raised as soon as an advisory is published. Alerts had to be enabled
    first: security updates depend on them and the endpoint returned 404.

  Verification (`gh api repos/cdeust/ai-architect-mcp-codebase --jq
  '.security_and_analysis'`): `secret_scanning`,
  `secret_scanning_push_protection` and `dependabot_security_updates` all
  report `enabled`. `.bestpractices.json` drops the two
  "currently disabled" disclosure clauses this closed, in
  `no_leaked_credentials` and `dependency_monitoring`.

  Not enabled, and not claimed: `secret_scanning_non_provider_patterns` and
  `secret_scanning_validity_checks`. Validity checks transmit candidate
  secrets to the issuing provider to test whether they are live, which is a
  different privacy posture than this repository documents, and neither is
  part of issue #162's acceptance criteria.

### Added

- **A coverage floor that actually fails the build, and a README badge that
  cannot lie about it (issue #160).** Statement coverage was measured but
  ungated: the figure came from a hand-run command, so a change dropping it
  to 74% would have merged green while `.bestpractices.json` went on
  answering the OpenSSF silver criterion `test_statement_coverage80` **Met**.

  New CI job `cargo llvm-cov (80% line floor)` runs `cargo llvm-cov
  --workspace` on every pull request and push to main and fails below
  `--fail-under-lines 80`. It is a required status check on `main`. 80 is not
  a tuning knob — it is the threshold the OpenSSF criterion names.

  New gate `scripts/check_doc_claims.py` (stdlib-only, 20 unit tests covering
  every arm) compares the README's advertised coverage against what that job
  just measured, and fails when the badge **overstates**. It caught the badge
  on its first run: advertised 81.59%, measured 81.56%.

  The badge is now required to be a **whole** percentage. Pinning it at
  81.56 would have been exact for one commit and overstated by the next
  hundredth-point dip — a gate that reddens for no reason gets disabled. A
  whole-percent badge is honest for a full point of movement, which is also
  where the one-point staleness tolerance comes from rather than being picked.
  Badge now reads **81%** against a measured 81.56%.

  Worth recording: the same workspace measures **81.07%** on macOS aarch64 and
  **81.56%** on the Linux CI runner. The advertised number is the Linux CI
  figure, because that is the one a gate re-measures on every change.

## [0.8.2] — First complete four-platform release (Windows asset ships)

A CI-only patch release (PR #52). No library or server code changes.

### Fixed

- **Windows tarball step no longer exits 127 on a missing `shasum`
  (PR #52).** The v0.8.1 windows leg built `automatised-pipeline.exe`
  (49m53s, lbug's C++ core compiling cleanly under MSVC) and then died
  in *Package tarball + sha256*: contrary to the step's comment, Git
  Bash on `windows-latest` ships no `shasum`. The step now prefers
  `sha256sum` (coreutils — Linux and Git Bash) and falls back to
  `shasum` (macOS). This was the last failing step on the Windows leg,
  making this tag the first expected to publish all four platform
  assets: macos-aarch64, linux-x86_64, linux-aarch64, windows-x86_64.
- **`server.json` mcpb `fileSha256` verified against the published
  asset** (pattern established in 0.8.1: placeholder in the release PR,
  pinned post-release from the `.mcpb.sha256` asset).

## [0.8.1] — Fix: Windows release build past zstd-sys

A CI-only patch release (PR #50). No library or server code changes.

### Fixed

- **Windows release leg no longer dies in `zstd-sys` (PR #50).** The
  release workflow set `ZSTD_SYS_USE_PKG_CONFIG=1` at the job level, so
  it reached all four matrix legs. When that variable is set, zstd-sys
  *requires* pkg-config and panics if it is missing (`build.rs:60`,
  exit 101) instead of building its vendored static zstd —
  `windows-latest` ships without pkg-config, so the v0.8.0 run lost its
  Windows asset (run 29975233898). The variable only exists to fix the
  Linux-specific duplicate-libzstd-symbol conflict between zstd-sys and
  lbug under rust-lld; it now lives on a Linux-gated Build step and is
  genuinely unset (not empty) on macOS/Windows, whose legs build the
  vendored static zstd as zstd-sys intends.
- **`server.json` points at the v0.8.1 `.mcpb` with a verified
  `fileSha256`.** The 0.8.0 entry carried a stale hash that did not
  match the released bundle (the hash is only knowable after the
  release workflow packs the asset; it is now corrected post-release
  against the published `.mcpb.sha256`).

## [0.8.0] — Distribution: core tool profile, crates.io, cross-host installs

A distribution-focused release (PRs #47, #48): the server now ships a
lean 8-tool profile for outside agents, publishes to crates.io as
`ai-architect-mcp`, adds an experimental Windows release build, and
documents installation on every major MCP host.

### Added

- **`core|full` tool profiles — 8 agent-facing tools behind `--profile
  core` (PR #48).** The server registers 24 MCP tools, but half are
  internal pipeline stages (finding → PRD vocabulary) that only the
  ai-architect orchestrator calls. The `core` profile exposes the 8 an
  outside agent needs: `health_check`, `analyze_codebase`,
  `search_codebase`, `get_context`, `get_symbol`, `get_impact`,
  `query_graph`, `detect_changes`. Selection: `--profile core|full` flag
  beats the `AP_PROFILE` env var; the default remains `full` (shrinking
  the default tool surface is a breaking change reserved for the next
  major bump). A tool hidden by the profile is indistinguishable from a
  nonexistent tool, and `health_check` derives its tool count from the
  active profile's registry.
- **crates.io publication as `ai-architect-mcp` (PR #48).** Adds the
  registry metadata (license, repository, homepage, readme, 5 keywords,
  categories) and whitelist packaging (`/src/**`, `Cargo.toml`,
  `README.md`, `LICENSE` — anchored patterns keep benches/corpora,
  stages/, test fixtures, and CI config out: 110 files, 310 KiB
  compressed). The installed binary stays `automatised-pipeline`;
  `cargo install ai-architect-mcp` is now the cross-host install path.
- **Experimental `windows-x86_64` leg in the release build matrix
  (PR #48).** Marked `continue-on-error` so a Windows toolchain breakage
  never blocks the macOS/Linux release; not bundled into the `.mcpb`
  (Claude Desktop's installer contract only resolves macos/linux
  layouts). Promote to a required leg once a tagged release produces a
  working artifact.
- **Cross-host install docs.** README section covering Gemini CLI
  (including extension install via the new `gemini-extension.json`),
  OpenAI Codex CLI, Cursor, Windsurf, and VS Code, all on the `core`
  profile. The registry-ownership line (`mcp-name:
  io.github.cdeust/ai-architect-mcp-codebase`) is now visible README text in
  a Registry section, not an HTML comment only.

### Fixed

- **Registry metadata (PR #47).** LICENSE is verbatim MIT again — the
  descriptive preamble and algorithm-attribution note moved to the README
  license section, so GitHub licensee (and every directory reading the
  GitHub license API) detects MIT instead of NOASSERTION. `server.json`
  migrated to the 2025-12-11 registry schema
  (`registryType`/`fileSha256`/`websiteUrl`) required by mcp-publisher,
  and now carries the real `.mcpb` sha256 instead of a placeholder.

## [0.7.0] — Resolver correctness overhaul

Five defect clusters in the resolution pipeline, found by auditing an
anomalously low `resolution_rate` (0.23) on a large Kotlin/Android codebase
and filed as issues #28–#32; fixed in PRs #33, #34, #35, #37, #41 (plus
cleanups #38, #39). Also ships the workspace-wide clippy cleanup and its CI
enforcement gate (issues #40, #42; PRs #43, #45).

### Changed

- Workspace-wide `cargo clippy --all-targets -- -D warnings` is now clean —
  38 pre-existing violations fixed across `ai-architect-mcp` (lib, bin, test
  binaries) and `benches/harness`, including parameter-object extractions for
  `dfs_iterative`/`build_report`/`resolve_one_implements` and named type
  aliases replacing nested-tuple soups; behavior-preserving, zero test
  assertions modified (#40, #42, PRs #43, #45).
- New CI job enforces clippy `-D warnings` (workspace-wide) + `cargo fmt
  --check` on every PR, closing the enforcement gap that let the backlog
  accumulate (#42, PR #45).

### Fixed

- **`resolution_rate` is now arithmetically sound and idempotent (issue
  #28, PR #33).** Previously it could exceed 1.0 (macro resolutions entered
  the numerator but never the denominator; the Uses phase counted Field
  rows against per-type-identifier edges), collapsed toward 0 on a second
  `resolve_graph` run over the same graph (already-persisted edges were
  skipped as duplicates instead of counted as resolved), and
  `resolve_extends` counted failed inserts as successes. Every phase now
  reports through a uniform counting contract (`resolved + unresolved ==
  total_refs`, enforced by a debug assertion), `EdgeBuffer` distinguishes
  inserted / already-persisted / duplicate-in-run, and extends edges route
  through the shared buffer. **Rates reported by earlier versions are not
  comparable to 0.7.0 rates.**
- **One evidence-based ambiguity policy for all resolution paths (issue
  #30, PR #34).** Whether a callee resolved — and with what confidence —
  used to depend on its surface spelling: unqualified ambiguous callees
  were dropped as `"no target found"` while qualified ones silently took
  `candidates[0]` (indexing-order-dependent) with confidence 1.0. The new
  `ambiguity_policy` module is the single decision point, with confidence
  monotone in evidence strength (UniqueGlobal 0.95 > ImportMatch 0.90 >
  SameFileUnique 0.85 > PackageProximity 0.70). Genuinely ambiguous
  references are recorded as `ambiguous (N candidates)` — never guessed,
  never mislabeled. A deterministic-tiebreak variant was measured against
  the ground-truth accuracy fixtures, found to regress Python Calls F1
  (1.0 → 0.5), and removed (PR #38).
- **Kotlin import extraction actually works (issues #29/#31, PRs #35/#37).**
  The parser queried a tree-sitter node kind (`import_header`) that does
  not exist in the pinned `tree-sitter-kotlin-ng` v1.1.0 grammar (real
  kind: `import`), so no Kotlin import had ever been extracted — graphs
  built by earlier versions have no Kotlin import edges at all.
- **Kotlin ambiguous unqualified calls resolve via import and package
  evidence (issue #29, PR #37).** The parser now preserves real
  package/object qualifiers (`com.foo.bar.process`, `Utils.process`) while
  discarding value receivers (`viewModel.load`) so they structurally cannot
  false-match; a two-pass evidence strategy (package-keyed, then
  file-based) feeds the ambiguity policy without touching File-node
  linkage.
- **JVM/Android ecosystem imports classify as external (issue #31, PR
  #35).** The Kotlin external-prefix list covered only
  `kotlin/kotlinx/java/javax/jakarta`; `androidx.*`, `com.google.*`,
  `retrofit2.*`, `okhttp3.*` and the rest of the well-known ecosystem were
  mislabeled `"no target found in graph"`. Externally-classified references
  are also now filtered out of cross-repo bridge candidate counting (two
  independent defenses).

### Changed

- **`resolve_calls` decomposed along its concerns (issue #32, PR #41)** —
  resolution, edge-kind reclassification, validation, and metric counting
  are separately readable/testable stages instead of one 80-line loop.

### Fixed — infrastructure and `prepare_prd_input` grounding

- **Production `GraphStore` opens no longer reserve lbug's unbounded 8 TiB
  default per instance (issue #25).** PR #24 (issue #21) bounded
  `max_db_size` for `cargo test` only, via `AP_LBUG_TEST_MAX_DB_SIZE` in
  `.cargo/config.toml`; production code paths still resolved through
  `SystemConfig::default()`'s sentinel, which lbug's C++ core substitutes
  with `DEFAULT_VM_REGION_MAX_SIZE = 1 << 43` (8 TiB) per `Database::new`.
  With `graph_cache::MAX_CACHED_GRAPHS = 8` entries live in the read-path
  cache at once, that was a 64 TiB worst-case virtual-address reservation.
  Fix: `graph_store::system_config()` now resolves a new
  `AP_LBUG_MAX_DB_SIZE` production override (falling back to a measured 8
  GiB default — see the README's "Configuration — `max_db_size`" section
  for the full measurement table and sizing derivation) when the test-only
  var is absent, validating either var (power of two, ≥ 8 MiB per lbug's
  `BufferManager::verifySizeParams`) with an actionable error rather than a
  silent fallback. Worst case at the cache cap: 8 × 8 GiB = 64 GiB — a
  1024x reduction from the pre-fix 64 TiB. Regression guard:
  `graph_cache::tests::prod_default_bound_opens_max_cached_graphs_simultaneously`
  opens `MAX_CACHED_GRAPHS` real `GraphStore`s under the production default
  bound, keeps every handle simultaneously live, and exercises the cache's
  fingerprint/eviction path at that exact byte count.

- **Isolation-site audit (issue #25 follow-up): 46 test fixture/output
  directories derived their path from `std::env::temp_dir().join(format!(
  "{prefix}_{}", std::process::id()))`, an issue-#21-class defect the
  original #21/#24 sweep missed.** Found via a soak run that hit
  `tests/multilang_integration.rs`'s `test_multilang_auto_index` and
  `test_language_filter_rust_only` both failing with "Found duplicated
  primary key value sample.rs / sample.py". Root cause: `std::process::id()`
  is identical for every `#[test]` in one binary (all run as threads of one
  process, so it disambiguates nothing beyond a differing literal prefix)
  and, more importantly, can repeat across separate process invocations
  under OS PID reuse — a real risk under a tight back-to-back soak, where a
  leftover DB from a prior run's process can collide with a new run that
  gets the same recycled PID. Fix: every site now derives its directory via
  `tempfile::Builder::new().prefix(tag).tempdir().expect(..).keep()` — a
  cryptographically-random suffix that depends on neither the thread nor
  the OS PID; `.keep()` hands the already-created directory to each test's
  existing manual cleanup instead of auto-deleting it on drop. Full audit
  table (file:line, prior derivation, verdict) is in the issue #25 PR body.

- **`prepare_prd_input` now uses the hybrid BM25/vector search index when one
  exists, instead of always running the substring-only fallback scorer
  (issue #18).** `search_and_classify` (`src/prd_input/matching.rs`)
  unconditionally passed `index_dir: None` to `search::search_graph`
  regardless of whether `analyze_codebase` had already built a
  `search_index/` next to the graph — Stage 4 recall was capped at the
  weakest matcher unconditionally, even when Stage 3d's `search_codebase`
  on the same graph used the real hybrid index. Fix: extracted
  `search::resolve_search_index_dir` (the sibling-`search_index/`-directory
  logic previously inlined in `do_search_codebase`, `src/main.rs`) as the
  single source of truth for resolving a graph's index directory, and
  `prepare_prd_input` now calls it and threads the result through
  `search_and_classify` → `search_hits`. When no index exists, the fallback
  to substring search is now explicit and always logged
  (`eprintln!("[ap] prepare_prd_input: no search_index found ...")`) —
  never silent. Measured on a fixed fixture (`src/prd_input/matching_tests.rs::
  test_issue18_hybrid_index_reduces_spurious_candidates`): substring
  fallback (pre-fix behavior) surfaced 2 spurious `candidate_symbols` from
  unrelated filler words in the description; the hybrid index (post-fix)
  surfaced 1 on the identical graph and description — source: measured on
  2026-07-15, that test's fixture. The 2→1 count is specific to that small
  fixture, not a guaranteed reduction ratio for arbitrary descriptions/graphs
  — the regression test itself asserts `before >= after`, not a fixed delta.

### Changed — `prepare_prd_input` tool schema, `preparer_version` 1.1.0 → 1.2.0

Additive only. `prd_context` gains a new `search_backend` field —
`"hybrid"` when the search index was found and used, `"substring_fallback"`
when none was found — so consumers can see which scorer produced
`matched_symbols`/`candidate_symbols` for a given run.

- **`prepare_prd_input` (feature mode) no longer presents lexical substring
  matches as verified grounding (issue #14).** The matcher ran every
  natural-language word from the description through the graph search with
  `min_score: 0.0` and folded every hit into `matched_symbols` next to a
  bundle-level `verified: true`, so an accidental substring collision (e.g.
  the word "anchor" hitting `_CONCRETE_ANCHOR`) was indistinguishable from a
  real identifier reference. Measured proof: a genuine partial-word hit and
  a false-positive substring hit score IDENTICALLY under the existing scoring
  formula at equal substring-to-name ratio, so no score threshold can tell
  them apart — the fix classifies every hit's `match_mode` (verbatim exact
  citation / exact name match / lexical-only) instead.

### Changed — `prepare_prd_input` tool schema, `preparer_version` 1.0.0 → 1.1.0

**Consumed by `prd-spec-generator` — read this before bumping the pinned AP
version.** All changes are additive to the JSON shape; the semantic change
below is the one to check for in integrating code.

- **`matched_symbols` semantics changed: it can now be empty where it
  previously would not have been.** A description with only lexical
  (non-exact) word overlap against the graph now yields `matched_symbols:
  []` rather than a list of unverified guesses — an empty array is the
  correct, expected output when nothing can be verified, not a bug or a
  sign the pipeline failed. Any consumer that treated a non-empty
  `matched_symbols` as a given must handle the empty case.
- **New per-symbol fields** on every `matched_symbols` entry: `match_mode`
  (`"verbatim"` — identifier cited in the description in backticks and
  resolved exactly; `"exact_name"` — a description word equals the symbol's
  name/qualified-name tail exactly) and `confidence` (the raw search score;
  informational only — trust is carried by `match_mode`, not this score).
- **New `candidate_symbols` array** (`prd_context.candidate_symbols`, same
  shape as `matched_symbols` plus `match_mode: "lexical"`): substring/fuzzy
  hits with no exact-identity evidence. Never folded into `matched_symbols`
  or into `impacted_communities`/`impacted_processes`. Exposed for
  visibility only — do not treat as verified.
- **New `candidate_symbol_count`** field on the `prepare_prd_input` tool
  response, alongside the existing `matched_symbol_count`.
- Cite identifiers in backticks in finding/feature descriptions to get
  verbatim-priority grounding — this is now the reliable way to guarantee a
  specific symbol appears in `matched_symbols`.

## [0.5.0] — Cross-repo bridge: link per-repo graphs at query time

First tagged release since v0.2.2; folds in the untagged 0.3.0 and 0.4.0 work
(those bumped Cargo.toml but were never tagged, so no binaries shipped).

### Added

- **Cross-repo bridge (`src/bridge.rs`).** Links separate per-repo property
  graphs at QUERY TIME via a caller-supplied `sibling_graphs` argument — no
  super-graph merge, no re-index. A reference that dangles in repo A (no local
  definition) is resolved against registered sibling graphs on demand.
  - `resolve_definition` (forward): an unresolved local ref → its definition in
    a sibling repo. Surfaces in `get_symbol`'s miss path as repo-tagged
    `foreign_definitions`.
  - `foreign_callers` (reverse): sibling call sites of a local symbol. Homonym-
    safe — a sibling that locally defines the same short name is skipped, so a
    local call is never mis-reported as cross-repo. Surfaces in `get_impact` as
    a `foreign_callers` section kept distinct from local blast radius, flipping
    the epistemic boundary to lower-bound (name-matched, confidence 0.50).
  - `resolve_graph` reports `cross_repo_resolvable` (how many unresolved refs a
    sibling can define) + a sample.
  - `search_codebase` federates the query across siblings into a bounded,
    repo-tagged `foreign_results` section; the primary cursor stays exact.
  - Optional `sibling_graphs` arg added to all five tool schemas; absent → no-op
    (fully backward compatible). `get_processes` accepts it for API symmetry but
    is documented as not-acted-on (intra-graph by construction; cross-repo would
    require the forbidden super-graph).
- **(0.4.0) Cursor pagination on all bounded reads** — truncation becomes
  pacing across `get_processes`, `get_impact`, `search_codebase`.
- **(0.3.0) Bounded-io** — byte-budgeted MCP responses + read-path graph cache.
- **(0.3.0–0.4.0) Multi-language resolver** — `LanguageProvider` trait lights up
  7 dormant grammars (C/C++/Go/Java/Kotlin/ObjC/Swift); process-grouped search
  via an additive `by_process` index.

## [0.2.2] — Remove the search-index env-var channel (flaky-test root cause)

### Fixed

- **Root-caused the `stage3d_hybrid_search` flake.** v0.2.1 serialized the
  tests with a mutex — a band-aid. The structural cause was that
  `do_search_codebase` passed the search-index directory to
  `search::search_graph` through the PROCESS-GLOBAL env var
  `AA_SEARCH_INDEX_DIR`, a hidden channel that races across any parallel
  callers (and was wiped+rebuilt mid-read → tantivy `FileDoesNotExist`).
  `search_graph` now takes `index_dir: Option<&Path>` as an explicit
  parameter; the env var and `find_search_index_dir` are deleted. The test
  mutex is removed — the four tests run fully parallel, each passing its own
  index dir (verified 3× green). source: dijkstra root-cause audit.

## [0.2.1] — Release hygiene + flaky-test fix

### Fixed

- **CI flake in `stage3d_hybrid_search`.** The four hybrid-search tests share
  the process-global `AA_SEARCH_INDEX_DIR` env var; cargo runs them on parallel
  threads, so they stomped each other's index path and `build_search_index`
  wiped a dir mid-read, producing a tantivy `FileDoesNotExist` on the BM25
  store (CI run 26824494088). Serialized the four tests with a shared mutex
  held for each test's duration — deterministic, no new dependency.
- **Version consistency.** `Cargo.toml`, `.claude-plugin/plugin.json`, and
  both `.claude-plugin/marketplace.json` fields are now all `0.2.1` (the 0.2.0
  release shipped with `plugin.json`/`marketplace.json` lagging). `SERVER_VERSION`
  derives from `CARGO_PKG_VERSION`, so the MCP handshake follows automatically.

## [0.2.0] — All-file indexing

### Added

- **The indexer now indexes ANY file type, not just the tree-sitter language
  set.** Previously `collect_source_files` dropped every file whose extension
  had no parser (`.js`, `.md`, `.json`, `.css`, `.html`, `.txt`, `.pdf`,
  `.docx`, …), so a session touching those files had nothing to navigate to.
  Now, when no language filter is given, the walker collects every file and
  each becomes a `File` node (path / name / extension / size) — binary
  documents included (metadata only; content is never read for them, so
  `.pdf`/`.docx` are safe). Build/dependency dirs are still pruned and a
  language-scoped re-index (`language_filter = Some(L)`) is unchanged.
- **Light cross-file linking for non-AST files** (`src/indexer/light_link.rs`),
  run as a forward-reference-safe post-pass once every `File` node exists:
  - JavaScript family (`.js/.jsx/.mjs/.cjs`): relative `import … from "X"`,
    `require("X")`, dynamic `import("X")` → `Imports_File_File` (Node-style
    suffix resolution).
  - Markdown (`.md/.markdown/.mdx`): inline links `[text](path)` → new
    `References_File_File` edge (doc→file reference), resolved relative to the
    doc and repo-root. External URLs / anchors / absolute paths are dropped.

### Schema

- New `References_File_File` rel table (resolution rel: `confidence`,
  `resolution_method`).

### Tests

- `test_all_file_indexing_documents_and_links`: indexes code + JS + Markdown +
  JSON + txt + binary `.pdf`/`.docx`; asserts all 9 become `File` nodes and
  that Markdown References + JS Imports resolve.

### Fixed

- **Java `implements` and `extends` produced no graph edges.** The Java parser
  emitted them only as `ExtractedRef`s, which the indexer drops, and never
  populated the `bases` / `implements` node columns the resolver reads — so
  `resolve_extends` / `resolve_implements` had nothing to work from. The parser
  now writes both columns (mirroring `parser/rust.rs`). Additionally, the
  interface-name extraction iterated the `super_interfaces` node's direct
  children and so never found the type identifiers (they sit one level down in
  a `type_list`); `extract_interfaces` now descends into the `type_list`. Java
  `class Dog extends Animal implements Greeter` now yields `Extends_Struct_Struct`
  and `Implements_Struct_Trait` edges.

## [0.1.0] — History layer, declared-implements resolution, indexer batching, all-direction get_impact

> **No `v0.1.0` tag exists on this repository.** Audited 2026-08-10 against
> every published tag: this section was never cut as a release (see
> `v0.0.9` immediately below, which IS tagged, and `v0.2.0`, the next tag
> up). Left in place, undated, per changelog provenance discipline — no
> historical entry is rewritten or deleted. No breaking change is buried
> here: the one behavior change below (`get_impact`'s response gained
> fields) is additive, not a removal or a shape change to an existing
> field.

### Added

- **Code-history temporal layer.** New `Commit` and `Version` node tables plus
  `PreviousVersion` (commit ancestry + per-entity version chain), `ChangedIn`
  (version→commit) and `VersionOf` (version→File/Function/Method/Struct/Enum/
  Trait) relationship tables. A new `index_history` MCP tool walks `git log`,
  persists commit metadata + ancestry, then records a `Version` per (entity,
  commit) for every File and symbol a commit changed. The graph is now
  traversable across time in both directions:
  `entity ← VersionOf ← Version → ChangedIn → Commit → PreviousVersion → Commit`.
  File attribution is exact; symbol attribution maps changed lines onto the
  current graph's symbol ranges. Implemented in `src/history/`.
- **Declared `Implements` resolution.** New `implements` column on Struct/Enum
  (derived/declared trait names) and `trait_name` column on Method (the trait
  of an `impl Trait for Type` block — already extracted by the parser but
  previously dropped for lack of a column). `resolve_implements` now resolves
  these **declared facts** — to a local `Trait` (`Implements_*_Trait`) or, for
  `#[derive(...)]`, to a stdlib trait via the macro-expansion table
  (`Implements_*_StdlibSymbol`, e.g. `Debug → std::fmt::Debug`) — wiring the
  previously-unread `macro_expansion::emit_implements`.

### Changed

- **`get_impact` returns the real blast radius.** Previously it returned only
  community + process membership. It now also returns reverse dependencies —
  `callers`, `importers`, `users`, `implementors` — each as a re-queryable
  `{id, qualified_name, label}` handle so a consumer (Cortex, an agent) keeps
  traversing through MCP instead of receiving a terminal digest.
- **Indexer batches inserts across files.** Symbol nodes/edges now accumulate
  into a `SymbolBatch` and flush in large batches instead of one small bulk
  call per file. Indexing the 500-file synthetic fixture dropped from ~140 s to
  ~8 s (~17×); the `scalability_bench` 60 s budget now passes with wide margin.
- **`clustering.rs` (1061 lines) and `indexer.rs` (832 lines)** split into
  `src/clustering/{community,process,impact}` and `src/indexer/{walk,persist}`
  directory modules to satisfy the 500-line-per-file limit. Behaviour-preserving.

### Fixed

- **Process call-chains were flattened.** `ParticipatesIn` edges hardcoded
  `depth = 0`, discarding the BFS distance that was already computed. They now
  carry the real per-step depth, so a process's participants can be ordered.
- **`#[derive(...)]`, `impl Trait for`, and Java `implements` produced no (or
  wrong) `Implements` edges.** The indexer dropped the parser's implements refs
  and the resolver fell back to a fuzzy method-name-match heuristic (false
  positives + missing every declared impl). Replaced by declared resolution
  (see Added).

## [0.0.9] — Skip build / dependency dirs at walk time (Android, iOS, Go, JVM)

### Fixed

- **Indexer wasted minutes walking into `build/`, `Pods/`, `DerivedData/`,
  `.gradle/`, `vendor/` etc.** on multi-language repos. The previous
  `should_skip` only filtered Rust / JS / Python conventions
  (`target`, `node_modules`, `__pycache__`, `.venv`, hidden dirs), so
  Android codebases (`app/build/intermediates/`, `feature/*/build/`)
  produced tens of thousands of file stat() calls and per-file size
  rejections after the walker had already descended into them. On a
  large Android tree this manifested as `ingest_codebase` appearing
  to hang. Filtering at the directory level avoids the descent
  entirely.
- Extended `should_skip` to cover: `build`, `out`, `.gradle`, `.idea`
  (JVM / Android), `Pods`, `DerivedData`, `.build`, `Carthage`,
  `.swiftpm` (Apple), `vendor` (Go), `dist`, `bin`, `obj`, `coverage`,
  `.nyc_output`, `.pytest_cache`, `.mypy_cache`, `.tox`, `.eggs`.

## [0.0.8] — Multi-language parser expansion (Java, Kotlin, Swift, Objective-C, C, C++, Go)

### Added

- **Seven new tree-sitter parsers** under `src/parser/`:
  `java.rs`, `kotlin.rs`, `swift.rs`, `objc.rs`, `c.rs`, `cpp.rs`, `go.rs`.
  Adds JVM (Java + Kotlin), Apple (Swift + Objective-C), systems
  (C + C++) and Go to the previously-shipped Rust / Python / TypeScript
  trio. `parser/mod.rs` registers all 10 languages; `tool_schemas.rs`
  exposes them in `index_codebase` / `analyze_codebase` language hints.
- **Grammar dependencies** (Cargo.toml): `tree-sitter-java`,
  `tree-sitter-kotlin-ng`, `tree-sitter-swift`, `tree-sitter-objc`,
  `tree-sitter-c`, `tree-sitter-cpp`, `tree-sitter-go`. All MIT or
  Apache-2.0; all official tree-sitter grammars on crates.io.

### Changed

- `do_analyze_codebase`: replaced the explicit Rust/Python/TypeScript
  match with a generic `lang.as_str()` dispatch so LSP-enhanced
  resolution flows through to every supported language.
- Each new parser extracts typed symbols matching the existing
  `graph_store` schema (entities + edges) so the property graph
  remains polyglot-uniform.

### Migration notes

- First build is slower: each new tree-sitter grammar carries C
  source that must compile through `cmake` / `cc`. Subsequent
  incremental builds reuse the per-grammar caches.

## [0.0.7] — Rename binary `ai-architect-mcp` → `automatised-pipeline`

### Changed

- **Binary renamed** from `ai-architect-mcp` to `automatised-pipeline`
  to match the project / plugin / repository name. The Cortex
  `ap_bridge.py` allowlist already accepts `automatised-pipeline`;
  the legacy `ai-architect-mcp` identifier was a stale carryover from
  the project's earlier life as the umbrella `ai-architect` pipeline.
  Affected files: `Cargo.toml` `[[bin]] name`, `bin/ensure-binary.sh`,
  `.mcp.json`, `.github/workflows/release.yml`, `.claude/hooks/session-start.sh`.

### Migration notes

- Release artifacts are now named `automatised-pipeline-{os}-{arch}.tar.gz`
  (was `ai-architect-mcp-*`). Consumers (e.g. Cortex `pipeline_install_release.py`)
  must update their download URLs.
- Built binary path is now `target/release/automatised-pipeline`.
- The Rust crate name (`[package].name`) is unchanged at `ai-architect-mcp`
  to preserve crate identity for any downstream Cargo dependents.

## [0.0.6] — Self-locating plugin MCP launcher

### Fixed

- **`ai-architect` MCP server failed to connect from any non-plugin CWD.**
  The `.mcp.json` launcher relied on Claude Code injecting
  `CLAUDE_PLUGIN_ROOT`, which was not happening reliably. The fallback
  `${CLAUDE_PLUGIN_ROOT:-$(cd "$(dirname "$0")" && pwd)}` is broken
  under `bash -c` (where `$0` is `bash`, not the script path), so
  `$ROOT` resolved to the user's project directory — where
  `target/release/ai-architect-mcp` does not exist. Replaced the bash
  command with a Python one-liner that reads
  `~/.claude/plugins/installed_plugins.json` (always at a fixed
  absolute path) to discover the plugin install path, then `execvp`s
  the Rust binary, falling back to `bin/ensure-binary.sh` if the
  binary is missing. No CWD or env dependency. Users in any project
  now get the MCP server on plugin update — no per-project
  configuration required.

## [0.0.5] — Resilient install: pre-build the MCP binary

### Fixed

- **Inline `cargo run --release` fallback in `.mcp.json` blocked MCP
  startup.** When `target/release/ai-architect-mcp` was absent (fresh
  install or first session after a checkout), the launcher invoked
  `cargo run --release`, which can take 2–3 minutes for a cold rust
  toolchain. Claude Code's MCP startup timeout fires long before that,
  so the server appeared "disconnected" with no actionable message.
  Replaced with a fail-fast launcher: check binary → if missing, run
  `bin/ensure-binary.sh verbose` → re-check → if still missing, exit
  1 with a `FATAL` message printing the exact `cargo build` command
  to run. Never compiles inline during MCP startup.

### Added

- `bin/ensure-binary.sh` — idempotent build script. Exits 0 fast when
  `target/release/ai-architect-mcp` exists and is newer than every
  file under `src/` and `Cargo.{toml,lock}`. Otherwise runs
  `cargo build --release` with progress on stderr only (stdout is
  reserved for the MCP protocol). Distinct exit codes:
  127 (cargo not in PATH), 1 (build failure or post-build sanity
  failure). Runs in two modes: `quiet` (default; errors only) and
  `verbose` (progress + timing).
- `session-start.sh` hook now invokes `ensure-binary.sh verbose`
  BEFORE Claude Code attempts to connect MCP servers. First-time
  install builds the binary synchronously during the session-start
  banner; subsequent sessions exit instantly. Hook continues even on
  build failure — the `.mcp.json` launcher surfaces the error
  cleanly on `/mcp`.

## [0.0.4] — Idempotent BM25 index rebuild

### Fixed

- `search::bm25::build_index` now wipes ``index_dir`` before calling
  `Index::create_in_dir`. Tantivy refuses to reuse a directory that
  already contains an index (`Index already exists`), so consecutive
  runs of `analyze_codebase` (e.g., Cortex's `ingest_codebase` with
  `force_reindex=true`) failed with that error. The BM25 index is a
  derived artifact rebuilt from the live graph, so removing it is
  safe.

## [0.0.3] — Schema-guarded edge resolution

### Added

- `is_known_rel_table` helper in `graph_store.rs` — public predicate
  over `REL_TABLES` so producers that build relationship-table names
  from runtime symbol labels can validate before insertion instead of
  failing inside the graph driver.
- `Imports_File_Method` declared in `REL_TABLES`; previously a method
  imported directly from a file produced a dropped edge with no
  recoverable target table.

### Fixed

- `resolver::resolve_single_import`, `resolve_glob_import`,
  `resolve_calls`, and `resolve_field_type_uses` now consult
  `is_known_rel_table` before staging an edge. Unknown labels are
  logged (first 8 occurrences via an `AtomicU64` counter to bound
  log volume) and the edge is dropped — this replaces the previous
  hard failure path when a new caller/target label combination
  appeared at runtime.
- `lsp_resolver::try_add_lsp_edge` applies the same guard to
  LSP-derived edges (rust-analyzer / pyright / tsserver).

### Added — public-readiness baseline (carried over from Unreleased)

- Public-readiness baseline: LICENSE (MIT, sole independent author),
  CONTRIBUTING.md, CODE_OF_CONDUCT.md, SECURITY.md.
- GitHub issue templates (bug / feature / audit-finding) and PR template
  with audit-cycle checklist.

## [0.0.2] — Stage 1–9 wired + 23 MCP tools

### Added

- 23 MCP tools across pipeline stages 0 through 9:
  - Stage 0: `health_check`
  - Stage 1: `extract_finding`, `refine_finding`
  - Stage 2: `start_verification`, `append_clarification`,
    `finalize_verification`, `abort_verification`
  - Stage 3a: `index_codebase`, `query_graph`, `get_symbol`
  - Stage 3b: `resolve_graph`, `lsp_resolve`
  - Stage 3c: `cluster_graph`, `get_processes`, `get_impact`
  - Stage 3d: `search_codebase`, `get_context`, `analyze_codebase`,
    `detect_changes`
  - Stage 4: `prepare_prd_input`
  - Stage 6: `validate_prd_against_graph`
  - Stage 8: `check_security_gates`
  - Stage 9: `verify_semantic_diff`
- LadybugDB property graph with 16 node labels, 36+ relationship tables.
- tree-sitter AST extractors for Rust, Python, TypeScript.
- Cross-file resolution (imports, calls, impls) with confidence scoring;
  optional LSP deep resolution (rust-analyzer / pyright /
  typescript-language-server).
- Inline Louvain community detection with C2 repair.
- BFS execution-flow tracing from entry points.
- Hybrid BM25 + sparse TF-IDF + RRF search index (Tantivy-backed).
- Tarjan SCC for cycle detection in semantic-diff.
- 220 tests passing, zero clippy warnings, every numeric constant sourced.

### Architecture

- Hand-rolled stdio JSON-RPC 2.0 (no SDK — owns the wire).
- Clean Architecture with strict module boundaries:
  `transport → server → handlers → core modules → persistence`.

---

For pre-0.0.2 history (initial scaffolding, dependency selection),
see git log. The project entered semantic-versioned releases at v0.0.2.
