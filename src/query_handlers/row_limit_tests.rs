//! Issue #334: the injected row bound must be reported when it cuts a result,
//! and paging must reach every row past it.
//!
//! Before the fix, a query with no LIMIT ran with `LIMIT 500`; a larger result
//! came back as 500 rows with `total_count: 500` and `truncated: false`, and no
//! offset could reach row 501.

use super::*;
use crate::graph_store::{GraphStore, NODE_FUNCTION};
use crate::response_budget;

const N: usize = QUERY_GRAPH_ROW_LIMIT;

#[test]
fn an_injected_limit_that_cuts_the_result_reports_truncated() {
    let (_dir, graph) = seeded_graph("row_limit_cut", 2 * N);
    let query = "MATCH (n:Function) RETURN n.id ORDER BY n.id";
    let page = query_page(&graph, query, 0);
    assert_eq!(page["truncated"], json!(true), "{page}");
    assert_eq!(page["returned_count"], json!(N));
    assert_eq!(page["rows"].as_array().map(Vec::len), Some(N));
    assert_eq!(page["row_limit"], json!(N));
    assert_eq!(page["next_offset"], json!(N));
    assert_eq!(page["limit_injected"], json!(true));

    // Page 2 of a 2N-row result is complete and nothing follows it.
    let page = query_page(&graph, query, N as u64);
    assert_eq!(page["truncated"], json!(false), "{page}");
    assert_eq!(page["returned_count"], json!(N));
    assert_eq!(page["total_count"], json!(2 * N));
    assert!(page.get("next_offset").is_none());

    // A SKIP of the caller is part of the result, not of the page.
    let mine = query_page(&graph, &format!("{query} SKIP 10"), N as u64);
    assert_eq!(mine["rows"][0][0], json!(format!("f{:04}", N + 10)));
    assert_eq!(mine["total_count"], json!(2 * N - 10), "{mine}");

    // The caller declared LIMIT N + 1: that bound is theirs, every row it
    // admits is returned, and no probe row is dropped.
    let page = query_page(&graph, &format!("{query} LIMIT {}", N + 1), 0);
    assert_eq!(page["truncated"], json!(false), "{page}");
    assert_eq!(page["total_count"], json!(N + 1));
    assert_eq!(page["returned_count"], json!(N + 1));
    assert!(page.get("row_limit").is_none(), "{page}");
    assert!(page.get("next_offset").is_none());
}

/// `{}` in place of null, or an empty text for both, would answer that a value was recorded.
#[test]
fn a_value_that_is_not_set_is_null_and_an_empty_text_is_a_text() {
    let (_dir, graph) = seeded_graph("row_unset", 1);
    let one = "MATCH (n:Function) RETURN n.id, '' AS empty, n.return_type AS unset";
    for query in [one.to_owned(), format!("{one} UNION ALL {one}")] {
        let page = query_page(&graph, &query, 0);
        assert_eq!(page["rows"][0], json!(["f0000", "", null]), "{page}");
        let text = page["result"].as_str().unwrap();
        assert!(text.contains("f0000 |  | NULL"), "{text}");
    }
}

/// An offset past 100,000 and a result of more than 100,501 rows were both refused.
#[test]
fn a_result_of_a_quarter_of_a_million_rows_is_read_to_its_end() {
    let (_dir, graph) = seeded_graph("row_limit_large", 1);
    let rows = 250_000;
    for bound in ["", " LIMIT 1000000"] {
        let query = format!("UNWIND range(1, {rows}) AS i RETURN i ORDER BY i{bound}");
        let page = query_page(&graph, &query, 200_000);
        assert_eq!(page["rows"][0], json!(["200001"]), "{bound}");
        assert_eq!(page["truncated"], json!(true));
        let last = query_page(&graph, &query, rows - 1);
        assert_eq!(last["rows"], json!([[rows.to_string()]]));
        assert_eq!(last["total_count"], json!(rows));
        assert_eq!(last["truncated"], json!(false));
        let past = query_page(&graph, &query, rows + 5);
        assert_eq!(past["returned_count"], json!(0));
        assert_eq!(past["total_count"], json!(rows), "{bound}");
    }
}

