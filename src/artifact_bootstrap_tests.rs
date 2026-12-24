//! Issue #55 staleness contract at the handler seam (`attempt_bootstrap`):
//!   (b) stale artifact, default policy → REFUSE + reindex, with an
//!       assertable `bootstrap_skipped` note carrying commits_behind;
//!   (c) stale artifact + accept_stale → import anyway, response carries a
//!       `stale_artifact` {artifact_sha, head_sha, commits_behind} report.
//! Each uses a real git fixture, a real index, and a real export, so the
//! whole path (git sha compare → rev-list count → JSON shaping) is covered.
use super::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const SRC: &str = "fn main() { helper(); }\nfn helper() -> i32 { 1 }\n";

fn git(repo: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Builds a git fixture repo, indexes it, exports the artifact, then makes
/// one further commit so the committed artifact is exactly 1 commit stale.
/// Returns (repo, fresh_output_dir, fresh_graph_dir).
fn stale_fixture() -> (tempfile::TempDir, PathBuf, PathBuf, PathBuf) {
    let tmp = tempfile::Builder::new()
        .prefix("artifact_stale_")
        .tempdir()
        .expect("tempdir");
    let repo = tmp.path().join("repo");
    fs::create_dir_all(repo.join("src")).expect("mk src");
    fs::write(repo.join("src/main.rs"), SRC).expect("write src");
    git(&repo, &["init", "-q"]);
    git(&repo, &["config", "user.email", "t@ap.dev"]);
    git(&repo, &["config", "user.name", "AP"]);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "--no-gpg-sign", "-m", "initial"]);

    let out1 = tmp.path().join("out1");
    let graph1 = out1.join("graph");
    fs::create_dir_all(&out1).expect("mk out1");
    // Index the repo ROOT (not repo/src): the bootstrap codebase must equal
    // the indexed root so File node ids line up with git-diff paths, exactly
    // as the real handler wires them (path == bootstrap codebase). The
    // manifest is bundled so the export mirrors a real `export_artifact=true`.
    let manifest_path = indexer::manifest::manifest_path(&out1);
    let result = indexer::index_codebase(&repo, &graph1).expect("index");
    indexer::write_full_manifest(&repo, &manifest_path, &indexer::IndexOptions::default())
        .expect("manifest");
    artifact::export_artifact(
        &graph1,
        &repo,
        result.node_count,
        result.edge_count,
        Some(&manifest_path),
        None,
    )
    .expect("export");

    // Move HEAD forward by one commit → artifact is now 1 commit stale.
    fs::write(repo.join("src/extra.rs"), "pub fn added() {}\n").expect("write extra");
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "--no-gpg-sign", "-m", "second"]);

    let fresh_out = tmp.path().join("fresh");
    let fresh_graph = fresh_out.join("graph");
    fs::create_dir_all(&fresh_out).expect("mk fresh");
    (tmp, repo, fresh_out, fresh_graph)
}

/// Convenience: `attempt_bootstrap` with the default (no language filter,
/// dependency scope None) wiring the two tests below share.
fn bootstrap(
    repo: &Path,
    fresh_out: &Path,
    fresh_graph: &Path,
    accept_stale: bool,
) -> BootstrapOutcome {
    let manifest_path = indexer::manifest::manifest_path(fresh_out);
    attempt_bootstrap(
        repo,
        fresh_out,
        fresh_graph,
        &manifest_path,
        accept_stale,
        &indexer::IndexOptions::default(),
    )
}

