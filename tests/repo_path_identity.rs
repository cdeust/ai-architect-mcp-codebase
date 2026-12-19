use ai_architect_mcp::{graph_store::GraphStore, indexer};
use std::fs;
use std::path::Path;

fn graph_rows(graph: &Path) -> Vec<Vec<Vec<String>>> {
    let store = GraphStore::open_or_create(graph).unwrap();
    [
        "MATCH (f:File) RETURN f.id ORDER BY f.id",
        "MATCH (d:Directory) RETURN d.id ORDER BY d.id",
        "MATCH (d:Directory)-[:Contains_Dir_Dir]->(e:Directory) RETURN d.id,e.id ORDER BY d.id,e.id",
        "MATCH (d:Directory)-[:Contains_Dir_File]->(f:File) RETURN d.id,f.id ORDER BY d.id,f.id",
        "MATCH (m:Method) RETURN m.id ORDER BY m.id",
        "MATCH (c:CallSite) RETURN c.id ORDER BY c.id",
    ].iter().map(|q|store.execute_query(q).unwrap().rows).collect()
}

#[test]
fn nested_java_cold_and_warm_ids_match_and_unproved_legacy_requires_rebuild() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("source");
    let nested = source.join("src").join("main");
    let java = nested.join("App.java");
    let graph = tmp.path().join("graph");
    let oracle = tmp.path().join("oracle");
    let manifest = tmp.path().join("manifest.json");
    let options = indexer::IndexOptions::default();
    write_baseline(&source, &nested);
    let prior = check_cold(&source, &graph, &manifest, &options);
    let warm = check_warm(&source, &java, &graph, &oracle, &manifest, &options, &prior);
    make_legacy_graph(&graph);
    check_legacy(&source, &java, &graph, &manifest, &options, &warm);
}

fn write_baseline(source: &Path, nested: &Path) {
    fs::create_dir_all(nested).unwrap();
    for i in 0..7 {
        fs::write(
            source.join(format!("Keep{i}.java")),
            format!("class Keep{i} {{}}"),
        )
        .unwrap();
    }
    fs::write(
        nested.join("App.java"),
        "class App { void oldName() { say(); } void say() {} }",
    )
    .unwrap();
}

fn check_cold(
    source: &Path,
    graph: &Path,
    manifest: &Path,
    options: &indexer::IndexOptions,
) -> indexer::manifest::FileManifest {
    indexer::index_codebase_with_language(source, graph, options).unwrap();
    indexer::write_full_manifest(source, manifest, options).unwrap();
    let prior = indexer::manifest::load(manifest).unwrap();
    assert_eq!(prior.files.len(), 8);
    assert!(prior.files.contains_key("src/main/App.java"));
    let cold = graph_rows(graph);
    assert_eq!(cold[0].len(), 8);
    assert_eq!(cold[0].last().unwrap(), &["src/main/App.java"]);
    assert_eq!(cold[1], [["src"], ["src/main"]]);
    assert_eq!(cold[2], [["src", "src/main"]]);
    assert_eq!(cold[3], [["src/main", "src/main/App.java"]]);
    assert!(cold[4].iter().any(|row| row[0].contains("oldName")));
    assert_eq!(cold[5].len(), 1);
    prior
}

fn check_warm(
    source: &Path,
    java: &Path,
    graph: &Path,
    oracle: &Path,
    manifest: &Path,
    options: &indexer::IndexOptions,
    prior: &indexer::manifest::FileManifest,
) -> Vec<Vec<Vec<String>>> {
    fs::write(
        java,
        "class App { void updatedName() { say(); } void say() {} }",
    )
    .unwrap();
    let out = indexer::index_incremental(source, graph, manifest, options, prior).unwrap();
    assert_eq!(out.changed, 1);
    assert_eq!(out.files_reparsed, 1);
    assert_eq!(out.unchanged, 7);
    indexer::index_codebase_with_language(source, oracle, options).unwrap();
    let warm = graph_rows(graph);
    assert_eq!(warm, graph_rows(oracle));
    assert!(warm[4].iter().all(|row| !row[0].contains("oldName")));
    assert!(warm[4].iter().any(|row| row[0].contains("updatedName")));
    let unchanged = indexer::index_incremental(
        source,
        graph,
        manifest,
        options,
        &indexer::manifest::load(manifest).unwrap(),
    )
    .unwrap();
    assert_eq!(unchanged.files_reparsed, 0);
    assert_eq!(warm, graph_rows(graph));
    warm
}

fn make_legacy_graph(graph: &Path) {
    let store = GraphStore::open_or_create(graph).unwrap();
    assert_eq!(
        store
            .execute_query("MATCH (m:GraphMarker {id: 'repo_path_form'}) RETURN m.value")
            .unwrap()
            .rows,
        [["2"]]
    );
    store
        .execute_query("MATCH (m:GraphMarker {id: 'repo_path_form'}) DELETE m")
        .unwrap();
    let old_method = ai_architect_mcp::graph_store::cypher_str(r"src\main\App.java::App::legacy#0");
    let old_site = ai_architect_mcp::graph_store::cypher_str(
        r"src\main\App.java::App::legacy::call@1:12#31-37",
    );
    store
        .execute_query(&format!("CREATE (:Method {{id: {old_method}}})"))
        .unwrap();
    store
        .execute_query(&format!("CREATE (:CallSite {{id: {old_site}}})"))
        .unwrap();
}

fn check_legacy(
    source: &Path,
    java: &Path,
    graph: &Path,
    manifest: &Path,
    options: &indexer::IndexOptions,
    warm: &[Vec<Vec<String>>],
) {
    let incompatible = graph_rows(graph);
    assert_eq!(
        incompatible[0], warm[0],
        "the File table alone looks canonical"
    );
    assert_eq!(
        incompatible[1], warm[1],
        "the Directory table alone looks canonical"
    );
    assert_eq!(incompatible[4].len(), warm[4].len() + 1);
    assert_eq!(incompatible[5].len(), warm[5].len() + 1);
    let baseline = fs::read(manifest).unwrap();
    fs::write(
        java,
        "class App { void nextName() { say(); } void say() {} }",
    )
    .unwrap();
    for shape in [None, Some("1")] {
        set_legacy_path_form(graph, shape);
        let error = indexer::index_incremental(
            source,
            graph,
            manifest,
            options,
            &indexer::manifest::load(manifest).unwrap(),
        )
        .err()
        .expect("unproved legacy identity must be refused");
        assert!(
            error.contains("canonical repo-relative path identities"),
            "form {shape:?}: {error}"
        );
        assert_eq!(baseline, fs::read(manifest).unwrap());
        assert_eq!(incompatible, graph_rows(graph));
    }
}

fn set_legacy_path_form(graph: &Path, shape: Option<&str>) {
    if let Some(value) = shape {
        let store = GraphStore::open_or_create(graph).unwrap();
        store
            .execute_query(&format!(
                "MERGE (m:GraphMarker {{id: 'repo_path_form'}}) SET m.value = '{value}'"
            ))
            .unwrap();
    }
}
