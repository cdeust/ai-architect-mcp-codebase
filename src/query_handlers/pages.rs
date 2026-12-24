//! One page of the rows of a caller's Cypher: what the engine is asked for, and the answer that carries the page.

use super::{declares, has_order_by_clause, inject_limit_if_absent, is_union};
use crate::decisions::paging::{End, Rest};
use crate::graph_cache;
use crate::graph_store::{PageRow, RowPage, RowWindow, READ_QUERY_TIMEOUT_MS};
use crate::response_budget;
use serde_json::{json, Value};
use std::path::Path;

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

/// Executes an already-gated single Cypher statement and pages the result.
/// Split from `do_query_graph` so the request-shaping steps (mode routing,
/// gating, token-surface shaping) stay separate from execution (§4.2).
pub(super) fn run_gated_cypher(
    graph_path: &Path,
    query: &str,
    offset: u64,
) -> Result<Value, String> {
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
        let window = RowWindow {
            skip,
            max_chars,
            in_order: !is_union(query),
        };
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
        page.rows.truncate(QUERY_GRAPH_ROW_LIMIT);
    }
    let meta = QueryPageMeta {
        offset,
        elapsed_ms: start.elapsed().as_millis() as u64,
        // Cursor stability for query_graph is the caller's responsibility,
        // and we report whether it holds rather than silently shipping an
        // unsafe cursor: see paged_query_response.
        order_stable: has_order_by_clause(query) || is_union(query),
        limit_injected: statement.limit_injected,
        row_limit_reached,
        total,
    };
    paged_query_response(&page, meta)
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
/// A statement with its own LIMIT or SKIP keeps it, and the rows before the page are passed over here. So does a
/// UNION, which is run as it is: what is added at its end would bound its last branch, not its result. An ORDER BY there
/// orders the last branch alone, so nothing a caller writes gives the rows of a UNION an order; they get one here
/// (`RowWindow::in_order`).
/// source: `oC_RegularQuery` of LadybugDB v0.24.0, src/antlr4/Cypher.g4.
fn page_statement(query: &str, offset: u64) -> PageStatement {
    if is_union(query) {
        return PageStatement {
            cypher: query.to_owned(),
            skip: offset,
            limit_injected: false,
        };
    }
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

/// Characters of rows to read for one page: they are sent twice, as arrays and as text.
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
fn paged_query_response(page: &RowPage, meta: QueryPageMeta) -> Result<Value, String> {
    let rows: Vec<Value> = page.rows.iter().map(|row| json!(row)).collect();
    // What the page has besides its rows, with the longest numbers it can have.
    let around = envelope(page, &meta, 0, Some(meta.total)).to_string().len();
    // The text of a row has the characters of its array or fewer: a line feed is two there, as the brackets are,
    // ` | ` is as long as `","`, and `NULL` as `null`.
    let room = response_budget::MAX_RESPONSE_CHARS.saturating_sub(around) / 2;
    let rows = response_budget::bound_values(rows, room)?.items;
    let next = meta.offset.saturating_add(rows.len() as u64);
    let rest = Rest {
        some_left: next < meta.total,
        engine_stopped: meta.row_limit_reached,
    };
    let more = rest.decide()? == End::More;
    let mut out = envelope(page, &meta, rows.len(), more.then_some(next));
    out["rows"] = json!(rows);
    Ok(out)
}

/// The page of the first `count` rows, without the arrays.
fn envelope(page: &RowPage, meta: &QueryPageMeta, count: usize, next: Option<u64>) -> Value {
    let mut out = json!({
        "stage": 3,
        "status": "ok",
        "tool": "query_graph",
        "columns": page.columns,
        "result": format_query_result(&page.columns, &page.rows[..count]),
        "elapsed_ms": meta.elapsed_ms,
        "total_count": meta.total,
        "returned_count": count,
        "rows": [],
        "offset": meta.offset,
        "truncated": next.is_some(),
        "order_stable": meta.order_stable,
        "limit_injected": meta.limit_injected,
        "detail": "full",
        "format": "json",
    });
    if meta.limit_injected {
        out["row_limit"] = json!(QUERY_GRAPH_ROW_LIMIT);
    }
    if let Some(next) = next {
        out["next_offset"] = json!(next);
    }
    out
}

/// The rows as text, for a reader: `rows` alone tells a value that is not set from the text `NULL`.
fn format_query_result(columns: &[String], rows: &[PageRow]) -> String {
    let mut out = columns.join(" | ");
    for row in rows {
        let cells: Vec<&str> = row
            .iter()
            .map(|it| it.as_deref().unwrap_or("NULL"))
            .collect();
        out.push('\n');
        out.push_str(&cells.join(" | "));
    }
    out
}