#[test]
fn stale_artifact_default_imports_and_fills() {
    // Evolved contract (issue #62 completes #55): the DEFAULT for a stale
    // artifact is bootstrap THEN incremental fill — no longer refuse.
    let (_tmp, repo, fresh_out, fresh_graph) = stale_fixture();

    let outcome = bootstrap(&repo, &fresh_out, &fresh_graph, false);
    match outcome {
        BootstrapOutcome::Imported(resp) => {
            assert_eq!(resp["source"], json!("artifact_bootstrap_fill"));
            assert_eq!(resp["graph_state"], json!("filled_to_working_tree"));
            assert_eq!(resp["fill_method"], json!("git_diff"));
            // Two, not one: the commit added `src/extra.rs`, and
            // `export_artifact` wrote a `.gitattributes` alongside the
            // artifact. That file used to be invisible because the walk
            // skipped every dot-prefixed name, which also hid `.github` and
            // `.claude`. It is a tracked project file and is now indexed.
            // source: ADR-9841.
            assert_eq!(
                resp["added"],
                json!(2),
                "the commit added src/extra.rs and the export added .gitattributes"
            );
            assert_eq!(resp["artifact_commits_behind"], json!(1));
        }
        other => panic!("expected Imported(resp), got {other:?}"),
    }
    assert!(
        fresh_graph.exists(),
        "the default fill path must materialise the imported+filled graph"
    );
    // The filled graph must now contain the added file's symbol.
    let store = graph_store::GraphStore::open_or_create(&fresh_graph).expect("open");
    let q = store
        .execute_query("MATCH (f:Function) WHERE f.name = 'added' RETURN f.name")
        .expect("query");
    assert!(
        !q.rows.is_empty(),
        "fill must have indexed src/extra.rs::added into the bootstrapped graph"
    );
}

#[test]
fn accept_stale_imports_as_is_and_reports_staleness() {
    // accept_stale is repurposed: import the stale snapshot AND SKIP the
    // fill, but always report the staleness (no silent staleness).
    let (_tmp, repo, fresh_out, fresh_graph) = stale_fixture();

    let outcome = bootstrap(&repo, &fresh_out, &fresh_graph, true);
    match outcome {
        BootstrapOutcome::Imported(resp) => {
            assert_eq!(resp["source"], json!("artifact_bootstrap"));
            assert_eq!(resp["graph_state"], json!("accepted_stale"));
            let stale = &resp["stale_artifact"];
            assert_eq!(
                stale["commits_behind"],
                json!(1),
                "accepted-stale response must carry the staleness report"
            );
            assert!(stale["artifact_sha"]
                .as_str()
                .is_some_and(|s| !s.is_empty()));
            assert!(stale["head_sha"].as_str().is_some_and(|s| !s.is_empty()));
        }
        other => panic!("expected Imported(resp), got {other:?}"),
    }
    assert!(
        fresh_graph.exists(),
        "accept_stale must materialise the imported graph"
    );
    // Skipping the fill means the added file is NOT yet in the graph.
    let store = graph_store::GraphStore::open_or_create(&fresh_graph).expect("open");
    let q = store
        .execute_query("MATCH (f:Function) WHERE f.name = 'added' RETURN f.name")
        .expect("query");
    assert!(
        q.rows.is_empty(),
        "accept_stale must NOT fill — the stale graph lacks the new commit's symbol"
    );
}

/// Indexes a one-commit repo, optionally rewrites the graph into the shape a
/// build from before #353 wrote (no `cfg_gate` column), and exports the artifact.
/// The archive format and `SCHEMA_VERSION` do not change with the column, so the
/// artifact of an older build imports cleanly; only the guard can refuse it.
fn exported_repo(old_shape: bool, spoil: Option<&str>) -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::Builder::new()
        .prefix("artifact_cfg_gate_")
        .tempdir()
        .expect("tempdir");
    let repo = tmp.path().join("repo");
    fs::create_dir_all(repo.join("src")).expect("mk src");
    fs::write(repo.join("src/main.rs"), SRC).expect("write src");
    git(&repo, &["init", "-q"]);
    git(&repo, &["config", "user.email", "t@ap.dev"]);
    git(&repo, &["config", "user.name", "AP"]);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "--no-gpg-sign", "-m", "initial"]);
    let out = tmp.path().join("out");
    let graph = out.join("graph");
    fs::create_dir_all(&out).expect("mk out");
    let manifest_path = indexer::manifest::manifest_path(&out);
    let result = indexer::index_codebase(&repo, &graph).expect("index");
    indexer::write_full_manifest(&repo, &manifest_path, &indexer::IndexOptions::default())
        .expect("manifest");
    if let Some(cypher) = spoil {
        let store = graph_store::GraphStore::open_or_create(&graph).expect("open");
        store.execute_query(cypher).expect("spoil the marker");
    }
    if old_shape {
        let store = graph_store::GraphStore::open_or_create(&graph).expect("open");
        for label in graph_store::CFG_GATE_LABELS {
            store
                .execute_query(&format!("ALTER TABLE {label} DROP cfg_gate"))
                .expect("drop cfg_gate");
        }
    }
    artifact::export_artifact(
        &graph,
        &repo,
        result.node_count,
        result.edge_count,
        Some(&manifest_path),
        None,
    )
    .expect("export");
    (tmp, repo)
}

