//! Stage 3a — `query_graph`: read-only Cypher execution, injection/safety
//! filters, and pagination/limit helpers. Extracted from `main.rs` per
//! issue #151 (Fowler: Extract Class).

use crate::token_surface;
use serde_json::{json, Value};
use std::path::Path;

use crate::decisions::paging::{End, Rest};
use crate::graph_cache;
use crate::graph_store::{RowWindow, READ_QUERY_TIMEOUT_MS};
use crate::response_budget;

#[cfg(test)]
#[path = "query_handlers_tests.rs"]
mod tests;

mod compiler_http_view;
mod graph_paths;
mod read_only_gate;
#[cfg(test)]
mod row_limit_tests;

pub(crate) use graph_paths::{
    discard_graph, prepare_full_rebuild, validate_graph_path_safe, write_graph_meta,
};
// Both full paths now go through `prepare_full_rebuild` (#478); only tests
// reference these directly.
#[cfg(test)]
pub(crate) use graph_paths::{remove_stale_graph_artifact, FORBIDDEN_GRAPH_PATH_PREFIXES};
use read_only_gate::{
    forbidden_cypher_keyword, is_multi_statement, is_separator, keyword_token_positions,
    mask_non_executable, IdentifierExemption,
};

// ---------------------------------------------------------------------------
// Stage 3a — query_graph
// ---------------------------------------------------------------------------

pub(crate) fn run_query_graph(arguments: &Value) -> Value {
    match do_query_graph(arguments) {
        Ok(v) => v,
        Err(msg) => json!({
            "stage": 3,
            "status": "error",
            "reason": query_failure_reason(&msg),
            "message": msg,
        }),
    }
}

/// Maps a `do_query_graph` error onto a documented reason code, so a caller
/// can tell a policy rejection from an engine error without parsing prose.
/// Anything unrecognised stays `query_failed`.
fn query_failure_reason(msg: &str) -> &'static str {
    for reason in ["read_only_query_required", "multi_statement_not_supported"] {
        if msg.contains(reason) {
            return reason;
        }
    }
    "query_failed"
}

pub(crate) fn do_query_graph(arguments: &Value) -> Result<Value, String> {
    let args = arguments.as_object().ok_or("arguments must be an object")?;
    let graph_str = args
        .get("graph_path")
        .and_then(|v| v.as_str())
        .ok_or("missing required field 'graph_path'")?;
    let graph_path_buf = crate::handler_util::require_absolute(graph_str, "graph_path")?;
    let graph_path = graph_path_buf.as_path();

    // Issue #57 — `graph: "missed"` enumerates what the index does NOT cover
    // (parse-incomplete + skipped + quarantined files) instead of running Cypher,
    // so an agent doing graph queries can pivot to grep for the gaps. `query` is
    // not required in this mode. source: DeusData/codebase-memory-mcp
    // query_graph(graph="missed").
    let graph_mode = args
        .get("graph")
        .and_then(|v| v.as_str())
        .unwrap_or("default");
    let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0);
    if graph_mode == "compiler-http" {
        let facts = args.get("compiler_http");
        return Ok(compiler_http_view::query(graph_path, facts, offset));
    }
    if graph_mode == "missed" {
        if !graph_path.exists() {
            return Err(format!("graph_path does not exist: {graph_str}"));
        }
        return crate::indexing_handlers_missed::query_missed_response(graph_path, offset);
    }

    let (query, offset) = gated_cypher_request(args, graph_path, graph_str)?;
    let mut out = run_gated_cypher(graph_path, query, offset)?;
    shape_token_surface(args, &mut out);
    Ok(out)
}

