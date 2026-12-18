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

#[test]
fn escaped_inherited_owner_keeps_its_exact_graph_spelling() {
    use crate::graph_accuracy_calls_scoring::collect_per_site_calls;

    let tmp = tempfile::tempdir().unwrap().keep_managed();
    let source = tmp.join("source");
    let graph = tmp.join("graph");
    std::fs::create_dir(&source).unwrap();
    std::fs::write(
        source.join("escaped.ts"),
        r#"class B\u0061se { dispatch() { return 1; } }
class Child extends Ba\u0073e {}
class Handl\u{65}r { run() { return 2; } }
class Wrapper { readonly worker = new H\u0061ndler(); }
class Other { dispatch() { return 3; } run() { return 4; } }
export function inherits() {
  const child = new Child();
  return child.dispatch();
}
export function field() {
  const wrapper = new Wrapper();
  return wrapper.worker.run();
}
"#,
    )
    .unwrap();
    indexer::index_codebase(&source, &graph).unwrap();
    let store = GraphStore::open_or_create(&graph).unwrap();
    resolver::resolve_graph(&store).unwrap();
    let observed: BTreeSet<_> = collect_per_site_calls(&store)
        .into_iter()
        .filter(|(caller, _, callee)| {
            matches!(
                caller.as_str(),
                "escaped.ts::inherits" | "escaped.ts::field"
            ) && (callee.ends_with("::dispatch") || callee.ends_with("::run"))
        })
        .collect();
    assert_eq!(
        observed,
        // The field-chain case is outside the previously proved subset.
        BTreeSet::from([(
            "escaped.ts::inherits".to_owned(),
            8,
            r"escaped.ts::B\u0061se::dispatch".to_owned(),
        )])
    );
}

#[test]
fn javascript_quoted_instance_constructor_can_replace_the_receiver() {
    use crate::graph_accuracy_calls_scoring::collect_per_site_calls;

    let tmp = tempfile::tempdir().unwrap().keep_managed();
    let source = tmp.join("source");
    let graph = tmp.join("graph");
    std::fs::create_dir(&source).unwrap();
    let file = "quoted_constructor.js";
    std::fs::write(
        source.join(file),
        r#"class Other { run() { return 1; } }
class Returning { "constructor"() { return new Other(); } run() { return 2; } }
class Ready { 'constructor'() { this.ready = true; } run() { return 3; } }
class Static { static "constructor"() { return new Other(); } run() { return 4; } }
export function unproved() { const instance = new Returning(); return instance.run(); }
export function ready() { const instance = new Ready(); return instance.run(); }
export function staticName() { const instance = new Static(); return instance.run(); }
"#,
    )
    .unwrap();
    indexer::index_codebase(&source, &graph).unwrap();
    let store = GraphStore::open_or_create(&graph).unwrap();
    resolver::resolve_graph(&store).unwrap();
    let observed: BTreeSet<_> = collect_per_site_calls(&store)
        .into_iter()
        .filter(|(caller, _, callee)| caller.starts_with(file) && callee.ends_with("::run"))
        .collect();
    assert_eq!(
        observed,
        BTreeSet::from([
            (format!("{file}::ready"), 6, format!("{file}::Ready::run")),
            (
                format!("{file}::staticName"),
                7,
                format!("{file}::Static::run"),
            ),
        ])
    );
}