#[test]
fn an_artifact_exported_before_the_gate_column_is_refused_on_import() {
    let (tmp, repo) = exported_repo(true, None);
    let fresh = tmp.path().join("fresh").join("graph");
    fs::create_dir_all(fresh.parent().unwrap()).expect("mk fresh");
    let refused = import_compatible_artifact(&repo, &fresh)
        .expect_err("an old-shape artifact must be refused");
    assert!(refused.contains("full reindex required"), "{refused}");
}

#[test]
fn an_exact_head_artifact_without_http_facts_requires_reindex() {
    let (tmp, repo) = exported_repo(false, Some("ALTER TABLE CallSite DROP http_contract_key"));
    let out = tmp.path().join("fresh-http");
    let graph = out.join("graph");
    fs::create_dir_all(&out).expect("mk fresh");
    assert_nothing_left(&bootstrap(&repo, &out, &graph, false), &out, &graph);
    indexer::index_codebase(&repo, &graph).expect("full reindex after old artifact");
    graph_store::GraphStore::open_or_create(&graph)
        .expect("open rebuilt graph")
        .require_http_contract_columns()
        .expect("HTTP facts are queryable after reindex");
}

#[test]
fn the_previous_source_fact_form_is_refused_at_head_and_when_stale() {
    let (tmp, repo) = exported_repo(
        false,
        Some("MATCH (m:GraphMarker {id: 'cfg_canonical_form'}) SET m.value = '3'"),
    );
    let out = tmp.path().join("previous-form");
    let graph = out.join("graph");
    fs::create_dir_all(&out).expect("mk output");
    assert_nothing_left(&bootstrap(&repo, &out, &graph, false), &out, &graph);
    fs::write(repo.join("src/extra.rs"), "pub fn added() {}\n").expect("write extra");
    // The graph artifact is not part of the source snapshot that produced it.
    git(&repo, &["add", "src/extra.rs"]);
    git(&repo, &["commit", "-q", "--no-gpg-sign", "-m", "second"]);
    assert_nothing_left(&bootstrap(&repo, &out, &graph, false), &out, &graph);
    assert_nothing_left(&bootstrap(&repo, &out, &graph, true), &out, &graph);
}

#[test]
fn an_artifact_without_typescript_module_facts_requires_reindex() {
    // An ordinary older graph: the archive, exact Git SHA and other graph
    // columns match, but the writer never recorded module initialization.
    let (tmp, repo) = exported_repo(false, Some("ALTER TABLE File DROP ts_module_imports"));
    let out = tmp.path().join("fresh-ts-modules");
    let graph = out.join("graph");
    fs::create_dir_all(&out).expect("mk output");
    assert_nothing_left(&bootstrap(&repo, &out, &graph, false), &out, &graph);

    // Check both stale paths use the same schema check before accepting or
    // refreshing the graph.
    fs::write(repo.join("src/extra.rs"), "pub fn added() {}\n").expect("write extra");
    git(&repo, &["add", "src/extra.rs"]);
    git(&repo, &["commit", "-q", "--no-gpg-sign", "-m", "second"]);
    assert_nothing_left(&bootstrap(&repo, &out, &graph, false), &out, &graph);
    assert_nothing_left(&bootstrap(&repo, &out, &graph, true), &out, &graph);

    indexer::index_codebase(&repo, &graph).expect("full index with TypeScript module facts");
    graph_store::GraphStore::open_or_create(&graph)
        .expect("open rebuilt graph")
        .require_ts_import_columns()
        .expect("module initialization metadata is available");
}

