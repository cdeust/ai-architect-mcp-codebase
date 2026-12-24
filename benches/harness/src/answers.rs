// answers.rs — what an answer of a tool holds of what a label expects, and the score of the two.

use crate::scoring::{
    score_adjusted_rand, score_exact_match, score_f1, score_precision_recall_mean, ScoreType,
};
use serde_json::Value;
use std::collections::HashMap;

/// Route a payload+expected pair to the correct scorer.
pub fn score_response(
    tool: &str,
    score_type: ScoreType,
    payload: &Value,
    expected: &Value,
) -> Result<f64, String> {
    match score_type {
        ScoreType::ExactMatch => score_exact_from_payload(tool, payload, expected),
        ScoreType::F1Set => score_f1_from_payload(tool, payload, expected),
        ScoreType::AdjustedRand => score_ari_from_payload(payload, expected),
        ScoreType::PrecisionRecallMean => score_prmean_from_payload(payload, expected),
    }
}

/// Exact-match scoring: the tool is expected to produce a single qualified
/// name.
///   - search_codebase: results[0].qualified_name
///   - get_symbol: status=="ok" AND node is non-null — Q10 ("what module
///     is X in?") succeeds iff the symbol resolves at all; the spec doesn't
///     require us to extract a separate module concept the graph doesn't
///     carry yet.
fn score_exact_from_payload(tool: &str, payload: &Value, expected: &Value) -> Result<f64, String> {
    let expected_str =
        expected_field_str(expected, &["qualified_name", "value", "exists"]).unwrap_or_default();
    let actual_str = match tool {
        "search_codebase" => payload
            .get("results")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|r| r.get("qualified_name"))
            .and_then(|v| v.as_str())
            .map(String::from)
            .unwrap_or_default(),
        "get_symbol" => get_symbol_resolved_qn(payload, &expected_str),
        _ => payload.to_string(),
    };
    Ok(score_exact_match(&expected_str, &actual_str))
}

/// get_symbol responds with `{status, node: {label, data: "<string>"}, ...}`.
/// `data` is a stringified representation of the row returned by the graph
/// store (lbug serialises rows as `Vec<String>`), so we cannot json-project
/// into it.  A resolved symbol is one where `status == "ok"` AND `node` is
/// non-null AND `data` contains the expected qualified name as a substring.
/// Returning the expected string on match (else empty) lets the exact-match
/// scorer work unchanged.
fn get_symbol_resolved_qn(payload: &Value, expected: &str) -> String {
    let status = payload.get("status").and_then(|v| v.as_str()).unwrap_or("");
    if status != "ok" {
        return String::new();
    }
    let node = match payload.get("node") {
        Some(n) if !n.is_null() => n,
        _ => return String::new(),
    };
    let data = node
        .get("data")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    if expected.is_empty() || !data.contains(expected) {
        return String::new();
    }
    expected.to_string()
}

/// F1 scoring: extract a set of qualified names from the payload, compare to
/// the expected set.  The extraction key depends on the tool.
fn score_f1_from_payload(tool: &str, payload: &Value, expected: &Value) -> Result<f64, String> {
    let expected_set = expected_string_array(expected)?;
    let actual_set = extract_actual_set(tool, payload, expected);
    Ok(score_f1(&expected_set, &actual_set))
}

