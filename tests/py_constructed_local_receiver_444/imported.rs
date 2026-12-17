//! Indexed Python import/receiver witnesses (issue #444).

use super::{index_and_resolve, method_calls_from, sites_of, TempDirExt, WORKERS};
use ai_architect_mcp::{graph_store::GraphStore, indexer, resolver};
use std::fs;

#[test]
fn direct_import_selects_the_exact_module_among_homonyms() {
    let (store, _res, _root) = index_and_resolve(
        "imported",
        &[
            ("pkg/__init__.py", ""),
            ("pkg/workers.py", WORKERS),
            ("pkg/other.py", WORKERS),
            ("pkg/client.py", "from .workers import Worker as Chosen\n\ndef go():\n    w = Chosen()\n    return w.run(3)\n"),
        ],
    );
    assert_eq!(
        method_calls_from(&store, "pkg/client.py::go"),
        vec![(
            "pkg/workers.py::Worker::run".to_owned(),
            "receiver-type".to_owned()
        )]
    );
    assert_eq!(
        sites_of(&store, "pkg/client.py::go", "w.run"),
        vec![(
            "true".to_string(),
            "pkg/workers.py::Worker::run".to_string()
        )]
    );
}

#[test]
fn module_package_ambiguity_and_decorated_targets_stay_unresolved() {
    let client =
        "from .workers import Worker\n\ndef go():\n    w = Worker()\n    return w.run(3)\n";
    let decorated = "@decorate\nclass Worker:\n    def run(self, n):\n        return n\n";
    for (tag, files) in [
        (
            "import_package_collision",
            vec![
                ("pkg/workers.py", WORKERS),
                ("pkg/workers/__init__.py", WORKERS),
            ],
        ),
        (
            "import_decorated",
            vec![("pkg/workers.py", decorated), ("pkg/other.py", WORKERS)],
        ),
    ] {
        let mut files = files;
        files.extend([("pkg/__init__.py", ""), ("pkg/client.py", client)]);
        let (store, _res, _root) = index_and_resolve(tag, &files);
        assert!(
            method_calls_from(&store, "pkg/client.py::go").is_empty(),
            "{tag}"
        );
    }
}

#[test]
fn a_pruned_package_only_suppresses_its_own_import() {
    let (store, _res, _root) = index_and_resolve(
        "import_pruned_package",
        &[
            ("pkg/__init__.py", ""),
            ("pkg/vendor.py", WORKERS),
            ("pkg/vendor/__init__.py", WORKERS),
            ("pkg/workers.py", WORKERS),
            (
                "pkg/client.py",
                "from .vendor import Worker as Packaged\ndef ambiguous():\n    w = Packaged()\n    return w.run(3)\n",
            ),
            (
                "pkg/control.py",
                "from .workers import Worker\ndef exact():\n    w = Worker()\n    return w.run(3)\n",
            ),
        ],
    );
    assert_eq!(
        sites_of(&store, "pkg/client.py::ambiguous", "w.run"),
        vec![("false".to_owned(), String::new())]
    );
    assert_eq!(
        sites_of(&store, "pkg/control.py::exact", "w.run"),
        vec![("true".to_owned(), "pkg/workers.py::Worker::run".to_owned())]
    );
}

#[test]
fn source_visible_hook_writes_decline_an_imported_receiver() {
    let client = "from .workers import Worker\ndef go():\n    w = Worker()\n    return w.run(3)\n";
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
                ("pkg/__init__.py", ""),
                ("pkg/workers.py", &provider),
                ("pkg/other.py", WORKERS),
                ("pkg/client.py", &caller),
            ],
        );
        assert_eq!(
            sites_of(&store, "pkg/client.py::go", "w.run"),
            vec![("false".to_owned(), String::new())],
            "{tag}",
        );
    }
}