/// A graph on disk with `count` Function nodes whose ids sort in insertion
/// order (`f0000`, `f0001`, ...). The store handle is dropped so the read
/// path's cache opens its own.
fn seeded_graph(prefix: &str, count: usize) -> (tempfile::TempDir, String) {
    let dir = tempfile::Builder::new()
        .prefix(prefix)
        .tempdir()
        .expect("tempdir");
    let db = dir.path().join("db");
    let store = GraphStore::open_or_create(&db).expect("open_or_create");
    store.create_schema().expect("create_schema");
    let nodes: Vec<Vec<(String, String)>> = (0..count)
        .map(|i| {
            let id = format!("f{i:04}");
            [
                ("id", id.clone()),
                ("name", id.clone()),
                ("qualified_name", format!("m.rs::{id}")),
                ("start_line", "1".to_string()),
                ("end_line", "1".to_string()),
                ("visibility", "pub".to_string()),
                ("is_async", "false".to_string()),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect()
        })
        .collect();
    store
        .bulk_insert_nodes(NODE_FUNCTION, &nodes)
        .expect("seed");
    drop(store);
    let path = db.to_str().expect("utf-8 temp path").to_string();
    (dir, path)
}

fn query_page(graph: &str, query: &str, offset: u64) -> Value {
    do_query_graph(&json!({"graph_path": graph, "query": query, "offset": offset}))
        .unwrap_or_else(|e| panic!("query_graph failed at offset {offset}: {e}"))
}

#[test]
fn paging_walks_past_the_injected_row_limit_without_gap_or_duplicate() {
    let total = N + 25;
    let (_dir, graph) = seeded_graph("row_limit_walk", total);
    let query = "MATCH (n:Function) RETURN n.id ORDER BY n.id";

    let first = query_page(&graph, query, 0);
    assert_eq!(first["truncated"], json!(true), "{first}");
    assert_eq!(first["row_limit"], json!(N));

    let mut walked: Vec<String> = Vec::new();
    let mut offset = 0;
    loop {
        let page = query_page(&graph, query, offset);
        let cells = page["rows"].as_array().cloned().unwrap_or_default();
        walked.extend(cells.iter().filter_map(|r| r[0].as_str().map(String::from)));
        match page.get("next_offset").and_then(Value::as_u64) {
            Some(next) => {
                assert!(next > offset, "cursor must advance: {next} <= {offset}");
                offset = next;
            }
            None => break,
        }
    }
    let expected: Vec<String> = (0..total).map(|i| format!("f{i:04}")).collect();
    assert_eq!(walked, expected, "every row once, in order");

    // Exactly N matching rows through the engine: no cut, no cursor.
    let exact = query_page(
        &graph,
        &format!("MATCH (n:Function) WHERE n.id < 'f{N:04}' RETURN n.id"),
        0,
    );
    assert_eq!(exact["truncated"], json!(false), "{exact}");
    assert_eq!(exact["total_count"], json!(N));
    assert!(exact.get("next_offset").is_none());

    // A caller LIMIT keeps its meaning: no row_limit, no truncation.
    let mine = query_page(&graph, "MATCH (n:Function) RETURN n.id LIMIT 4", 0);
    assert_eq!(mine["limit_injected"], json!(false));
    assert_eq!(mine["total_count"], json!(4));
    assert_eq!(mine["truncated"], json!(false));
    assert!(mine.get("row_limit").is_none(), "{mine}");
}

/// A huge offset must stay an ordinary empty page rather than become an engine
/// error over the printed literal.
#[test]
fn a_huge_offset_is_an_empty_page_not_an_engine_error() {
    let (_dir, graph) = seeded_graph("row_limit_huge_offset", 3);
    let page = query_page(&graph, "MATCH (n:Function) RETURN n.id", u64::MAX);
    assert_eq!(page["returned_count"], json!(0), "{page}");
    assert_eq!(page["truncated"], json!(false));
    assert!(page.get("next_offset").is_none());
}

/// Every row of `query`, page after page, and how many pages there were.
fn walk(graph: &str, query: &str) -> (Vec<Value>, usize) {
    let (mut rows, mut offset) = (Vec::new(), 0);
    for pages in 1.. {
        let page = query_page(graph, query, offset);
        rows.extend(page["rows"].as_array().unwrap().iter().cloned());
        match page.get("next_offset").and_then(Value::as_u64) {
            Some(next) => offset = next,
            None => return (rows, pages),
        }
    }
    unreachable!("the pages have an end")
}

/// A clause after a UNION belongs to its last branch: a page that asked the engine to skip rows gave those of the
/// first branch again, and left out as many of the last.
#[test]
fn the_pages_of_a_union_give_each_row_of_its_branches_once() {
    let (_dir, graph) = seeded_graph("row_limit_union", 1);
    let branch = |from: usize, to: usize| format!("UNWIND range({from}, {to}) AS i RETURN i");
    let wide = |from, to| {
        branch(from, to).replace(
            "RETURN i",
            "RETURN concat(repeat('x', 200), cast(i, 'STRING')) AS i",
        )
    };
    for (keyword, first, last) in [
        ("UNION ALL", branch(1, 40), branch(41, 3 * N)),
        ("union all", wide(1, 2 * N), wide(2 * N + 1, 2 * N + 40)),
        // Each row of the last branch is one of the first, then come the others.
        ("UNION", branch(1, N + 1), branch(1, 3 * N)),
    ] {
        let query = format!("{first} {keyword} {last}");
        let (rows, _) = walk(&graph, &query);
        let ends = |row: &Value| row[0].as_str().unwrap().trim_start_matches('x').to_string();
        let mut seen: Vec<usize> = rows.iter().map(|r| ends(r).parse().unwrap()).collect();
        assert_eq!(rows, walk(&graph, &query).0, "{query}: another order");
        seen.sort_unstable();
        let end = seen.last().copied().unwrap_or_default();
        assert!(
            seen == (1..=end).collect::<Vec<_>>(),
            "{query}: a row is missing or twice"
        );
        assert!(end > 2 * N, "{query}: {end}");
    }
    let second = query_page(
        &graph,
        &format!("{} UNION ALL {}", branch(1, 3), branch(4, 6)),
        1,
    );
    assert_eq!(second["total_count"], json!(6), "{second}");
    assert_eq!(second["returned_count"], json!(5));
    assert_eq!(second["order_stable"], json!(true));
}

/// The rows are sent as arrays and as text: with the fields around them they went past what the host takes.
#[test]
fn a_page_of_wide_rows_is_an_answer_that_the_host_takes() {
    let (_dir, graph) = seeded_graph("row_limit_wide", 1);
    let wide = |width| format!("UNWIND range(1, 900) AS i RETURN i, repeat('\"', {width}) AS wide");
    for width in (1..400).step_by(7) {
        let sent = query_page(&graph, &wide(width), 0).to_string().len();
        assert!(
            sent <= response_budget::MAX_RESPONSE_CHARS,
            "{width}: {sent}"
        );
    }
    for width in [1, 90, 9_000] {
        let (rows, pages) = walk(&graph, &wide(width));
        assert_eq!(rows.len(), 900, "{width}");
        assert!(pages > 1, "{width}");
    }
}
