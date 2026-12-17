//! Strict caller/line/target oracle for the supported Python import shape.

use crate::common::TempDirExt;
use crate::graph_accuracy_calls_scoring::collect_per_site_calls;
use ai_architect_mcp::{graph_store::GraphStore, indexer, resolver};
use std::collections::BTreeSet;

#[test]
fn python_imported_receiver_truth() {
    let root = tempfile::tempdir().unwrap().keep_managed();
    let source = root.join("source");
    let graph = root.join("graph");
    std::fs::create_dir_all(source.join("pkg")).unwrap();
    let worker = "class Worker:\n    def run(self):\n        return 1\n";
    for (name, body) in [
        ("pkg/__init__.py", String::new()),
        ("pkg/workers.py", worker.to_owned()),
        ("pkg/other.py", worker.to_owned()),
        ("pkg/decorated.py", format!("@decorate\n{worker}")),
        ("pkg/shadowed.py", "from .workers import Worker as Chosen\ndef shadowed(Chosen):\n    w = Chosen()\n    return w.run()\n".to_owned()),
        (
            "pkg/client.py",
            concat!(
                "from .workers import Worker as Chosen\n",
                "from .decorated import Worker as Decorated\n",
                "def go():\n",
                "    w = Chosen()\n",
                "    return w.run()\n",
                "def unproven():\n",
                "    w = Decorated()\n",
                "    return w.run()\n"
            )
            .to_owned(),
        ),
    ] {
        std::fs::write(source.join(name), body).unwrap();
    }
    indexer::index_codebase(&source, &graph).unwrap();
    let store = GraphStore::open_or_create(&graph).unwrap();
    resolver::resolve_graph(&store).unwrap();

    let observed: BTreeSet<_> = collect_per_site_calls(&store)
        .into_iter()
        .filter(|(caller, _, target)| {
            (caller.starts_with("pkg/client.py::") || caller.starts_with("pkg/shadowed.py::"))
                && target.ends_with("::run")
        })
        .collect();
    let expected = BTreeSet::from([(
        "pkg/client.py::go".to_owned(),
        5,
        "pkg/workers.py::Worker::run".to_owned(),
    )]);
    assert_eq!(observed, expected);
}