/// Executes an already-gated single Cypher statement and pages the result.
/// Split from `do_query_graph` so the request-shaping steps (mode routing,
/// gating, token-surface shaping) stay separate from execution (§4.2).
fn run_gated_cypher(graph_path: &Path, query: &str, offset: u64) -> Result<Value, String> {
    let start = std::time::Instant::now();
    let statement = page_statement(query, offset);
    // Read-only tool: reuse the process-local cached handle instead of
    // re-opening the embedded DB per request. Cache revalidates on-disk
    // staleness on every call. source: graph_cache module docs.
    let store = graph_cache::open_cached(graph_path)?;
    let run = |cypher: &str, skip, max_chars| {
        // Engine-authoritative database-write guard + wall-clock bound: the layer
        // behind the lexical pre-filter above, covering a disjoint family of
        // statements; the division of labor is documented on
        // FORBIDDEN_CYPHER_KEYWORDS. source: fleet-watch#15.
        let window = RowWindow { skip, max_chars };
        store.execute_read_only_page(cypher, window, READ_QUERY_TIMEOUT_MS)
    };
    let mut page = run(&statement.cypher, statement.skip, PAGE_ROW_CHARS)?;
    let before = offset - statement.skip;
    let row_limit_reached = statement.limit_injected
        && page.seen > statement.skip.saturating_add(QUERY_GRAPH_ROW_LIMIT as u64);
    let before = before.min(ENGINE_ROWS);
    let total = if page.seen == 0 && before > 0 {
        // The engine passed over every row: ask it how many there were.
        run(&inject_limit_if_absent(query, before).0, u64::MAX, 0)?.seen
    } else {
        before + page.seen - u64::from(row_limit_reached)
    };
    if row_limit_reached {
        page.result.rows.truncate(QUERY_GRAPH_ROW_LIMIT);
    }
    let meta = QueryPageMeta {
        offset,
        elapsed_ms: start.elapsed().as_millis() as u64,
        // Cursor stability for query_graph is the caller's responsibility,
        // and we report whether it holds rather than silently shipping an
        // unsafe cursor: see paged_query_response.
        order_stable: has_order_by_clause(query),
        limit_injected: statement.limit_injected,
        row_limit_reached,
        total,
    };
    paged_query_response(&page.result, meta)
}

/// What one page asks the engine, and the rows of its answer that come before the page.
struct PageStatement {
    cypher: String,
    skip: u64,
    limit_injected: bool,
}

/// The largest offset the engine reads as a row count.
/// source: Cypher `SKIP` takes an INT64; half of it leaves room for the page after it.
const ENGINE_ROWS: u64 = i64::MAX as u64 / 2;

/// Bounds the caller's Cypher to the page at `offset`, plus ONE probe row past it.
///
/// The probe is how a cut is detected without a second COUNT query: if the
/// engine returns it, the result continues beyond the window (issue #334:
/// with a bare `LIMIT 500` a 519-row result came back as 500 rows reported
/// `truncated: false`). The engine passes over the rows before the page, so the
/// last page of a large result reads no more rows than the first.
/// A statement with its own LIMIT or SKIP keeps it, and the rows before the page are passed over here.
fn page_statement(query: &str, offset: u64) -> PageStatement {
    let probe = QUERY_GRAPH_ROW_LIMIT as u64 + 1;
    let own_skip = declares(query, "skip");
    let limit = if own_skip {
        offset.min(ENGINE_ROWS) + probe
    } else {
        probe
    };
    let (mut cypher, limit_injected) = inject_limit_if_absent(query, limit);
    if own_skip || !limit_injected {
        return PageStatement {
            cypher,
            skip: offset,
            limit_injected,
        };
    }
    let clause = cypher.rfind("LIMIT").unwrap_or(cypher.len());
    cypher.insert_str(clause, &format!("SKIP {} ", offset.min(ENGINE_ROWS)));
    PageStatement {
        cypher,
        skip: 0,
        limit_injected,
    }
}

