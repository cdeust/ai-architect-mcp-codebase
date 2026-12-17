// py_constructed_local_receiver_444 — issue #444: in Python, `w = Worker()`
// then `w.run(3)` left `w.run` unresolved as soon as two classes own `run`,
// because the local-receiver typing (`CallSite.receiver_hint`) was produced for
// Rust, C++ and TypeScript/JavaScript only. Real indexer + resolver, no LSP.
//
// Every fixture has two classes that own `run`, so an edge into one of them
// can only come from the receiver's type, never from a name-only match.

use ai_architect_mcp::graph_store::GraphStore;
use ai_architect_mcp::indexer;
use ai_architect_mcp::resolver;
use std::fs;
mod common;
use common::TempDirExt;

/// Writes `files` under a fresh tempdir's `src/`, indexes and resolves it.
fn index_and_resolve(
    tag: &str,
    files: &[(&str, &str)],
) -> (GraphStore, resolver::ResolutionResult, common::TestTempDir) {
    let root = tempfile::Builder::new()
        .prefix(&format!("py_ctor_receiver_{tag}_"))
        .tempdir()
        .expect("create temp dir")
        .keep_managed();
    let src = root.join("src");
    for (rel, body) in files {
        let p = src.join(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).expect("create fixture dir");
        }
        fs::write(&p, body).expect("write fixture file");
    }
    let graph_dir = root.join("graph");
    indexer::index_codebase(&src, &graph_dir).expect("index_codebase");
    let store = GraphStore::open_or_create(&graph_dir).expect("open graph");
    let res = resolver::resolve_graph(&store).expect("resolve_graph");
    (store, res, root)
}

/// (target, resolution method) of every call edge into a Method out of the
/// function or method `caller_qn`, sorted.
fn method_calls_from(store: &GraphStore, caller_qn: &str) -> Vec<(String, String)> {
    let mut edges = Vec::new();
    for label in ["Function", "Method"] {
        let rows = store
            .execute_query(&format!(
                "MATCH (a:{label})-[r:Calls_{label}_Method]->(b:Method) \
                 WHERE a.qualified_name = '{caller_qn}' \
                 RETURN b.qualified_name, r.resolution_method"
            ))
            .expect("query call edges")
            .rows;
        edges.extend(rows.into_iter().map(|r| (r[0].clone(), r[1].clone())));
    }
    edges.sort();
    edges
}

/// The per-site state of the calls spelled `callee` made by `caller_qn`:
/// (is_resolved, target of the per-site row or empty), sorted.
fn sites_of(store: &GraphStore, caller_qn: &str, callee: &str) -> Vec<(String, String)> {
    let site = format!(
        "(c:CallSite) WHERE starts_with(c.id, '{caller_qn}::call@') \
         AND c.callee_name = '{callee}'"
    );
    let column = |cypher: String| -> Vec<Vec<String>> {
        store.execute_query(&cypher).expect("query call sites").rows
    };
    let targets = column(format!(
        "MATCH (m:Method)<-[:Calls_CallSite_Method]-{site} RETURN c.id, m.qualified_name"
    ));
    let mut sites: Vec<(String, String)> =
        column(format!("MATCH {site} RETURN c.id, c.is_resolved"))
            .into_iter()
            .map(|flag| {
                let target = targets.iter().find(|t| t[0] == flag[0]);
                (
                    flag[1].to_lowercase(),
                    target.map_or(String::new(), |t| t[1].clone()),
                )
            })
            .collect();
    sites.sort();
    sites
}

fn bound(target: &str) -> Vec<(String, String)> {
    vec![(target.to_string(), "receiver-local-binding".to_string())]
}

const WORKERS: &str = "\
class Worker:
    def run(self, n):
        return n


class Other:
    def run(self, n):
        return -n


def use_worker():
    w = Worker()
    return w.run(3)


def use_other():
    o = Other()
    return o.run(3)


class Pool:
    def drain(self):
        w = Worker()
        return w.run(1)


def rebound():
    w = Worker()
    w = Other()
    return w.run(3)


def from_a_call():
    w = make()
    return w.run(3)


def parameter(w):
    return w.run(3)
";

#[test]
fn a_local_built_from_a_class_of_the_file_binds_to_that_class() {
    let (store, _res, _root) = index_and_resolve("bind", &[("workers.py", WORKERS)]);
    assert_eq!(
        method_calls_from(&store, "workers.py::use_worker"),
        bound("workers.py::Worker::run")
    );
    assert_eq!(
        method_calls_from(&store, "workers.py::use_other"),
        bound("workers.py::Other::run")
    );
    // A method is a caller like a function.
    assert_eq!(
        method_calls_from(&store, "workers.py::Pool::drain"),
        bound("workers.py::Worker::run")
    );
    assert_eq!(
        sites_of(&store, "workers.py::use_worker", "w.run"),
        [("true".to_string(), "workers.py::Worker::run".to_string())]
    );
}

#[test]
fn a_receiver_the_function_does_not_prove_stays_unresolved() {
    let (store, _res, _root) = index_and_resolve("neg", &[("workers.py", WORKERS)]);
    // Rebound, initialised by a call that is not a class of the file, or a
    // parameter: with two classes owning `run`, no edge and an open site.
    for caller in ["rebound", "from_a_call", "parameter"] {
        let caller_qn = format!("workers.py::{caller}");
        assert_eq!(
            method_calls_from(&store, &caller_qn),
            Vec::<(String, String)>::new(),
            "{caller} must not bind"
        );
        assert_eq!(
            sites_of(&store, &caller_qn, "w.run"),
            [("false".to_string(), String::new())],
            "{caller} stays open"
        );
    }
}