#[test]
fn an_artifact_exported_with_the_gate_column_is_accepted_on_import() {
    let (tmp, repo) = exported_repo(false, None);
    let fresh = tmp.path().join("fresh").join("graph");
    fs::create_dir_all(fresh.parent().unwrap()).expect("mk fresh");
    import_compatible_artifact(&repo, &fresh).expect("a current artifact imports");
}

#[test]
fn bootstrap_requires_current_repo_path_form_independently_of_other_facts() {
    for (form, change) in [
        (
            None,
            Some("MATCH (m:GraphMarker {id: 'repo_path_form'}) DELETE m"),
        ),
        (
            Some("1"),
            Some("MATCH (m:GraphMarker {id: 'repo_path_form'}) SET m.value = '1'"),
        ),
        (Some("2"), None),
    ] {
        let (tmp, repo) = exported_repo(false, change);
        let out = tmp.path().join("path-form-import");
        let graph = out.join("graph");
        fs::create_dir_all(&out).unwrap();

        if form == Some("2") {
            let BootstrapOutcome::Imported(response) = bootstrap(&repo, &out, &graph, false) else {
                panic!("form 2 must be imported at exact HEAD");
            };
            assert_eq!(response["source"], "artifact_bootstrap");
            let store = graph_store::GraphStore::open_or_create(&graph).unwrap();
            crate::indexer::require_path_identity(&store).unwrap();
            continue;
        }

        assert_nothing_left(&bootstrap(&repo, &out, &graph, false), &out, &graph);
        let refusal = import_compatible_artifact(&repo, &graph).expect_err("legacy path form");
        assert!(
            refusal.contains("graph lacks canonical repo-relative path identities"),
            "form {form:?}: {refusal}"
        );
        // Verify a different compatibility check cannot account for this result.
        let store = graph_store::GraphStore::open_or_create(&graph).unwrap();
        store.require_cfg_gate_metadata().unwrap();
        store.require_http_contract_columns().unwrap();
    }
}

/// The columns are there but the marker of the canonical form is not (a graph
/// from an earlier commit of this work): the artifact is refused all the same.
#[test]
fn an_artifact_with_the_columns_but_no_canonical_marker_is_refused_on_import() {
    let (tmp, repo) = exported_repo(false, Some("MATCH (m:GraphMarker) DELETE m"));
    let fresh = tmp.path().join("fresh").join("graph");
    fs::create_dir_all(fresh.parent().unwrap()).expect("mk fresh");
    let refused = import_compatible_artifact(&repo, &fresh).expect_err("no marker");
    assert!(refused.contains("full reindex required"), "{refused}");
}

/// What a bootstrap that gives up leaves in its output directory (review of
/// #543): neither the graph nor a manifest, so the full index that follows
/// starts from nothing instead of refreshing a graph no manifest vouches for.
fn assert_nothing_left(outcome: &BootstrapOutcome, out: &Path, graph: &Path) {
    assert!(
        matches!(outcome, BootstrapOutcome::Reindex(_)),
        "expected Reindex, got {outcome:?}"
    );
    assert!(!graph.exists(), "the failed bootstrap left its graph");
    let manifest = indexer::manifest::manifest_path(out);
    assert!(!manifest.exists(), "the failed bootstrap left a manifest");
}

#[test]
fn a_refused_import_leaves_no_graph_and_no_manifest_behind() {
    // The old-shape graph unpacks, with the bundled manifest beside it, then
    // the column guard refuses it.
    let (tmp, repo) = exported_repo(true, None);
    let out = tmp.path().join("fresh");
    let graph = out.join("graph");
    fs::create_dir_all(&out).expect("mk fresh");
    let outcome = bootstrap(&repo, &out, &graph, false);
    assert_nothing_left(&outcome, &out, &graph);
}

