//! A process is followed to its end, however long its chain of calls is (ADR-0061).

use super::*;
use crate::graph_store::{cypher_str, NODE_FUNCTION};

const CALLS: usize = 1_000;

#[test]
fn a_chain_of_a_thousand_calls_is_one_process_with_every_step() {
    let tmp = tempfile::tempdir().unwrap();
    let store = GraphStore::open_or_create(&tmp.path().join("graph")).unwrap();
    store.create_schema().unwrap();
    let name = |i: usize| {
        if i == 0 {
            "main".to_string()
        } else {
            format!("step_{i}")
        }
    };
    let id = |i: usize| format!("app.py::{}", name(i));
    let row = |i: usize| {
        let columns = [("id", id(i)), ("name", name(i)), ("qualified_name", id(i))];
        columns
            .map(|(column, value)| (column.to_string(), cypher_str(&value)))
            .to_vec()
    };
    let functions: Vec<_> = (0..=CALLS).map(row).collect();
    store.bulk_insert_nodes(NODE_FUNCTION, &functions).unwrap();
    let calls: Vec<_> = (0..CALLS)
        .map(|i| (id(i), id(i + 1), Default::default()))
        .collect();
    store
        .bulk_insert_edges("Calls_Function_Function", &calls)
        .unwrap();

    trace_processes(&store).unwrap();

    let processes = get_processes(&store).unwrap();
    let main = processes
        .iter()
        .find(|p| p.entry_point == id(0))
        .expect("the process of main");
    assert_eq!(
        (main.depth, main.node_count),
        (CALLS as u64, CALLS as u64 + 1)
    );
    let last = format!(
        "MATCH (f:Function {{id: {}}})-[r:ParticipatesIn_Function_Process]->(p:Process) \
         WHERE p.entry_point_id = 'app.py::main' RETURN r.depth",
        cypher_str(&id(CALLS))
    );
    assert_eq!(
        store.execute_query(&last).unwrap().rows,
        [[CALLS.to_string()]]
    );
}
