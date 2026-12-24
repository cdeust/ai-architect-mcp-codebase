//! Stage 3a — `query_graph`: read-only Cypher execution, injection/safety
//! filters, and pagination/limit helpers. Extracted from `main.rs` per
//! issue #151 (Fowler: Extract Class).

use crate::token_surface;
use serde_json::{json, Value};
use std::path::Path;

#[cfg(test)]
#[path = "query_handlers_tests.rs"]
mod tests;

mod compiler_http_view;
mod graph_paths;
mod pages;
mod read_only_gate;
#[cfg(test)]
mod row_limit_tests;

pub(crate) use graph_paths::{
    discard_graph, forget_graph_sidecars, prepare_full_rebuild, validate_graph_path_safe,
    write_graph_meta,
};
// Both full paths now go through `prepare_full_rebuild` (#478); only tests
// reference these directly.
#[cfg(test)]
pub(crate) use graph_paths::{remove_stale_graph_artifact, FORBIDDEN_GRAPH_PATH_PREFIXES};
use pages::run_gated_cypher;
#[cfg(test)]
pub(crate) use pages::QUERY_GRAPH_ROW_LIMIT;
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
            token_surface::Format::Json => {}
        },
    }
}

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

/// Whether `query` joins the results of several queries. A clause at its end belongs to the last of them.
fn is_union(query: &str) -> bool {
    declares(query, "union")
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
