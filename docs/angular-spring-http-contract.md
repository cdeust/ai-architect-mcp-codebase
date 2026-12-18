# Angular ↔ Spring: literal HTTP contract evidence

Codebase can correlate a narrow source-level contract inside one indexed snapshot.
It does not turn a URL into a call-graph edge or claim that a deployment routes
the request to a server. Select the frontend and backend directories explicitly.

The initial envelope recognizes:

- A directly imported Angular `HttpClient` used through a readonly constructor
  parameter property or `readonly http = inject(HttpClient)` with Angular's
  explicit `inject` import. An explicit constructor decorator must be Angular's
  `@Inject(HttpClient)`. A TypeScript method calls `this.<property>` with
  a literal root-relative path. Supported verbs: GET, POST, PUT, PATCH,
  DELETE. The three body verbs require the body argument. An optional literal
  options object may contain only `params`, `observe`, and `responseType`.
  The route key does not include query values or response formatting. Unknown,
  computed, repeated, and spread options are not evidence.
- An explicitly imported Spring MVC `@RestController` and the corresponding
  single `@GetMapping`, `@PostMapping`, `@PutMapping`, `@PatchMapping` or
  `@DeleteMapping` with one literal path, plus an optional literal class-level
  `@RequestMapping`. It preserves the literal spelling and declines
  unsupported path shapes.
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
MATCH (c:CallSite), (m:Method)
WHERE c.language = 'typescript' AND m.language = 'java'
  AND c.id STARTS WITH 'web/' AND m.id STARTS WITH 'service/'
  AND c.http_contract_key <> '' AND c.http_contract_key = m.http_contract_key
WITH c.id AS call_id, c.line AS call_line, collect(m.id) AS candidates
WHERE size(candidates) = 1
RETURN call_id, call_line, candidates[1]
```

A result is one matching **declared literal handler in this scope**. Zero
results include unindexed files, missing or unsupported evidence, and multiple
matches; never read zero as proof the endpoint does not exist. Deploying
applications behind a shared gateway, matching across separately indexed
repositories and handing this evidence to Architect OS are separate steps.

Framework contracts: [Angular HTTP requests](https://angular.dev/guide/http/making-requests)
and [Spring MVC request mappings](https://docs.spring.io/spring-framework/reference/web/webmvc/mvc-controller/ann-requestmapping.html).