#[test]
fn an_ambiguous_class_stays_unresolved() {
    // Two classes named `Worker` in the file (the second rebinds the name),
    // each with `run`: the constructor does not name one class, so no hint,
    // and the by-name path sees three `run` and declines.
    let twice = "\
class Worker:
    def run(self, n):
        return n


class Worker:
    def run(self, n):
        return n + 1


class Other:
    def run(self, n):
        return -n


def use_worker():
    w = Worker()
    return w.run(3)
";
    let (store, _res, _root) = index_and_resolve("twice", &[("workers.py", twice)]);
    assert_eq!(
        method_calls_from(&store, "workers.py::use_worker"),
        Vec::<(String, String)>::new()
    );
}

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
fn a_method_the_class_inherits_binds_to_the_base_that_defines_it() {
    // `Child` does not define `run`; its one base of the file does. A second
    // class owning `run` makes a name-only match impossible, so the edge can
    // only come from the inherited lookup.
    let inherited = "\
class Base:
    def run(self, n):
        return n


class Child(Base):
    pass


class Other:
    def run(self, n):
        return -n


def go():
    c = Child()
    return c.run(3)
";
    let (store, _res, _root) = index_and_resolve("inherited", &[("shapes.py", inherited)]);
    assert_eq!(
        method_calls_from(&store, "shapes.py::go"),
        bound("shapes.py::Base::run")
    );
    assert_eq!(
        sites_of(&store, "shapes.py::go", "c.run"),
        [("true".to_string(), "shapes.py::Base::run".to_string())]
    );
}

#[test]
fn a_method_two_ancestors_define_stays_unresolved() {
    // `Child(Left, Right)` with both bases defining `run`: the MRO order would
    // decide, which the parser does not compute, so no hint and no edge.
    let two = "\
class Left:
    def run(self, n):
        return n


class Right:
    def run(self, n):
        return -n


class Child(Left, Right):
    pass


def go():
    c = Child()
    return c.run(3)
";
    let (store, _res, _root) = index_and_resolve("two_bases", &[("shapes.py", two)]);
    assert_eq!(
        method_calls_from(&store, "shapes.py::go"),
        Vec::<(String, String)>::new()
    );
}

#[test]
fn a_local_name_is_not_a_method_of_the_enclosing_class() {
    // A name-only lookup cannot distinguish Base from Other.
    let inherited = "\
class Base:
    def run(self, n):
        return n


class Child(Base):
    def helper(self):
        run = 3
        return run


class Other:
    def run(self, n):
        return -n


def go():
    c = Child()
    return c.run(3)
";
    let (store, _res, _root) = index_and_resolve("local", &[("shapes.py", inherited)]);
    assert_eq!(
        method_calls_from(&store, "shapes.py::go"),
        bound("shapes.py::Base::run")
    );
    assert_eq!(
        sites_of(&store, "shapes.py::go", "c.run"),
        [("true".to_string(), "shapes.py::Base::run".to_string())]
    );
}

#[test]
fn a_conditional_override_is_not_a_proven_method_owner() {
    // At runtime the call reaches Base.run. Without evaluating the guard,
    // neither the override nor the base is a proven target for this gate.
    let source = "\
class Base:
    def run(self, n):
        return n


class Child(Base):
    if False:
        def run(self, n):
            return -n

    def helper(self):
        run = 3
        return run


def go():
    c = Child()
    return c.run(3)
";
    let (store, _res, _root) = index_and_resolve("conditional", &[("shapes.py", source)]);
    let hints = store
        .execute_query(
            "MATCH (s:CallSite) WHERE s.callee_name = 'c.run' \
             RETURN s.receiver_hint, s.receiver_hint_via",
        )
        .expect("read persisted hint");
    assert_eq!(hints.rows, vec![vec![String::new(), String::new()]]);
    assert!(method_calls_from(&store, "shapes.py::go").is_empty());
    assert_eq!(
        sites_of(&store, "shapes.py::go", "c.run"),
        [("false".to_string(), String::new())]
    );
}

fn assert_header_binding_does_not_resolve_old_method(tag: &str, declaration: &str) {
    // A second class with run prevents the name-only fallback from masking
    // the hint when a class body overwrites the original Worker.run.
    let source = format!(
        "\
class Worker:
    def run(self, n):
        return n

{declaration}

class Other:
    def run(self, n):
        return -n


def go():
    w = Worker()
    return w.run(3)
"
    );
    let (store, _res, _root) = index_and_resolve(tag, &[("shapes.py", &source)]);
    let hints = store
        .execute_query(
            "MATCH (s:CallSite) WHERE s.callee_name = 'w.run' \
             RETURN s.receiver_hint, s.receiver_hint_via",
        )
        .expect("read persisted hint");
    let edges = method_calls_from(&store, "shapes.py::go");
    let sites = sites_of(&store, "shapes.py::go", "w.run");
    eprintln!(
        "persisted={:?}; edges={edges:?}; sites={sites:?}",
        hints.rows
    );
    assert_eq!(hints.rows, vec![vec![String::new(), String::new()]]);
    assert!(edges.is_empty());
    assert_eq!(sites, [("false".to_string(), String::new())]);
}

#[test]
fn a_default_value_that_rebinds_a_class_method_must_not_bind_the_old_method() {
    // A method's default value is evaluated in the enclosing class.
    assert_header_binding_does_not_resolve_old_method(
        "default_walrus",
        "    def g(self, a=(run := 1)):\n        return a\n",
    );
}

#[test]
fn an_eager_return_annotation_can_rebind_a_class_method() {
    // Python 3.13: an eager return annotation can write to the class
    // namespace. Python 3.14 rejects assignment expressions in annotations.
    assert_header_binding_does_not_resolve_old_method(
        "annotation_walrus",
        "    def g(self) -> (run := 1):\n        pass\n",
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
