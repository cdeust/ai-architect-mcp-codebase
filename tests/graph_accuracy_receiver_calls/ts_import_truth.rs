//! Strict caller/line/target oracle for the narrow TypeScript import shape.

use crate::common::TempDirExt;
use crate::graph_accuracy_calls_scoring::collect_per_site_calls;
use ai_architect_mcp::{graph_store::GraphStore, indexer, resolver};
use std::collections::BTreeSet;

#[test]
fn typescript_imported_receiver_truth() {
    let root = tempfile::tempdir().unwrap().keep_managed();
    let source = root.join("source");
    let graph = root.join("graph");
    std::fs::create_dir_all(source.join("a")).unwrap();
    std::fs::create_dir_all(source.join("b")).unwrap();
    std::fs::create_dir_all(source.join("a/hidden/.git")).unwrap();
    for (name, body) in [
        ("a/worker.ts", "export class Worker { run() { return 1; } }"),
        ("b/worker.ts", "export class Worker { run() { return 2; } }"),
        ("a/client.ts", "import { Worker as Chosen } from './worker';\nexport function go() {\n  const w = new Chosen();\n  return w.run();\n}\n"),
        ("a/shadowed.ts", "import { Worker as Chosen } from './worker';\nexport function go(Chosen: typeof Worker) {\n  const w = new Chosen();\n  return w.run();\n}\n"),
        ("a/hidden.ts", "export class Worker { run() { return 3; } }"),
        ("a/hidden/index.ts", "export class Worker { run() { return 4; } }"),
        ("a/pruned_target.ts", "import { Worker } from './hidden';\nexport function go() {\n  const w = new Worker();\n  return w.run();\n}\n"),
    ] {
        std::fs::write(source.join(name), body).unwrap();
    }
    indexer::index_codebase(&source, &graph).unwrap();
    let store = GraphStore::open_or_create(&graph).unwrap();
    resolver::resolve_graph(&store).unwrap();
    let observed: BTreeSet<_> = collect_per_site_calls(&store)
        .into_iter()
        .filter(|(caller, _, target)| {
            (caller.starts_with("a/client.ts::")
                || caller.starts_with("a/shadowed.ts::")
                || caller.starts_with("a/pruned_target.ts::"))
                && target.ends_with("::run")
        })
        .collect();
    assert_eq!(
        observed,
        BTreeSet::from([(
            "a/client.ts::go".to_owned(),
            4,
            "a/worker.ts::Worker::run".to_owned()
        )])
    );
}
