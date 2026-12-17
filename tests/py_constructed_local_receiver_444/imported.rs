//! Indexed Python import/receiver witnesses (issue #444).

use super::{index_and_resolve, method_calls_from, sites_of, TempDirExt, WORKERS};
use ai_architect_mcp::{graph_store::GraphStore, indexer, resolver};
use std::fs;

#[test]
fn direct_import_selects_the_exact_module_among_homonyms() {
    let (store, _res, _root) = index_and_resolve(
        "imported",
        &[
            ("workers.py", WORKERS),
            ("other.py", WORKERS),
            ("client.py", "from workers import Worker as Chosen\n\ndef go():\n    w = Chosen()\n    return w.run(3)\n"),
        ],
    );
    assert_eq!(
        method_calls_from(&store, "client.py::go"),
        vec![(
            "workers.py::Worker::run".to_owned(),
            "receiver-type".to_owned()
        )]
    );
    assert_eq!(
        sites_of(&store, "client.py::go", "w.run"),
        vec![("true".to_string(), "workers.py::Worker::run".to_string())]
    );
}

#[test]
fn module_package_ambiguity_and_decorated_targets_stay_unresolved() {
    let client = "from workers import Worker\n\ndef go():\n    w = Worker()\n    return w.run(3)\n";
    let decorated = "@decorate\nclass Worker:\n    def run(self, n):\n        return n\n";
    for (tag, files) in [
        (
            "import_package_collision",
            vec![("workers.py", WORKERS), ("workers/__init__.py", WORKERS)],
        ),
        (
            "import_decorated",
            vec![("workers.py", decorated), ("other.py", WORKERS)],
        ),
    ] {
        let mut files = files;
        files.push(("client.py", client));
        let (store, _res, _root) = index_and_resolve(tag, &files);
        assert!(
            method_calls_from(&store, "client.py::go").is_empty(),
            "{tag}"
        );
    }
}

#[test]
fn a_pruned_package_only_suppresses_its_own_import() {
    let (store, _res, _root) = index_and_resolve(
        "import_pruned_package",
        &[
            ("vendor.py", WORKERS),
            ("vendor/__init__.py", WORKERS),
            ("workers.py", WORKERS),
            (
                "client.py",
                "from vendor import Worker as Packaged\ndef ambiguous():\n    w = Packaged()\n    return w.run(3)\n",
            ),
            (
                "control.py",
                "from workers import Worker\ndef exact():\n    w = Worker()\n    return w.run(3)\n",
            ),
        ],
    );
    assert_eq!(
        sites_of(&store, "client.py::ambiguous", "w.run"),
        vec![("false".to_owned(), String::new())]
    );
    assert_eq!(
        sites_of(&store, "control.py::exact", "w.run"),
        vec![("true".to_owned(), "workers.py::Worker::run".to_owned())]
    );
}

#[test]
fn source_visible_hook_writes_decline_an_imported_receiver() {
    let client = "from workers import Worker\ndef go():\n    w = Worker()\n    return w.run(3)\n";
    for (tag, caller, provider) in [
        (
            "importer_lookup_hook",
            format!("{client}Worker.__getattribute__ = lookup\n"),
            WORKERS.to_owned(),
        ),
        (
            "provider_new_hook",
            client.to_owned(),
            format!("{WORKERS}Worker.__new__ = factory\n"),
        ),
    ] {
        let (store, _res, _root) = index_and_resolve(
            tag,
            &[
                ("workers.py", &provider),
                ("other.py", WORKERS),
                ("client.py", &caller),
            ],
        );
        assert_eq!(
            sites_of(&store, "client.py::go", "w.run"),
            vec![("false".to_owned(), String::new())],
            "{tag}",
        );
    }
}

#[test]
fn direct_relative_import_retracts_and_recovers_when_target_changes() {
    use ai_architect_mcp::indexer::{coverage, manifest, IndexOptions};

    let root = tempfile::tempdir().unwrap().keep_managed();
    let source = root.join("source");
    let graph = root.join("graph");
    let provider = source.join("app/worker.py");
    fs::create_dir_all(source.join("app")).unwrap();
    fs::write(source.join("app/__init__.py"), "").unwrap();
    fs::write(
        source.join("app/client.py"),
        "from .worker import Worker\n\ndef go():\n    w = Worker()\n    return w.run(3)\n",
    )
    .unwrap();
    fs::write(source.join("worker.py"), WORKERS).unwrap();
    fs::write(&provider, WORKERS).unwrap();

    let options = IndexOptions::default();
    let indexed = indexer::index_codebase_with_language(&source, &graph, &options).unwrap();
    coverage::save(&coverage::coverage_path(&root), &indexed.coverage).unwrap();
    let manifest = manifest::manifest_path(&root);
    indexer::write_full_manifest(&source, &manifest, &options).unwrap();
    let observed = || {
        let store = GraphStore::open_or_create(&graph).unwrap();
        resolver::resolve_graph(&store).unwrap();
        sites_of(&store, "app/client.py::go", "w.run")
    };
    let refresh = || {
        let prior = manifest::load(&manifest).unwrap();
        indexer::index_incremental(&source, &graph, &manifest, &options, &prior).unwrap();
    };
    let expected = vec![("true".to_owned(), "app/worker.py::Worker::run".to_owned())];
    let unresolved = vec![("false".to_owned(), String::new())];
    assert_eq!(observed(), expected);
    fs::write(&provider, format!("@decorate\n{WORKERS}")).unwrap();
    refresh();
    assert_eq!(observed(), unresolved);

    // Incomplete corpus coverage cannot attest that a conflicting module was absent.
    fs::write(&provider, WORKERS).unwrap();
    let partial = source.join("partial.py");
    fs::write(&partial, "def broken(\n").unwrap();
    refresh();
    assert_eq!(observed(), unresolved);

    fs::remove_file(partial).unwrap();
    refresh();
    assert_eq!(observed(), expected);

    // A nested repository is pruned before any of its Python files are
    // visited. This collision can therefore appear without any reparse.
    let package = source.join("app/worker");
    fs::create_dir(&package).unwrap();
    fs::create_dir(package.join(".git")).unwrap();
    fs::write(package.join("__init__.py"), WORKERS).unwrap();
    refresh();
    assert_eq!(observed(), unresolved);
    fs::remove_dir_all(package).unwrap();
    refresh();
    assert_eq!(observed(), expected);

    let store = GraphStore::open_or_create(&graph).unwrap();
    store
        .execute_query("ALTER TABLE Method DROP python_import_target")
        .unwrap();
    drop(store);
    assert_eq!(observed(), unresolved, "legacy graph is still readable");
    let prior = manifest::load(&manifest).unwrap();
    let Err(error) = indexer::index_incremental(&source, &graph, &manifest, &options, &prior)
    else {
        panic!("legacy graph was accepted for refresh");
    };
    assert!(error.contains("Python import receiver facts"), "{error}");
}