/// Extracts and gates the Cypher request: `query` is required and must pass
/// the lexical read-only filter BEFORE any filesystem check, so a mutation
/// attempt is refused even for a nonexistent path (source: H3 fix — security
/// ordering); the graph must then exist on disk. Returns `(query, offset)`.
fn gated_cypher_request<'a>(
    args: &'a serde_json::Map<String, Value>,
    graph_path: &Path,
    graph_str: &str,
) -> Result<(&'a str, u64), String> {
    let query = args
        .get("query")
        .and_then(|v| v.as_str())
        .ok_or("missing required field 'query'")?;
    let offset = args.get("offset").and_then(|v| v.as_u64()).unwrap_or(0);
    if let Some(bad) = forbidden_cypher_keyword(query) {
        return Err(format!(
            "read_only_query_required: query_graph is read-only; \
             found forbidden keyword: {bad}"
        ));
    }
    if is_multi_statement(query) {
        return Err(
            "multi_statement_not_supported: query_graph executes exactly one \
             statement per call. The engine's read-only classification and this \
             tool's LIMIT injection, ORDER BY detection and offset cursor are \
             all properties of a single statement, so a `;`-chained request has \
             no well-defined page. Send one statement per call; a trailing `;` \
             is accepted."
                .to_string(),
        );
    }
    if !graph_path.exists() {
        return Err(format!("graph_path does not exist: {graph_str}"));
    }
    Ok((query, offset))
}

/// Response-envelope metadata for one `query_graph` page, grouped so
/// `paged_query_response` takes one parameter object (§4.4).
struct QueryPageMeta {
    offset: u64,
    elapsed_ms: u64,
    order_stable: bool,
    limit_injected: bool,
    /// The injected bound cut rows off the result (its probe row came back).
    row_limit_reached: bool,
    /// Rows of the result, or the rows up to the end of this window when it was cut.
    total: u64,
}

/// Characters of rows on one page: they are sent twice, as arrays and as text.
/// source: half of the host's limit on a tool result (`response_budget`).
const PAGE_ROW_CHARS: usize = response_budget::MAX_RESPONSE_CHARS / 2;

/// Builds the paged `query_graph` response envelope.
///
/// Row order is whatever the caller's Cypher produces. Ladybug (like Cypher
/// generally) does NOT guarantee a stable row order WITHOUT an `ORDER BY`
/// clause — the scan order is an engine implementation detail. We cannot
/// inject an `ORDER BY` into arbitrary Cypher safely (RETURN items may be
/// aggregates/expressions with no addressable sort key) the way we inject
/// `LIMIT`, so the caller detects whether one was declared and passes
/// `order_stable` so a client knows whether paging over `offset` is safe.
/// source: Cypher/Kuzu ordering semantics — without ORDER BY, result order is
/// unspecified; see response_budget::BoundedPage docs for why an unstable
/// order makes a cursor skip/duplicate rows.
///
/// Second-stage guard: even with the row LIMIT, wide rows (e.g. `RETURN n`
/// serializing whole nodes) can exceed the byte budget. Page by serialized
/// size from `offset` so the caller can pace through a large result set; the
/// page is cursor-safe only when `order_stable` is true.
///
/// `truncated` means "more rows exist after this page": either the byte budget
/// stopped the page early, or the injected row bound cut the result
/// (`row_limit_reached`). In the second case `next_offset` is the end of the
/// row window and `total_count` counts only the rows up to it, a lower bound.
/// A caller-declared LIMIT is the caller's own bound: nothing past it is
/// reported as truncated.
fn paged_query_response(
    qr: &crate::graph_store::QueryResult,
    meta: QueryPageMeta,
) -> Result<Value, String> {
    let rows = qr.rows.iter();
    let rows = rows.map(|row| Value::Array(row.iter().map(|c| json!(c)).collect()));
    let rows = response_budget::bound_values(rows.collect(), PAGE_ROW_CHARS)?.items;
    let next = meta.offset.saturating_add(rows.len() as u64);
    let rest = Rest {
        some_left: next < meta.total,
        engine_stopped: meta.row_limit_reached,
    };
    let more = rest.decide()? == End::More;

    let mut out = json!({
        "stage": 3,
        "status": "ok",
        "tool": "query_graph",
        "columns": qr.columns,
        "result": format_query_result(&qr.columns, &qr.rows[..rows.len()]),
        "elapsed_ms": meta.elapsed_ms,
        "total_count": meta.total,
        "returned_count": rows.len(),
        "rows": rows,
        "offset": meta.offset,
        "truncated": more,
        "order_stable": meta.order_stable,
        "limit_injected": meta.limit_injected,
    });
    if meta.limit_injected {
        out["row_limit"] = json!(QUERY_GRAPH_ROW_LIMIT);
    }
    if more {
        out["next_offset"] = json!(next);
    }
    Ok(out)
}

