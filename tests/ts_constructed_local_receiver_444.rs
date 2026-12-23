// ts_constructed_local_receiver_444 — issue #444 (first slice): in TypeScript and
// JavaScript, `const w = new Worker(); w.run()` left `w.run` unresolved, because the
// local-receiver typing (`CallSite.receiver_hint`) was produced for Rust and C++ only.
// Real indexer + resolver, no LSP.
//
// Every fixture has two classes that own `run`, so an edge into one of them can only
// come from the receiver's type, never from a name-only match.

use crate::common;
use ai_architect_mcp::graph_store::GraphStore;
use ai_architect_mcp::indexer;
use ai_architect_mcp::resolver;
use common::TempDirExt;
use std::fs;

/// Writes `files` under a fresh tempdir's `src/`, indexes and resolves it.
fn index_and_resolve(
    tag: &str,
    files: &[(&str, &str)],
) -> (GraphStore, resolver::ResolutionResult, common::TestTempDir) {
    let root = tempfile::Builder::new()
        .prefix(&format!("ts_ctor_receiver_{tag}_"))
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

/// The targets of every `Calls_Function_Method` edge out of the function `caller_qn`.
fn method_calls_from(store: &GraphStore, caller_qn: &str) -> Vec<String> {
    let mut targets: Vec<String> = store
        .execute_query(&format!(
            "MATCH (a:Function)-[:Calls_Function_Method]->(b:Method) \
             WHERE a.qualified_name = '{caller_qn}' RETURN b.qualified_name"
        ))
        .expect("query Calls_Function_Method")
        .rows
        .into_iter()
        .map(|row| row[0].clone())
        .collect();
    targets.sort();
    targets
}

const TS: &str = "export class Worker {\n\
    \x20\x20run(): number { return 1; }\n\
    }\n\
    export class Other {\n\
    \x20\x20run(): number { return 2; }\n\
    }\n\
    export function useConst(): number {\n\
    \x20\x20const w = new Worker();\n\
    \x20\x20return w.run();\n\
    }\n\
    export function useLet(): number {\n\
    \x20\x20let o = new Other();\n\
    \x20\x20return o.run();\n\
    }\n\
    export function rebound(): number {\n\
    \x20\x20let w = new Worker();\n\
    \x20\x20w = new Other();\n\
    \x20\x20return w.run();\n\
    }\n\
    export function shadowed(): number {\n\
    \x20\x20const w = new Worker();\n\
    \x20\x20{\n\
    \x20\x20\x20\x20const w = new Other();\n\
    \x20\x20\x20\x20return w.run();\n\
    \x20\x20}\n\
    }\n\
    export function unknownType(): number {\n\
    \x20\x20const w = make();\n\
    \x20\x20return w.run();\n\
    }\n";

#[test]
fn readonly_field_chain_resolves_only_the_exact_constructed_class() {
    let source = "
        class Base { greet() { return 1; } }
        class Other { greet() { return 2; } }
        class Worker { readonly base = new Base(); }
        export function go() { const w = new Worker(); return w.base.greet(); }
    ";
    for (tag, body, expected) in [
        (
            "direct",
            source.to_owned(),
            vec!["fields.ts::Base::greet".to_owned()],
        ),
        (
            "mutable",
            source.replace("readonly base", "base"),
            Vec::new(),
        ),
        (
            "reassigned",
            source.replace(
                "return w.base",
                "(w as any).base = new Other(); return w.base",
            ),
            Vec::new(),
        ),
        (
            "aliased",
            source.replace(
                "return w.base",
                "const alias = w.base; alias.greet = () => 3; return w.base",
            ),
            Vec::new(),
        ),
        (
            "override",
            source.replace(
                "readonly base = new Base();",
                "readonly base = new Base(); constructor() { this.base = new Other(); }",
            ),
            Vec::new(),
        ),
    ] {
        let (store, _, _) = index_and_resolve(tag, &[("fields.ts", &body)]);
        assert_eq!(
            method_calls_from(&store, "fields.ts::go"),
            expected,
            "{tag}"
        );
    }
}

#[test]
fn typescript_const_and_let_from_new_bind_to_the_constructed_class() {
    let (store, _res, _root) = index_and_resolve("ts", &[("workers.ts", TS)]);
    assert_eq!(
        method_calls_from(&store, "workers.ts::useConst"),
        vec!["workers.ts::Worker::run".to_string()]
    );
    assert_eq!(
        method_calls_from(&store, "workers.ts::useLet"),
        vec!["workers.ts::Other::run".to_string()]
    );
}

#[test]
fn typescript_receiver_the_function_does_not_prove_stays_unresolved() {
    let (store, _res, _root) = index_and_resolve("ts_neg", &[("workers.ts", TS)]);
    // Reassigned, shadowed in an inner block, or initialised by a call: the
    // receiver's type is not one `new` the function states, so no edge.
    for caller in ["rebound", "shadowed", "unknownType"] {
        assert_eq!(
            method_calls_from(&store, &format!("workers.ts::{caller}")),
            Vec::<String>::new(),
            "{caller} must not bind"
        );
    }
}

const JS: &str = "export class Worker {\n\
    \x20\x20run() { return 1; }\n\
    }\n\
    export class Other {\n\
    \x20\x20run() { return 2; }\n\
    }\n\
    export function useConst() {\n\
    \x20\x20const w = new Worker();\n\
    \x20\x20return w.run();\n\
    }\n";

#[test]
fn javascript_const_from_new_binds_to_the_constructed_class() {
    let (store, _res, _root) = index_and_resolve("js", &[("workers.js", JS)]);
    assert_eq!(
        method_calls_from(&store, "workers.js::useConst"),
        vec!["workers.js::Worker::run".to_string()]
    );
}

const MUTATED_MEMBER: &str = r#"
class Worker { run() { return 1; } }
function replacement() { return 17; }
function overwritten() {
    const w = new Worker();
    w.run = replacement;
    return w.run();
}
function computed(key) {
    const w = new Worker();
    w[key] = replacement;
    return w.run();
}
function wrapped() {
    const w = new Worker();
    (w).run = replacement;
    return w.run();
}
function escaped() {
    const w = new Worker();
    w.r\u0075n = replacement;
    return w.run();
}
function commentedWrapper() {
    const w = new Worker();
    (/* ordinary comment */ w).run = replacement;
    return w.run();
}
function escapedReceiver() {
    const w = new Worker();
    \u0077.run = replacement;
    return w.run();
}
function unrelatedWrapped() {
    const w = new Worker();
    (w).other = replacement;
    return w.run();
}
function unrelated() {
    const w = new Worker();
    w.other = replacement;
    return w.run();
}
function read() {
    const w = new Worker();
    const before = w.run;
    return w.run();
}
"#;

#[test]
fn written_member_is_not_bound_to_its_original_class_method() {
    for extension in ["ts", "js"] {
        let file = format!("worker.{extension}");
        let (store, _res, _root) = index_and_resolve(extension, &[(&file, MUTATED_MEMBER)]);
        let observed: Vec<_> = [
            "overwritten",
            "computed",
            "wrapped",
            "escaped",
            "commentedWrapper",
            "escapedReceiver",
            "unrelatedWrapped",
            "unrelated",
            "read",
        ]
        .map(|caller| method_calls_from(&store, &format!("{file}::{caller}")))
        .into_iter()
        .collect();
        let target = format!("{file}::Worker::run");
        assert_eq!(
            observed,
            vec![
                vec![],
                vec![],
                vec![],
                vec![],
                vec![],
                vec![],
                vec![target.clone()],
                vec![target.clone()],
                vec![target]
            ],
            "{extension}: only unaffected members bind; even a unique name is no proof"
        );
    }
}

#[test]
fn exact_named_sibling_import_binds_the_original_export() {
    let source = "import { Worker as Chosen } from './worker'; export function go() { const w = new Chosen(); return w.run(); }";
    let target = "export class Worker { run() { return 1; } }";
    let homonym = "export class Worker { run() { return 2; } }";
    let fixtures = [
        ("a/client.ts", source),
        ("a/worker.ts", target),
        ("b/worker.ts", homonym),
    ];
    let (store, _res, _root) = index_and_resolve("ts_import_binding", &fixtures);
    assert_eq!(
        method_calls_from(&store, "a/client.ts::go"),
        vec!["a/worker.ts::Worker::run"]
    );
}

#[test]
fn imported_typescript_receiver_declines_unproven_origins() {
    let source = "import { Worker as Chosen } from './worker'; export function go() { const w = new Chosen(); return w.run(); }";
    let target = "export class Worker { run() { return 1; } }";
    let nonexported = "class Worker { run() { return 1; } }";
    let homonym = "export class Worker { run() { return 2; } }";
    let cases = [
        ("unexported", source.to_owned(), nonexported, None),
        (
            "shadowed",
            source.replace("go()", "go(Chosen: typeof Worker)"),
            target,
            None,
        ),
        (
            "type_only",
            source.replace("import {", "import type {"),
            target,
            None,
        ),
        (
            "collision",
            source.to_owned(),
            target,
            Some(("a/worker.d.ts", homonym)),
        ),
        (
            "native_alternative",
            source.to_owned(),
            target,
            Some(("a/worker.node", "opaque fixture; do not load")),
        ),
        (
            "custom",
            source.to_owned(),
            target,
            Some(("tsconfig.json", "{}")),
        ),
    ];
    for (tag, client, provider, extra) in cases {
        let mut files = vec![
            ("a/client.ts", client.as_str()),
            ("a/worker.ts", provider),
            ("b/worker.ts", homonym),
        ];
        files.extend(extra);
        let (store, _res, _root) = index_and_resolve(tag, &files);
        assert!(
            method_calls_from(&store, "a/client.ts::go").is_empty(),
            "{tag}"
        );
    }
}

#[test]
fn sibling_import_retracts_on_target_change_and_recovers() {
    use ai_architect_mcp::indexer::{coverage, manifest, IndexOptions};

    let root = tempfile::tempdir().unwrap().keep_managed();
    let source = root.join("source");
    let graph = root.join("graph");
    fs::create_dir(&source).unwrap();
    let client = "import { Worker } from './worker'; export function go() { const w = new Worker(); return w.run(); }";
    let target = "export class Worker { run() { return 1; } }";
    let provider = source.join("worker.ts");
    fs::write(source.join("client.ts"), client).unwrap();
    fs::write(source.join("homonym.ts"), target).unwrap();
    fs::write(&provider, target).unwrap();
    let options = IndexOptions::default();
    let indexed = indexer::index_codebase_with_language(&source, &graph, &options).unwrap();
    coverage::save(&coverage::coverage_path(&root), &indexed.coverage).unwrap();
    let manifest = manifest::manifest_path(&root);
    indexer::write_full_manifest(&source, &manifest, &options).unwrap();
    let observed = || {
        let store = GraphStore::open_or_create(&graph).unwrap();
        resolver::resolve_graph(&store).unwrap();
        method_calls_from(&store, "client.ts::go")
    };
    let refresh = || {
        let prior = manifest::load(&manifest).unwrap();
        indexer::index_incremental(&source, &graph, &manifest, &options, &prior).unwrap();
    };
    let expected = vec!["worker.ts::Worker::run".to_owned()];
    assert_eq!(observed(), expected);
    fs::write(&provider, target.replace("export ", "")).unwrap();
    refresh();
    assert!(observed().is_empty());
    fs::write(&provider, target).unwrap();
    refresh();
    assert_eq!(observed(), expected);

    let unrelated = source.join("unrelated");
    fs::create_dir_all(unrelated.join(".git")).unwrap();
    fs::write(unrelated.join("index.ts"), target).unwrap();
    refresh();
    assert_eq!(observed(), expected);

    // A nested repository hides its alternative index before any reparse.
    let shadowing = source.join("worker");
    fs::create_dir_all(shadowing.join(".git")).unwrap();
    fs::write(shadowing.join("index.ts"), target).unwrap();
    refresh();
    assert!(observed().is_empty());
    fs::remove_dir_all(shadowing).unwrap();
    refresh();
    assert_eq!(observed(), expected);

    #[cfg(unix)]
    {
        // The walk records the name but never reads a symlink target.
        let alternate = source.join("worker.tsx");
        std::os::unix::fs::symlink(&provider, &alternate).unwrap();
        refresh();
        assert!(observed().is_empty());
        fs::remove_file(alternate).unwrap();
        refresh();
        assert_eq!(observed(), expected);
    }
}
