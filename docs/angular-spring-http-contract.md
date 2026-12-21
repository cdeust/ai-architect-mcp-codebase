# Angular ↔ Spring: literal HTTP contract evidence

Codebase can correlate a narrow source-level contract inside one indexed snapshot.
It does not turn a URL into a call-graph edge or claim that a deployment routes
the request to a server. Select the frontend and backend directories explicitly.

The initial envelope recognizes:

- A directly imported Angular `HttpClient` used through a readonly constructor
  parameter property or `readonly http = inject(HttpClient)` with Angular's
  explicit `inject` import. An explicit constructor decorator must be Angular's
  `@Inject(HttpClient)`. A TypeScript method calls `this.<property>` with
  a literal root-relative path, directly or in a lexically scoped arrow callback.
  A visible reassignment of the client field prevents a match. Supported verbs: GET, POST, PUT, PATCH,
  DELETE. The three body verbs require the body argument. An optional literal
  options object may contain only `params`, `observe`, and `responseType`.
  The route key does not include query values or response formatting. Unknown,
  computed, repeated, and spread options are not evidence.
- An explicitly imported Spring MVC `@RestController` and the corresponding
  single `@GetMapping`, `@PostMapping`, `@PutMapping`, `@PatchMapping` or
  `@DeleteMapping` with one literal path, plus an optional literal class-level
  `@RequestMapping`; exact fully qualified Spring annotations are accepted
  too. It declines shadowed names, unresolved class/interface hierarchies,
  and unsupported path shapes.
- No cross-origin URL, path expressions, wildcard/parameterized paths,
  Spring mapping qualifiers such as headers or params, generic DI resolution, interceptors,
  proxy/server context paths, profiles, or routes absent from the indexed
  snapshot. No HTTP request executes when Codebase indexes this evidence.

The fact is stored in `CallSite.http_contract_key` for the request and
`Method.http_contract_key` for the handler (for example `GET /api/cart`).
After upgrading, reindex a pre-existing graph with `full: true`; missing
metadata is not evidence that no request or route exists.

Example read-only `query_graph` query, using directory prefixes `web/` and
`service/` in one graph:

```cypher
MATCH (m:Method)
WHERE m.language = 'java'
  AND m.id STARTS WITH 'service/'
  AND m.http_contract_key <> ''
WITH m.http_contract_key AS route_key, collect(m.id) AS candidates
WHERE size(candidates) = 1
MATCH (c:CallSite)
WHERE c.language = 'typescript'
  AND c.id STARTS WITH 'web/'
  AND c.http_contract_key = route_key
RETURN c.id AS call_id, c.line AS call_line, route_key, candidates[1] AS handler
ORDER BY call_id
```

With fresh path-form 2 graphs, the example uses the same POSIX-style graph
IDs on Windows and Unix. Rebuild an older graph before applying this contract.
Keep `ORDER BY call_id` and follow `next_offset` when `query_graph` pages its
results.

A result is unique **among the extracted unqualified literal declarations in
this scope**, not among all potential handlers. An unextracted declaration
may match or take priority at runtime. Zero
results include unindexed files, missing or unsupported evidence, and multiple
matches; never read zero as proof the endpoint does not exist. Deploying
applications behind a shared gateway, matching across separately indexed
repositories and handing this evidence to Architect OS are separate steps.