/// Maps an `expected` object's recognized key (see `expected_string_array`)
/// to the specific `get_context` relationship arrays that answer it. A label
/// asking "callers" must be scored against the relations that actually carry
/// call-like references — unioning every relationship kind (as a prior
/// version of this function did) counts unrelated `imports`/`implements`
/// edges as false positives and tanked precision on every q4/q5/q6 label
/// (root-cause verified live against `indexing_handlers.rs::do_index_codebase`:
/// 1 true caller vs a 21-item union — see issue #214 loss-ledger comment).
///
/// `called_by`/`calls` alone under-counts: a class instantiation
/// (`new ConsoleLogger(...)`) is graphed as a `Uses`/`UsedBy` edge, not
/// `Calls` (verified live on `logger.ts::ConsoleLogger`: `calls`/`called_by`
/// both empty, `used_by` holds the true caller). "Who calls/instantiates X"
/// is answered by the union of the call-edge and use-edge families, less what
/// cannot call (`may_call`).
fn get_context_relation_keys(expected: &Value) -> &'static [&'static str] {
    let obj = match expected.as_object() {
        Some(o) => o,
        None => return &[],
    };
    if obj.contains_key("callers") {
        &["called_by", "used_by"]
    } else if obj.contains_key("callees") {
        &["calls", "uses"]
    } else if obj.contains_key("implementors") {
        &["implemented_by"]
    } else if obj.contains_key("interfaces") {
        &["implements"]
    } else if obj.contains_key("imports") {
        &["imports"]
    } else {
        // Unrecognized expected shape: fall back to the full union so an
        // unanticipated label still gets *some* signal instead of an empty
        // actual set.
        &[
            "calls",
            "called_by",
            "implements",
            "implemented_by",
            "imports",
            "imported_by",
            "uses",
            "used_by",
        ]
    }
}

/// A caller is a function or a method, the convention of every q4 label. `used_by` also holds the fields of the type:
/// `private store: MemoryStore` uses the class and creates none.
fn may_call(item: &Value) -> bool {
    matches!(item["kind"].as_str(), Some("Function" | "Method"))
}

fn extract_actual_set(tool: &str, payload: &Value, expected: &Value) -> Vec<String> {
    match tool {
        "get_context" => {
            let mut out: Vec<String> = Vec::new();
            let callers = expected.get("callers").is_some();
            for rel in get_context_relation_keys(expected) {
                if let Some(arr) = payload
                    .get("relationships")
                    .and_then(|r| r.get(*rel))
                    .and_then(|v| v.as_array())
                {
                    for item in arr.iter().filter(|item| !callers || may_call(item)) {
                        if let Some(qn) = item.get("qualified_name").and_then(|v| v.as_str()) {
                            out.push(qn.to_string());
                        }
                    }
                }
            }
            out
        }
        "get_impact" => {
            // The real get_impact response has no `affected` field (it
            // never did — verified against src/clustering/impact.rs and the
            // tool's own MCP schema); the previous version of this function
            // read `payload.get("affected")` and always got None, so q7
            // (weight 0.15, the single highest-weighted query) always scored
            // against an empty actual set. Every existing q7 label happens
            // to expect `[]` too, so the miss was silently vacuous instead
            // of loud — see issue #214. Blast radius is the union of the
            // four real reverse-dependency lists the tool documents:
            // callers, importers, users, implementors.
            let mut out = Vec::new();
            for key in ["callers", "importers", "users", "implementors"] {
                if let Some(arr) = payload.get(key).and_then(|v| v.as_array()) {
                    for item in arr {
                        if let Some(qn) = item.get("qualified_name").and_then(|v| v.as_str()) {
                            out.push(qn.to_string());
                        }
                    }
                }
            }
            out
        }
        "query_graph" => {
            let mut out = Vec::new();
            if let Some(rows) = payload.get("rows").and_then(|v| v.as_array()) {
                for row in rows {
                    if let Some(arr) = row.as_array() {
                        if let Some(first) = arr.first().and_then(|v| v.as_str()) {
                            out.push(first.to_string());
                        }
                    }
                }
            }
            out
        }
        _ => Vec::new(),
    }
}

