//! Issue #444: strict ground truth for same-file, constructor-typed receivers.

use crate::common::TempDirExt;
use ai_architect_mcp::{graph_store::GraphStore, indexer, resolver};
use std::collections::BTreeSet;

const TYPESCRIPT: &str =
    include_str!("../fixtures/graph_accuracy/constructed_receivers/transport.ts");
const JAVASCRIPT: &str =
    include_str!("../fixtures/graph_accuracy/constructed_receivers/transport.js");

fn assert_constructor_receiver_truth(file: &str, body: &str) {
    let tmp = tempfile::tempdir()
        .expect("create fixture directory")
        .keep_managed();
    let source = tmp.join("source");
    std::fs::create_dir(&source).expect("create source directory");
    std::fs::write(source.join(file), body).expect("write fixture");
    let graph = tmp.join("graph");
    indexer::index_codebase(&source, &graph).expect("index fixture");
    let store = GraphStore::open_or_create(&graph).expect("open fixture graph");
    resolver::resolve_graph(&store).expect("resolve fixture");

    let observed: BTreeSet<_> = store
        .execute_query(
            "MATCH (a:Function)-[:Calls_Function_Method]->(b:Method) \
             RETURN a.qualified_name, b.qualified_name",
        )
        .expect("read receiver method edges")
        .rows
        .into_iter()
        .map(|row| (row[0].clone(), row[1].clone()))
        .collect();
    // Complete truth set: parameters, factory results, conditional
    // constructors and shadowed class names do not prove a concrete method.
    let expected = BTreeSet::from([
        (
            format!("{file}::queueInherited"),
            format!("{file}::ParcelVan::dispatch"),
        ),
        (
            format!("{file}::queueNearestOverride"),
            format!("{file}::PriorityVan::dispatch"),
        ),
        (
            format!("{file}::queueParenthesized"),
            format!("{file}::ParcelVan::dispatch"),
        ),
        (
            format!("{file}::queueVan"),
            format!("{file}::ParcelVan::dispatch"),
        ),
        (
            format!("{file}::queueBike"),
            format!("{file}::CargoBike::dispatch"),
        ),
    ]);
    let missing: Vec<_> = expected.difference(&observed).collect();
    let spurious: Vec<_> = observed.difference(&expected).collect();
    eprintln!(
        "{file}: constructor receiver truth {}/{}; {} spurious",
        expected.len() - missing.len(),
        expected.len(),
        spurious.len()
    );
    assert!(
        missing.is_empty() && spurious.is_empty(),
        "{file}: missing={missing:?}; spurious={spurious:?}"
    );
}

#[test]
fn typescript_constructor_receiver_truth() {
    assert_constructor_receiver_truth("transport.ts", TYPESCRIPT);
}

#[test]
fn javascript_constructor_receiver_truth() {
    assert_constructor_receiver_truth("transport.js", JAVASCRIPT);
}