#[test]
fn a_failed_fill_leaves_no_graph_behind() {
    // The artifact names a commit this clone does not hold and bundles no
    // manifest, so the fill cannot classify the tree and fails after the
    // import has unpacked the graph.
    let (tmp, repo) = exported_repo(false, None);
    let exported = artifact::read_artifact_meta(&repo).expect("meta");
    artifact::export_artifact(
        &tmp.path().join("out").join("graph"),
        &repo,
        exported.node_count,
        exported.edge_count,
        None,
        None,
    )
    .expect("export again, without a manifest");
    let meta_path = repo
        .join(artifact::ARTIFACT_DIR)
        .join(artifact::ARTIFACT_META);
    let mut meta: Value =
        serde_json::from_slice(&fs::read(&meta_path).expect("read meta")).expect("parse meta");
    meta["commit"] = json!("0".repeat(40));
    fs::write(&meta_path, serde_json::to_vec(&meta).expect("encode")).expect("write meta");

    let out = tmp.path().join("fresh");
    let graph = out.join("graph");
    fs::create_dir_all(&out).expect("mk fresh");
    let outcome = bootstrap(&repo, &out, &graph, false);
    match &outcome {
        BootstrapOutcome::Reindex(Some(note)) => {
            assert_eq!(note["reason"], json!("stale_artifact_fill_failed"))
        }
        other => panic!("expected a refused fill, got {other:?}"),
    }
    assert_nothing_left(&outcome, &out, &graph);
}

/// Exports the graph of `exported_repo` again, with `files` in its manifest, each with a node when `in_graph`.
fn exported_with_manifest_of(files: usize, in_graph: bool) -> (tempfile::TempDir, PathBuf) {
    let (tmp, repo) = exported_repo(false, None);
    let graph = tmp.path().join("out").join("graph");
    let path = indexer::manifest::manifest_path(graph.parent().unwrap());
    let mut manifest = indexer::manifest::load(&path).expect("manifest");
    let state = manifest.files["src/main.rs"].clone();
    let names = (0..files).map(|i| format!("generated/deep/file_{i}.rs"));
    manifest
        .files
        .extend(names.clone().map(|name| (name, state.clone())));
    indexer::manifest::save(&path, &manifest).expect("save");
    if in_graph {
        let node =
            |name: String| vec![("id".to_string(), name.clone()), ("path".to_string(), name)];
        let store = graph_store::GraphStore::open_or_create(&graph).expect("open");
        let nodes: Vec<_> = names.map(node).collect();
        store.bulk_insert_nodes("File", &nodes).expect("nodes");
    }
    artifact::export_artifact(&graph, &repo, 1, 1, Some(&path), None).expect("export");
    (tmp, repo)
}

/// The manifest of an artifact was read whole into memory, whatever it said (security review of ADR-0061).
#[test]
fn a_manifest_that_names_files_its_graph_does_not_hold_refuses_the_import() {
    let (tmp, repo) = exported_with_manifest_of(100_000, false);
    let out = tmp.path().join("fresh");
    let graph = out.join("graph");
    fs::create_dir_all(&out).expect("mk fresh");
    let refused = import_compatible_artifact(&repo, &graph).expect_err("contradicts its graph");
    let why =
        r#"file_manifest.json: "generated/deep/file_0.rs" is not a file of the graph it came with"#;
    assert!(refused.contains(why), "{refused}");
    fs::remove_dir_all(&out).expect("clear");
    fs::create_dir_all(&out).expect("mk fresh");
    let outcome = bootstrap(&repo, &out, &graph, false);
    assert_nothing_left(&outcome, &out, &graph);
    let BootstrapOutcome::Reindex(Some(note)) = outcome else {
        panic!("the answer does not say why the artifact was left aside")
    };
    assert_eq!(note["reason"], json!("artifact_import_failed"));
    assert!(note["detail"].as_str().unwrap().contains(why), "{note}");
}

#[test]
fn a_large_manifest_that_agrees_with_its_graph_is_imported() {
    let (tmp, repo) = exported_with_manifest_of(100_000, true);
    let graph = tmp.path().join("fresh").join("graph");
    fs::create_dir_all(graph.parent().unwrap()).expect("mk fresh");
    import_compatible_artifact(&repo, &graph).expect("legitimate");
    let path = indexer::manifest::manifest_path(graph.parent().unwrap());
    let kept = indexer::manifest::load(&path).expect("kept");
    assert_eq!(kept.files.len(), 100_001);
    assert!(kept.scope.is_none());
}