/// Token-surface shaping (issue #56). query_graph already emits `rows` as
/// compact arrays with `columns` declared once — the native tabular shape. The
/// token hog is the human-readable `result` string that duplicates the rows,
/// so the compact modes drop it:
///   * detail:"ids" → collapse to the FIRST column's values (a bare id
///     list) and drop `result` — the cheap "which nodes match" sweep.
///   * format:"tabular" → keep columns+rows, drop `result`.
///   * default (full/json) → unchanged (columns + rows + result string).
fn shape_token_surface(args: &serde_json::Map<String, Value>, out: &mut Value) {
    match token_surface::parse_detail(args) {
        token_surface::Detail::Ids => {
            let ids: Vec<Value> = out["rows"]
                .as_array()
                .map(|rows| {
                    rows.iter()
                        .filter_map(|r| r.as_array().and_then(|cells| cells.first()).cloned())
                        .collect()
                })
                .unwrap_or_default();
            let first_col: Vec<Value> = out["columns"]
                .as_array()
                .and_then(|c| c.first())
                .cloned()
                .into_iter()
                .collect();
            if let Some(obj) = out.as_object_mut() {
                obj.insert("rows".into(), json!(ids));
                obj.insert("columns".into(), json!(first_col));
                obj.remove("result");
                obj.insert("detail".into(), json!("ids"));
                obj.insert("format".into(), json!("ids"));
            }
        }
        token_surface::Detail::Full => match token_surface::parse_format(args) {
            token_surface::Format::Tabular => {
                if let Some(obj) = out.as_object_mut() {
                    obj.remove("result");
                    obj.insert("detail".into(), json!("full"));
                    obj.insert("format".into(), json!("tabular"));
                }
            }
            token_surface::Format::Json => {
                out["detail"] = json!("full");
                out["format"] = json!("json");
            }
        },
    }
}

/// Maximum rows in one page window when `query_graph` bounds a caller's Cypher
/// that declares no LIMIT. The LIMIT actually injected is this window, shifted
/// by `offset`, plus one probe row (see [`page_statement`]).
///
/// source: derived from the response budget — `MAX_RESPONSE_CHARS / typical
/// row chars`. A typical structured row in this graph serializes to ~90–140
/// chars (measured in `response_budget::tests::measure_representative_row_size`);
/// `100_000 / 140 ≈ 714`. We round down to a conservative bound so the injected
/// LIMIT alone keeps even moderately wide rows under the cap, with the
/// byte-budget pass above as the exact backstop.
pub(crate) const QUERY_GRAPH_ROW_LIMIT: usize = 500;

/// Appends `LIMIT <limit>` to `query` when no LIMIT clause is already present.
/// Returns the (possibly rewritten) query and whether a limit was injected.
/// `query_graph` passes the page window plus a probe (see [`page_statement`]).
///
/// precondition: `query` has already passed `forbidden_cypher_keyword` (it is a
/// read-only query).
/// postcondition: the returned query contains a LIMIT clause; if the input
/// already had one the input is returned verbatim (`limit_injected == false`).
pub(crate) fn inject_limit_if_absent(query: &str, limit: u64) -> (String, bool) {
    if has_limit_clause(query) {
        return (query.to_string(), false);
    }
    // The LIMIT goes on its OWN LINE, after everything that can execute.
    //
    // Appended inline it landed inside a trailing line comment —
    // `MATCH (n) RETURN n // note` became `... // note LIMIT 500` — so the
    // bound was swallowed by the comment, the query ran unbounded, and the
    // response still reported `limit_injected: true`. A guard that reports
    // success while doing nothing is worse than no guard.
    let executable = executable_prefix(query);
    (format!("{executable}\nLIMIT {limit}"), true)
}

