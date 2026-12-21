# Source references in long Intents

Issues [#646](https://github.com/cdeust/ai-architect-mcp-codebase/issues/646)
and [#14](https://github.com/cdeust/ai-architect-mcp-codebase/issues/14)
concern different errors. Truncating prose before inspecting a call can lose
the target. A prose word equal to an unrelated declaration can add a false
target. Ranking alone cannot fix either error.

## What counts as evidence

Stage 4 scans the whole text before spending the existing search budget.
Backticks, snake case, lower-to-upper transitions, calls and qualified names
can identify a declaration. Plain words only produce lexical suggestions.
The graph must confirm the spelling and a unique identity across searchable
labels before any ranking cutoff. Use `path/to/file.ts::name` for an exact
qualified name. Put a relative file path in the same clause as an identifier
to scope its lookup. A lone path can scope the whole description. Multiple
matching declarations, an absent path or a path alone establish no identity.

When an explicitly named call has no local declaration in scope, an exact
TypeScript call site in a cited file can identify its unique enclosing
constant. A competing declaration in the same scope makes that inference
ambiguous and leaves the call unverified. The constant itself must exist. Its `exact_name` evidence comes
from the exact callee spelling and the graph's owner identity. It makes no
claim about runtime dispatch or ownership of an external API. Rebuild the
graph to include calls in constant initializers. A previous graph can lack
these facts. Neither candidates nor missing facts contribute to impacts.

This is a bounded syntax recognizer. It cannot interpret arbitrary language,
infer a symbol from a file, or pair multiple names and files by the grammar
of a sentence. Prefer explicit qualified names in that case. Use adjacent call syntax
(`run(arg)`) or backticks. A space before a parenthesis can introduce prose. If more than
32 distinct explicit tokens would discard scope, it abstains. The existing
consumer byte and path checks remain independent.

## Reproduction

Run `cargo test --locked --test intent_selection --test stage4_integration`.
The fixtures establish expected source identities independently of retrieval,
including a nested external call, more homonyms than the scorer returns,
a missing file, an unresolved API, repeated mentions and a long prefix.

For the native comparison, export the following Architect OS trees separately.
Use the canonical text of the indicated file under `steps/_review/`. Check
the UTF-8 SHA-256 after trimming surrounding whitespace.

| Tree | Intent | SHA-256 |
| --- | --- | --- |
| 7f76248b | launcher-root-grounded-review/intent.md | `66b6b86c89bd4955f6b909b36e3a18c763c7993078deabd23ba3bc3d7fe2c602` |
| 8f423e31 | launcher-root-cucumber-proof/intent.md | `047b6d37cefff3ec01db4938c15f7611ccf4d03f2790c5a349375110e7c42f6e` |

For each binary and tree start a fresh stdio server. Run `analyze_codebase`
into an empty directory outside the tree. Check `Constant` rows for the
two expected declarations, then submit the text to `prepare_prd_input`.
Repeat with the search index directory moved aside. Compare the ordered
qualified names against the declarations in `packages/sandbox/src` found
by reading the source, independently of any search results.

* `step-admission.ts::LAUNCHER_CHECKOUT` is the target.
* `code-tool.ts::PKG` contains the reference call.
* The other `PKG` in the test helpers is outside the expected set.

Observed counts below are targets found / other matched declarations.
The denominator for recall is two. Other declarations are outside this
specific expectation. Lexical candidates are excluded throughout.

| Binary | #381 hybrid | #384 hybrid | #381 fallback | #384 fallback |
| --- | --- | --- | --- | --- |
| v0.15.0 darwin-arm64 | 0 / 28 | 0 / 29 | 1 / 31 | 1 / 31 |
| 611c6e9 debug | 0 / 29 | 0 / 29 | 1 / 31 | 1 / 31 |
| Corrected debug | 2 / 0 | 2 / 0 | 2 / 0 | 2 / 0 |

Each fresh graph grew from 66,414 to 68,809 nodes. No relationship count
changed on these trees. Follow [the planning contract](planning-contract.md)
for independent consumer checks. These examples do not establish correctness
on other repositories or authorize any host action.
