//! Every edge of a symbol and every membership of a clustering can be read, however many there are (ADR-0061).

use super::*;
use crate::graph_store::{cypher_str, GraphStore, NODE_FUNCTION};
use std::collections::BTreeSet;

const CALLERS: usize = 3_000;

const TARGET: &str = "src/lib.rs::target";

fn caller(i: usize) -> String {
    format!("src/callers.rs::caller_number_{i}")
}

/// A graph where `CALLERS` functions call `TARGET`.
fn index_callers(graph: &Path) {
    let store = GraphStore::open_or_create(graph).unwrap();
    store.create_schema().unwrap();
    let row = |id: &str| {
        let name = id.rsplit("::").next().unwrap();
        let columns = [("id", id), ("name", name), ("qualified_name", id)];
        columns
            .map(|(column, value)| (column.to_string(), cypher_str(value)))
            .to_vec()
    };
    let mut functions: Vec<_> = (0..CALLERS).map(|i| row(&caller(i))).collect();
    functions.push(row(TARGET));
    store.bulk_insert_nodes(NODE_FUNCTION, &functions).unwrap();
    let calls = |i| (caller(i), TARGET.to_string(), Default::default());
    let calls: Vec<_> = (0..CALLERS).map(calls).collect();
    store
        .bulk_insert_edges("Calls_Function_Function", &calls)
        .unwrap();
}

/// What the server sends for a call: one text, which a reader takes whole.
fn sent(tool: &str, arguments: Value) -> Value {
    let call = json!({ "name": tool, "arguments": arguments });
    let envelope = crate::server::handle_tool_call(&call, crate::tool_profile::ToolProfile::Full);
    let text = envelope["content"][0]["text"].as_str().unwrap();
    assert!(
        text.len() <= MAX_RESPONSE_CHARS,
        "{} characters",
        text.len()
    );
    let answer: Value = serde_json::from_str(text).unwrap();
    assert_eq!(
        text,
        answer.to_string(),
        "a page is measured without indentation"
    );
    answer
}

#[test]
fn a_symbol_with_thousands_of_callers_lists_each_of_them_once_over_its_pages() {
    let tmp = tempfile::tempdir().unwrap();
    let graph = tmp.path().join("graph");
    index_callers(&graph);

    let mut seen = Vec::new();
    let mut offset = 0;
    let mut pages = 0;
    loop {
        let page = sent(
            "get_symbol",
            json!({ "graph_path": graph, "qualified_name": TARGET, "offset": offset }),
        );
        assert!(page.get("graph_freshness").is_some(), "{page}");
        assert_eq!(page["total_count"], CALLERS, "{page}");
        let callers = page["edges_in"].as_array().unwrap();
        seen.extend(callers.iter().map(|edge| edge.to_string()));
        pages += 1;
        match page["next_offset"].as_u64() {
            Some(next) => offset = next,
            None => break,
        }
    }

    assert!(pages > 1, "one page held them all: this proves nothing");
    assert_eq!(seen.len(), CALLERS);
    let named = |i: usize| {
        seen.iter()
            .any(|edge| edge.contains(&format!("{}\"", caller(i))))
    };
    assert_eq!(
        seen.iter().collect::<BTreeSet<_>>().len(),
        CALLERS,
        "one was given twice"
    );
    assert!([0, 1, CALLERS / 2, CALLERS - 1].into_iter().all(named));
}

/// The answer held the first 10,000 memberships and said to query the graph for the others.
#[test]
fn the_pages_of_cluster_graph_together_hold_every_membership() {
    const FUNCTIONS: usize = 3_000;
    let dir = tempfile::tempdir().unwrap();
    let graph = dir.path().join("graph");
    let store = graph_store::GraphStore::open_or_create(&graph).unwrap();
    store.create_schema().unwrap();
    let row = |i: usize| {
        ["id", "name", "qualified_name"]
            .map(|column| (column.to_string(), format!("m.rs::f{i:05}")))
            .to_vec()
    };
    let rows: Vec<_> = (0..FUNCTIONS).map(row).collect();
    store.bulk_insert_nodes("Function", &rows).unwrap();
    let calls = |i: usize| (rows[i - 1][0].1.clone(), rows[i][0].1.clone(), vec![]);
    let calls: Vec<_> = (1..FUNCTIONS).map(calls).collect();
    store
        .bulk_insert_edges("Calls_Function_Function", &calls)
        .unwrap();
    drop(store);

    let (mut seen, mut offset, mut pages) = (Vec::new(), Some(0), 0);
    while let Some(at) = offset {
        let page = sent(
            "cluster_graph",
            json!({ "graph_path": graph, "offset": at }),
        );
        assert_eq!(
            (&page["status"], &page["total_memberships"]),
            (&json!("ok"), &json!(FUNCTIONS))
        );
        assert_eq!(page.get("modularity").is_some(), at == 0, "clustered again");
        let names = page["clusters"].as_array().unwrap().iter();
        seen.extend(names.map(|c| c["qualified_name"].as_str().unwrap().to_string()));
        offset = page["next_offset"].as_u64();
        pages += 1;
    }
    let whole: Vec<String> = rows.iter().map(|row| row[0].1.clone()).collect();
    assert!(pages > 1);
    assert_eq!(seen, whole);
}

/// A later page is of the clusters that its request names, or says why there is none.
#[test]
fn a_page_of_other_clusters_or_of_none_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let graph = dir.path().join("graph");
    index_callers(&graph);
    let call = |offset: u64, resolution: Option<f64>| {
        let mut arguments = json!({ "graph_path": graph, "offset": offset });
        if let Some(resolution) = resolution {
            arguments["resolution_param"] = json!(resolution);
        }
        let answer = sent("cluster_graph", arguments);
        let told = answer["message"].as_str().unwrap_or("").to_string();
        (answer["status"].as_str().unwrap().to_string(), told)
    };
    let refused = |why: &str| {
        let what = format!("clusters_missing: {why}; call cluster_graph with offset 0 first");
        ("error".to_string(), what)
    };
    let ok = ("ok".to_string(), String::new());
    assert_eq!(call(1, None), refused("the graph has no clusters"));
    for resolution in [0.1, 1.0, 1e300] {
        assert_eq!(call(0, Some(resolution)), ok);
        assert_eq!(call(1, Some(resolution)), ok);
        assert_eq!(call(1, None), ok);
        let of_another = refused(
            "the clusters are of another resolution_param, or the graph does not say of which",
        );
        assert_eq!(call(1, Some(2.5)), of_another);
        // One cluster that does not say its resolution is enough: it may be of another one.
        let untold = "MATCH (c:Community) WITH c LIMIT 1 SET c.resolution_param = NULL";
        GraphStore::open_or_create(&graph)
            .unwrap()
            .execute_query(untold)
            .unwrap();
        assert_eq!(call(1, Some(resolution)), of_another);
        assert_eq!(call(1, None), ok);
    }
}