Framework contracts: [Angular HTTP requests](https://angular.dev/guide/http/making-requests)
and [Spring MVC request mappings](https://docs.spring.io/spring-framework/reference/web/webmvc/mvc-controller/ann-requestmapping.html).

## Optional correlation of supplied compiler facts

`query_graph` with `graph: "compiler-http"` is a distinct, read-only view. It
does not consume Cypher, write graph columns, import artifacts, or run the
compilers, Angular build plugins, application or HTTP requests. It works on an
existing sealed Codebase graph with a regular single-file database. The usual
`query_graph` default and `missed` views are unchanged.

Alongside the ordinary absolute `graph_path`, send a `compiler_http` object:

- `snapshot`: the exact indexed Git commit. `manifest_sha256`: the lowercase
  SHA-256 of the matching `file_manifest.json`. The reader compares the indexed
  metadata and analysis seal to these selections, not to the current checkout.
- `frontend`, `backend`: distinct, project-relative source directories without
  trailing slash. Angular site paths are repository-relative; Java fact paths
  are relative to the selected backend source root.
- `angular_facts_json` and `spring_facts_jsonl`: the exact UTF-8 fact documents,
  inline as JSON string values, with their corresponding
  `angular_facts_sha256` and `spring_facts_sha256`. Select the expected
  `profile_sha256`, Angular HTTP `http_declaration_sha256`, and the
  `spring_web_sha256` of the Java compiler input independently of the facts.
  The request never names a file from which the server should read facts.
- The combined inline fact input is bounded to 2 MiB. The reader limits input
  to 512 client and 512 handler facts, and refuses an oversized response
  rather than silently dropping matches.

The Angular producer's `angular-declared-http-facts/v1` document names the
declared build inputs and indexes sites by exact file digest, byte span and
line. The Spring producer emits literal GET/POST mapping rows, including the
binary annotation identity, owner/method, source digest, byte span, and lines.
This view binds those claims to one exact existing index. It does not choose a
profile, authenticate who produced the documents, or prove that the declared
build inputs, Spring dependencies and deployment routes take effect. A Java
compile error count in a row is kept visible; it is not a successful build.

Read `status: "ok"` as consistency of the supplied records with the selected
index, not completeness. The envelope's authority is
`compiler_facts_supplied_routing_not_attested` with `approval_binding: "none"`.
A stale, unavailable, oversized, mismatched, or ambiguous proof yields
`status: "unknown"` with a reason and no pairs. Even a successful empty match
list says nothing about unreported routes. The reader checks the sealed
sidecars and graph stamp again before returning; use a private, quiescent
index and do not update it during this call.

A sealed index's snapshot field records the Git HEAD seen by the indexer. A
matching manifest binds the indexed file hashes, not a clean Git tree or all
unindexed inputs. The selected profile digest is supplied by the requester.
Keep it alongside the two fact-document digests, the Angular declaration and
Spring JAR digests, and the two directory scopes as the invocation record. Java
handler byte spans are supplied claims bounded by the matching file hash and
size; the graph corroborates method identity and line span, not byte offsets. The handler must belong to
exactly one indexed Java class, interface or enum through a structural method
edge. Its persisted top-level Java package and type must match the supplied
compiler owner, including the default package; neither the source path nor
an unqualified type name is enough. An unindexed owner cannot supply evidence.

The native reader never releases or takes over a cached, write-capable
engine handle. Use a fresh MCP session for this view if the same graph was
previously opened by a default graph query in the current session; a conflicting
or unavailable database returns `unknown/graph_unavailable`. The usual
`analyze_codebase` flow can produce the sealed index first. Sidecar reads use the
indexer's existing manifest size limit (`MAX_MANIFEST_BYTES`); the final
check compares the manifest bytes in bounded chunks. A candidate scan whose
cap prevents a uniqueness decision returns `unknown/ambiguous_facts` with no
partial pairs.

The verifier uses exact, case-sensitive POSIX evidence paths. New indexes use
this path form on all hosts. The MCP view rejects unmarked old indexes as
`index_unavailable`; rebuild from source instead of guessing origins.
See [repository path identity](repo-path-identity.md). Both manifest and graph lookup use exact path spelling:
a Unix filename with a literal backslash is distinct from a nested file and
cannot satisfy evidence for it. Current evidence paths with literal
backslashes are outside this view's supported scope. Separator emulation is
not native Windows CI.

Correlation uses at most two prepared candidate queries total, one per node
table, not counting the separate index metadata and path-form checks.
Each query filters a bounded set of exact (file spelling, line number) pairs;
the verifier uses the complete candidate set under the cap, then matches exact
identities. The cap is 2048 candidate rows per table, with a sentinel 2049th row for refusal.
It bounds rows returned, not all store rows examined. Each prepared statement
uses the same 30-second engine execution timeout as the default graph view.
This is not a deadline on the entire invocation or on statement preparation.
The current wire reason
`ambiguous_facts` covers both true ambiguity and a candidate set exceeding
this inspection limit; neither case publishes partial evidence.
The local nominal fixture checks 128 pairs: two candidate queries, 384
returned candidates (including alternate spans), and 256 unrelated fixture
rows excluded by the selection. This is a query-count and result-volume
measurement, not an engine latency or I/O benchmark.

For a replay, first produce the two documents in trusted host-side workflows.
Pin the repository commit, TypeScript version and verified declaration inputs,
the Angular profile bytes, and the Spring compiler classpath/JAR. Use a Java
producer running parsing and analysis only, without annotation processing or
implicit generation. Record the supplied document SHA-256 values before
invoking the MCP mode. Save the exact index manifest digest and request
alongside the response. Run against a sealed private index in a fresh MCP
session; a previously retained ordinary handle must not be closed or taken
over by this reader. The executable compiler producers are out of scope for
this view and are not installed or launched by Codebase.
