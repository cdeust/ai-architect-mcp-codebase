//! The measured encodings of each query of the workload: the real library answers it, the real `token_surface`
//! renderer writes the answer three ways, and the characters of each are counted.

use ai_architect_mcp::graph_store::GraphStore;
use ai_architect_mcp::token_surface::{render_list, Detail, Format};
use ai_architect_mcp::{clustering, search};
use serde_json::{json, Map, Value};
use std::path::Path;

/// One query's three measured encodings.
pub(crate) struct Measured {
    pub(crate) label: String,
    pub(crate) question: String,
    pub(crate) json_chars: usize,
    pub(crate) tabular_chars: usize,
    pub(crate) ids_chars: usize,
    pub(crate) row_count: usize,
    /// Fixture files a grep/read agent would open to answer this question.
    pub(crate) grep_files: Vec<String>,
    pub(crate) grep_keyword: String,
}

/// Inputs to `measure` — bundled into a struct to keep the argument count sane.
struct MeasureInput<'a> {
    /// Tool name (also drives the response envelope).
    tool: &'a str,
    /// The full human question (its `Qn` prefix becomes the label).
    question: &'a str,
    /// Response key the list lives under (e.g. "results"/"rows"/"processes").
    key: &'a str,
    items: &'a [Value],
    columns: &'a [&'a str],
    id_field: &'a str,
    /// query_graph's redundant text table (present only in the JSON default).
    human_result: Option<String>,
    /// The keyword a grep-based agent would search for this question.
    grep_keyword: &'a str,
    /// Fixture files a grep/read agent would open to answer this question.
    grep_files: Vec<String>,
}

/// Serializes the response three ways (json / tabular / ids) with an identical
/// envelope and counts characters for each.
fn measure(input: MeasureInput) -> Measured {
    let mut envelope: Map<String, Value> = Map::new();
    envelope.insert("stage".into(), json!(3));
    envelope.insert("status".into(), json!("ok"));
    envelope.insert("tool".into(), json!(input.tool));
    envelope.insert("total_count".into(), json!(input.items.len()));
    envelope.insert("offset".into(), json!(0));
    envelope.insert("truncated".into(), json!(false));

    let build = |list: Value, cols: Option<Value>, result: Option<&String>| -> usize {
        let mut obj = envelope.clone();
        obj.insert(input.key.to_string(), list);
        if let Some(c) = cols {
            obj.insert("columns".to_string(), c);
        }
        if let Some(r) = result {
            obj.insert("result".to_string(), Value::String(r.clone()));
        }
        serde_json::to_string(&Value::Object(obj))
            .map(|s| s.len())
            .unwrap_or(0)
    };

    let json_v = render_list(
        input.items,
        input.columns,
        input.id_field,
        &Detail::Full,
        &Format::Json,
    );
    let tab_v = render_list(
        input.items,
        input.columns,
        input.id_field,
        &Detail::Full,
        &Format::Tabular,
    );
    let ids_v = render_list(
        input.items,
        input.columns,
        input.id_field,
        &Detail::Ids,
        &Format::Json,
    );

    Measured {
        label: input.question.split(':').next().unwrap_or("Q").to_string(),
        question: input.question.to_string(),
        json_chars: build(json_v.value, None, input.human_result.as_ref()),
        tabular_chars: build(tab_v.value, tab_v.columns, None),
        ids_chars: build(ids_v.value, None, None),
        row_count: input.items.len(),
        grep_files: input.grep_files,
        grep_keyword: input.grep_keyword.to_string(),
    }
}

pub(crate) fn measure_search(
    store: &GraphStore,
    graph: &Path,
    query: &str,
    question: &str,
) -> Measured {
    let index_dir = search::resolve_search_index_dir(graph);
    let opts = search::SearchOptions {
        limit: 50,
        label_filter: None,
        min_score: 0.01,
    };
    let hits = search::search_graph(store, query, &opts, index_dir.as_deref()).unwrap_or_default();
    let items: Vec<Value> = hits
        .iter()
        .map(|r| {
            json!({
                "qualified_name": r.qualified_name,
                "name": r.name,
                "kind": r.label,
                "file_path": r.file_path,
                "score": format!("{:.4}", r.score),
                "start_line": r.start_line,
                "end_line": r.end_line,
                "community_id": r.community_id,
            })
        })
        .collect();
    let columns = [
        "qualified_name",
        "name",
        "kind",
        "file_path",
        "score",
        "start_line",
        "end_line",
        "community_id",
    ];
    let files: Vec<String> = hits
        .iter()
        .map(|r| r.file_path.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    measure(MeasureInput {
        tool: "search_codebase",
        question,
        key: "results",
        items: &items,
        columns: &columns,
        id_field: "qualified_name",
        human_result: None,
        grep_keyword: query,
        grep_files: files,
    })
}

pub(crate) fn measure_query_functions(store: &GraphStore, question: &str) -> Measured {
    // Mirrors query_graph: RETURN rows as arrays + a human-readable `result`.
    let qr = store
        .execute_query("MATCH (f:Function) RETURN f.qualified_name, f.name")
        .expect("query");
    let items: Vec<Value> = qr
        .rows
        .iter()
        .map(|row| json!({ "qualified_name": row[0], "name": row.get(1).cloned().unwrap_or_default() }))
        .collect();
    let columns = ["qualified_name", "name"];
    // The redundant human table query_graph emits by default.
    let mut human = String::from("qualified_name | name\n");
    for row in &qr.rows {
        human.push_str(&format!(
            "{} | {}\n",
            row[0],
            row.get(1).cloned().unwrap_or_default()
        ));
    }
    measure(MeasureInput {
        tool: "query_graph",
        question,
        key: "rows",
        items: &items,
        columns: &columns,
        id_field: "qualified_name",
        human_result: Some(human),
        grep_keyword: "def ",
        grep_files: vec![],
    })
}

pub(crate) fn measure_processes(store: &GraphStore, question: &str) -> Measured {
    let procs = clustering::get_processes(store).unwrap_or_default();
    let items: Vec<Value> = procs
        .iter()
        .map(|p| {
            json!({
                "name": p.name,
                "entry_point": p.entry_point,
                "entry_kind": p.entry_kind,
                "depth": p.depth,
                "node_count": p.node_count,
            })
        })
        .collect();
    let columns = ["name", "entry_point", "entry_kind", "depth", "node_count"];
    measure(MeasureInput {
        tool: "get_processes",
        question,
        key: "processes",
        items: &items,
        columns: &columns,
        id_field: "name",
        human_result: None,
        grep_keyword: "def main",
        grep_files: vec![],
    })
}

pub(crate) fn measure_impact(store: &GraphStore, qn: &str, question: &str) -> Measured {
    let impact = clustering::get_impact(store, qn).unwrap_or_else(|_| panic!("impact {qn}"));
    let items: Vec<Value> = impact
        .callers
        .iter()
        .map(|n| {
            json!({
                "id": n.id,
                "qualified_name": n.qualified_name,
                "label": n.label,
                "confidence": format!("{:.2}", n.confidence),
            })
        })
        .collect();
    let columns = ["qualified_name", "label", "confidence", "id"];
    let files: Vec<String> = impact
        .callers
        .iter()
        .filter_map(|n| n.qualified_name.split("::").next().map(String::from))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    measure(MeasureInput {
        tool: "get_impact",
        question,
        key: "callers",
        items: &items,
        columns: &columns,
        id_field: "qualified_name",
        human_result: None,
        grep_keyword: "core_process",
        grep_files: files,
    })
}