/// `query` truncated just past its last EXECUTABLE byte, with one trailing
/// statement terminator removed.
///
/// Both cuts are located through the masked view, so a `;` inside a literal or
/// a comment is left alone and a trailing comment cannot hide the end of the
/// statement. Dropping trailing non-executable text is deliberate: it is the
/// only way the appended clause is guaranteed to sit outside a comment, and
/// nothing downstream reads it.
fn executable_prefix(query: &str) -> &str {
    let Some(masked) = mask_non_executable(query) else {
        // Unterminated literal — refused upstream by the keyword gate. Fall
        // back to the whole query rather than guessing where it ends.
        return query;
    };
    // Trim only SEPARATORS. A masked token (a trailing string literal or
    // backticked identifier) is content: trimming it amputated the query —
    // `RETURN n.name, 'tag'` became `RETURN n.name,`.
    let bytes = masked.as_bytes();
    let mut end = bytes.len();
    while end > 0 && is_separator(bytes[end - 1]) {
        end -= 1;
    }
    if end > 0 && bytes[end - 1] == b';' {
        end -= 1;
    }
    // `end` indexes the raw query, whose kept bytes are byte-identical to the
    // mask's. A multi-byte character in executable position could still put it
    // mid-sequence, so slice fallibly instead of assuming.
    query.get(..end).unwrap_or(query)
}

/// Detects whether a Cypher query already declares a `LIMIT` clause.
///
/// Matches the keyword `LIMIT` (case-insensitive) only when it stands as a word
/// — not as a substring of an identifier like `node_limit` — and only in
/// EXECUTABLE text: string literals, backticked identifiers and comments are
/// masked out first, exactly as the read-only keyword gate does.
///
/// The masking is load-bearing, not cosmetic. This decides whether
/// `inject_limit_if_absent` bounds the query, so a caller searching for a
/// symbol BY NAME — `WHERE n.name = 'limit'`, the same shape that broke the
/// keyword gate in issue #200 — used to look like a query that had already
/// declared its own LIMIT. No LIMIT was injected and the MATCH ran unbounded,
/// which is the row-flood the injection exists to prevent.
///
/// An unterminated literal is treated as "no LIMIT declared", so the query
/// still gets one; it is refused upstream by the keyword gate anyway.
pub(crate) fn has_limit_clause(query: &str) -> bool {
    declares(query, "limit")
}

/// Whether `keyword` (lower case) stands as a clause in the executable text of `query`.
fn declares(query: &str, keyword: &str) -> bool {
    let executable = mask_non_executable(query).unwrap_or_default();
    !keyword_token_positions(
        &executable.to_ascii_lowercase(),
        keyword,
        IdentifierExemption::SigilOrAlias,
    )
    .is_empty()
}

pub(crate) fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Detects whether a Cypher query declares an `ORDER BY` clause.
///
/// Used to report `order_stable` on `query_graph` responses: an `offset` cursor
/// over the rows is only safe when the caller pinned a deterministic order with
/// `ORDER BY` (without it, the engine's row order is unspecified). Matches the
/// two keywords `order` and `by` as whole words separated only by whitespace,
/// case-insensitively, and only in EXECUTABLE text — string literals,
/// backticked identifiers and comments are masked out first.
///
/// The masking matters here for a different reason than in `has_limit_clause`:
/// this flag tells the caller its offset cursor is safe to page with. A query
/// carrying the words in a literal (`WHERE n.doc = 'order by date'`) used to
/// report `order_stable: true` while declaring no ordering at all, so the
/// caller paged an unspecified row order and its cursor could skip or
/// duplicate rows. Over-reporting stability is worse than under-reporting it.
pub(crate) fn has_order_by_clause(query: &str) -> bool {
    let executable = mask_non_executable(query).unwrap_or_default();
    let lower = executable.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    keyword_token_positions(&lower, "order", IdentifierExemption::SigilOrAlias)
        .into_iter()
        .any(|start| {
            // `by` must follow as its own word, separated by whitespace.
            let mut j = start + "order".len();
            let had_ws = j < bytes.len() && bytes[j].is_ascii_whitespace();
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            let by_end = j + "by".len();
            had_ws
                && lower[j..].starts_with("by")
                && (by_end >= bytes.len() || !is_ident_char(bytes[by_end]))
        })
}

pub(crate) fn format_query_result(columns: &[String], rows: &[Vec<String>]) -> String {
    let mut out = columns.join(" | ");
    for row in rows {
        out.push('\n');
        out.push_str(&row.join(" | "));
    }
    out
}