#[test]
fn absolute_imports_do_not_attest_a_flat_file_but_sibling_imports_can() {
    let builtin_name = "class list:\n    def count(self, value):\n        return 42\n";
    let (store, _res, _root) = index_and_resolve(
        "import_runtime_origin",
        &[
            ("builtins.py", builtin_name),
            ("workers.py", WORKERS),
            ("pkg/__init__.py", ""),
            ("pkg/builtins.py", builtin_name),
            (
                "absolute_builtin.py",
                "from builtins import list as Chosen\ndef go():\n    w = Chosen()\n    return w.count(3)\n",
            ),
            (
                "absolute_ordinary.py",
                "from workers import Worker\ndef go():\n    w = Worker()\n    return w.run(3)\n",
            ),
            (
                "pkg/relative.py",
                "from .builtins import list as Chosen\ndef go():\n    w = Chosen()\n    return w.count(3)\n",
            ),
            ("namespace/builtins.py", builtin_name),
            (
                "namespace/client.py",
                "from .builtins import list as Chosen\ndef go():\n    w = Chosen()\n    return w.count(3)\n",
            ),
        ],
    );
    let unresolved = vec![("false".to_owned(), String::new())];
    assert_eq!(
        sites_of(&store, "absolute_builtin.py::go", "w.count"),
        unresolved
    );
    assert_eq!(
        sites_of(&store, "absolute_ordinary.py::go", "w.run"),
        unresolved
    );
    assert_eq!(
        sites_of(&store, "namespace/client.py::go", "w.count"),
        unresolved
    );
    assert_eq!(
        sites_of(&store, "pkg/relative.py::go", "w.count"),
        vec![("true".to_owned(), "pkg/builtins.py::list::count".to_owned())]
    );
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
    let initializer = source.join("app/__init__.py");
    fs::write(
        &initializer,
        "from . import worker\nworker.Worker = replacement\n",
    )
    .unwrap();
    refresh();
    assert_eq!(observed(), unresolved);
    fs::write(&initializer, "# no package side effects\n").unwrap();
    refresh();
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

#[test]
fn an_aliased_import_declines_a_visibly_replaced_original_export() {
    let (store, _res, _root) = index_and_resolve(
        "aliased_export_rebinding",
        &[
            ("pkg/__init__.py", ""),
            ("pkg/workers.py", WORKERS),
            (
                "pkg/changed.py",
                concat!(
                    "from . import workers\n",
                    "class Replacement:\n    def run(self, n):\n        return n + 1\n",
                    "workers.Worker = Replacement\n",
                    "from .workers import Worker as Chosen\n",
                    "def go():\n    w = Chosen()\n    return w.run(3)\n"
                ),
            ),
            (
                "pkg/plain.py",
                "from .workers import Worker as Chosen\ndef go():\n    w = Chosen()\n    return w.run(3)\n",
            ),
        ],
    );
    assert_eq!(
        sites_of(&store, "pkg/changed.py::go", "w.run"),
        vec![("false".to_owned(), String::new())]
    );
    assert_eq!(
        sites_of(&store, "pkg/plain.py::go", "w.run"),
        vec![("true".to_owned(), "pkg/workers.py::Worker::run".to_owned())]
    );
}

#[test]
fn oversized_package_and_binary_candidates_decline_only_the_competing_name() {
    use ai_architect_mcp::{indexer::IndexOptions, parser::Language};

    let root = tempfile::tempdir().unwrap().keep_managed();
    let source = root.join("source");
    fs::create_dir_all(source.join("pkg/large")).unwrap();
    let write = |path: &str, text: &str| fs::write(source.join(path), text).unwrap();
    write("pkg/__init__.py", "");
    for stem in ["large", "native", "compiled", "unrelated"] {
        write(&format!("pkg/{stem}.py"), WORKERS);
        write(
            &format!("pkg/{stem}_client.py"),
            &format!(
                "from .{stem} import Worker\ndef go():\n    w = Worker()\n    return w.run(3)\n"
            ),
        );
    }
    fs::File::create(source.join("pkg/large/__init__.py"))
        .unwrap()
        .set_len(10_485_761)
        .unwrap();
    // Name-only opaque fixtures: the index never executes either artifact.
    write("pkg/native.cpython-test.so", "");
    write("pkg/compiled.pyc", "");
    write("pkg/other.pyd", "");
    for (tag, language_filter) in [("all", None), ("python", Some(Language::Python))] {
        let options = IndexOptions {
            language_filter,
            ..Default::default()
        };
        let graph = root.join(tag);
        indexer::index_codebase_with_language(&source, &graph, &options).unwrap();
        let store = GraphStore::open_or_create(&graph).unwrap();
        resolver::resolve_graph(&store).unwrap();
        for stem in ["large", "native", "compiled"] {
            assert_eq!(
                sites_of(&store, &format!("pkg/{stem}_client.py::go"), "w.run"),
                vec![("false".to_owned(), String::new())],
                "{tag}/{stem}"
            );
        }
        assert_eq!(
            sites_of(&store, "pkg/unrelated_client.py::go", "w.run"),
            vec![(
                "true".to_owned(),
                "pkg/unrelated.py::Worker::run".to_owned()
            )],
            "{tag}",
        );
    }
}

#[test]
fn explicit_relative_imports_can_resolve_when_the_package_is_the_index_root() {
    let source =
        "from .workers import Worker as Chosen\ndef go():\n    w = Chosen()\n    return w.run(3)\n";
    for (tag, initializer, resolves) in [
        (
            "indexed_package_root",
            Some("\"Package docs.\"\n# no setup\n"),
            true,
        ),
        ("root_with_no_package", None, false),
        (
            "root_with_package_setup",
            Some("from . import workers\nworkers.Worker = replacement\n"),
            false,
        ),
    ] {
        let mut files = vec![
            ("workers.py", WORKERS),
            ("other.py", WORKERS),
            ("client.py", source),
        ];
        if let Some(initializer) = initializer {
            files.push(("__init__.py", initializer));
        }
        let (store, _res, _root) = index_and_resolve(tag, &files);
        let expected = if resolves {
            vec![("true".to_owned(), "workers.py::Worker::run".to_owned())]
        } else {
            vec![("false".to_owned(), String::new())]
        };
        assert_eq!(
            sites_of(&store, "client.py::go", "w.run"),
            expected,
            "{tag}"
        );
        if resolves {
            store
                .execute_query("ALTER TABLE File DROP python_initializer")
                .unwrap();
            resolver::resolve_graph(&store).unwrap();
            assert_eq!(
                sites_of(&store, "client.py::go", "w.run"),
                vec![("false".to_owned(), String::new())],
                "graphs without the versioned fact cannot prove an initializer",
            );
        }
    }
}

#[test]
fn explicit_relative_imports_require_inert_indexed_package_ancestors() {
    let source = "from .workers import Worker\ndef go():\n    w = Worker()\n    return w.run(3)\n";
    for (tag, ancestor, resolves) in [
        ("inert_ancestor", Some("# outer package\n"), true),
        ("namespace_ancestor", None, false),
        (
            "executing_ancestor",
            Some("from .sub import workers\nworkers.Worker = replacement\n"),
            false,
        ),
    ] {
        let mut files = vec![
            ("unrelated/__init__.py", "setup()\n"),
            ("pkg/sub/__init__.py", "\"Subpackage docs.\"\n"),
            ("pkg/sub/workers.py", WORKERS),
            ("pkg/sub/client.py", source),
        ];
        if let Some(ancestor) = ancestor {
            files.push(("pkg/__init__.py", ancestor));
        }
        let (store, _res, _root) = index_and_resolve(tag, &files);
        let expected = if resolves {
            vec![(
                "true".to_owned(),
                "pkg/sub/workers.py::Worker::run".to_owned(),
            )]
        } else {
            vec![("false".to_owned(), String::new())]
        };
        assert_eq!(
            sites_of(&store, "pkg/sub/client.py::go", "w.run"),
            expected,
            "{tag}"
        );
    }
}

#[test]
fn a_package_initializer_that_rebinds_its_submodule_declines_the_edge() {
    let (store, _res, _root) = index_and_resolve(
        "package_initializer_rebind",
        &[
            ("pkg/__init__.py", concat!(
                "from . import workers\n",
                "class Replacement:\n    def run(self, n):\n        return n+1\n",
                "workers.Worker = Replacement\n"
            )),
            ("pkg/workers.py", WORKERS),
            ("pkg/client.py", "from .workers import Worker as Chosen\ndef go():\n    w = Chosen()\n    return w.run(3)\n"),
        ],
    );
    assert_eq!(
        sites_of(&store, "pkg/client.py::go", "w.run"),
        vec![("false".to_owned(), String::new())]
    );
}

#[test]
fn a_package_context_override_declines_without_changing_the_nominal_control() {
    let caller =
        "from .workers import Worker as Chosen\ndef go():\n    w = Chosen()\n    return w.run(3)\n";
    let override_source = format!("__package__ = 'otherpkg'\n{caller}");
    let (store, _res, _root) = index_and_resolve(
        "caller_context_override",
        &[
            ("pkg/__init__.py", ""),
            ("pkg/workers.py", WORKERS),
            ("pkg/override.py", &override_source),
            ("pkg/control.py", caller),
            ("otherpkg/__init__.py", ""),
            ("otherpkg/workers.py", WORKERS),
        ],
    );
    let unresolved = vec![("false".to_owned(), String::new())];
    assert_eq!(sites_of(&store, "pkg/override.py::go", "w.run"), unresolved);
    let declined = store
        .execute_query(concat!(
            "MATCH (c:CallSite) ",
            "WHERE starts_with(c.id, 'pkg/override.py::go::call@') AND c.callee_name = 'w.run' ",
            "RETURN c.receiver_hint_via, c.receiver_hint"
        ))
        .unwrap()
        .rows;
    assert_eq!(
        declined,
        vec![vec!["py-direct-import".to_owned(), String::new()]]
    );
    assert_eq!(
        sites_of(&store, "pkg/control.py::go", "w.run"),
        vec![("true".to_owned(), "pkg/workers.py::Worker::run".to_owned())]
    );

    // A previous graph can carry a hint written without the context guard.
    // It may be read, but this older evidence cannot be used to bind a site.
    store
        .execute_query(concat!(
            "MATCH (c:CallSite) ",
            "WHERE starts_with(c.id, 'pkg/control.py::go::call@') AND c.callee_name = 'w.run' ",
            "SET c.receiver_hint = 'v2::.workers::Worker'"
        ))
        .unwrap();
    resolver::resolve_graph(&store).unwrap();
    assert_eq!(sites_of(&store, "pkg/control.py::go", "w.run"), unresolved);
}