fn score_ari_from_payload(payload: &Value, expected: &Value) -> Result<f64, String> {
    // expected.partition = [{qn:"...", cluster: 0}, ...]
    // payload.clusters = [{qn:"...", cluster_id: N}, ...] (if present)
    let part = expected
        .get("partition")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "q12 expected.partition missing".to_string())?;
    let mut expected_labels: Vec<i64> = Vec::with_capacity(part.len());
    let mut actual_labels: Vec<i64> = Vec::with_capacity(part.len());
    let actual_map = build_cluster_map(payload);
    for row in part {
        let qn = row
            .get("qn")
            .and_then(|v| v.as_str())
            .ok_or("partition row missing qn")?;
        let c = row
            .get("cluster")
            .and_then(|v| v.as_i64())
            .ok_or("partition row missing cluster")?;
        expected_labels.push(c);
        actual_labels.push(*actual_map.get(qn).unwrap_or(&-1));
    }
    Ok(score_adjusted_rand(&expected_labels, &actual_labels))
}

fn build_cluster_map(payload: &Value) -> HashMap<String, i64> {
    let mut m = HashMap::new();
    if let Some(arr) = payload.get("clusters").and_then(|v| v.as_array()) {
        for item in arr {
            if let (Some(qn), Some(cid)) = (
                item.get("qn").and_then(|v| v.as_str()),
                item.get("cluster_id").and_then(|v| v.as_i64()),
            ) {
                m.insert(qn.to_string(), cid);
            }
        }
    }
    m
}

fn score_prmean_from_payload(payload: &Value, expected: &Value) -> Result<f64, String> {
    // source: B3 fix — validate_prd_against_graph returns
    // `{report: {findings: [{axis, severity, ...}]}}`, not a flat
    // `flagged_present` array. `parse_tool_payload` already unwraps
    // `content[0].text`, so `payload.report.findings[].axis` is the
    // canonical path; we still fall back to the flat form for older tools.
    let flagged = extract_axis_set(payload);
    let truth = expected_string_array(expected)?;
    Ok(score_precision_recall_mean(&flagged, &truth))
}

/// Collect the set of `axis` strings from a validate_prd_against_graph
/// response. Tries `report.findings[].axis` first (the real shape), then
/// falls back to a flat `flagged_present` array for compatibility with
/// any future tool that might emit the simpler form.
fn extract_axis_set(payload: &Value) -> Vec<String> {
    if let Some(findings) = payload
        .get("report")
        .and_then(|r| r.get("findings"))
        .and_then(|v| v.as_array())
    {
        let mut out: Vec<String> = findings
            .iter()
            .filter_map(|f| f.get("axis").and_then(|v| v.as_str()).map(String::from))
            .collect();
        out.sort();
        out.dedup();
        return out;
    }
    extract_strs(payload, "flagged_present")
}

fn extract_strs(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(|x| x.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|e| e.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

/// Pull a field out of the `expected` object by any of the candidate keys.
/// Returns the stringified form (booleans become "true"/"false").
fn expected_field_str(expected: &Value, keys: &[&str]) -> Option<String> {
    let obj = expected.as_object()?;
    for k in keys {
        if let Some(v) = obj.get(*k) {
            if let Some(s) = v.as_str() {
                return Some(s.to_string());
            }
            if let Some(b) = v.as_bool() {
                return Some(b.to_string());
            }
        }
    }
    None
}

/// Pull the canonical string-array out of an `expected` object — supports
/// the common keys used by q4-q14 labels.
fn expected_string_array(expected: &Value) -> Result<Vec<String>, String> {
    let obj = expected
        .as_object()
        .ok_or_else(|| format!("expected must be an object, got: {expected}"))?;
    for k in [
        "callers",
        "callees",
        "implementors",
        "interfaces",
        "symbols",
        "imports",
        "unresolved",
        "affected",
        "truly_present",
        "fields",
    ] {
        if let Some(arr) = obj.get(k).and_then(|v| v.as_array()) {
            return Ok(arr
                .iter()
                .filter_map(|e| e.as_str().map(String::from))
                .collect());
        }
    }
    Err(format!(
        "expected has no recognized array field: {expected}"
    ))
}

#[cfg(test)]
#[path = "answers_tests.rs"]
mod tests;
