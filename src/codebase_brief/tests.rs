use super::*;
use crate::clustering;
use crate::indexer;
use crate::indexer::coverage::{CoverageKind, CoverageReport, FileCoverage};
use crate::parser::Language;
use crate::resolver;
use std::fs;
use std::path::Path;

fn index_fixture(tmp: &Path) -> (std::path::PathBuf, CoverageReport) {
    let repo = tmp.join("repo");
    fs::create_dir_all(repo.join("src")).expect("src dir");
    fs::write(
        repo.join("src/lib.rs"),
        r#"
pub fn entry_workflow(x: i32) -> i32 {
    let a = compute_score(x);
    format_score(a)
}

pub fn compute_score(x: i32) -> i32 {
    helper_bias(x) + 1
}

pub fn format_score(v: i32) -> i32 {
    v * 2
}

fn helper_bias(x: i32) -> i32 {
    x + 3
}
"#,
    )
    .expect("write lib.rs");

    let out = tmp.join("out");
    let graph = out.join("graph");
    fs::create_dir_all(&out).expect("out dir");
    let opts = indexer::IndexOptions {
        language_filter: Some(Language::Rust),
        ..Default::default()
    };
    let idx =
        indexer::index_codebase_with_language(&repo, &graph, &opts).expect("index rust fixture");
    let store = GraphStore::open_or_create(&graph).expect("open graph");
    resolver::resolve_graph(&store).expect("resolve");
    clustering::cluster_graph(&store, 1.0).expect("cluster");
    drop(store);

    (graph, idx.coverage)
}

#[test]
fn build_is_deterministic_and_sha256_matches_canonical_bytes() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (graph, cov) = index_fixture(tmp.path());
    let store = GraphStore::open_or_create(&graph).expect("open");

    let opts = BuildOptions {
        intent: Some("Update `compute_score` and review scoring pipeline"),
        commit_sha: Some("0123456789abcdef".to_string()),
        graph_path: Some(&graph),
        max_bytes: DEFAULT_MAX_BYTES,
    };
    let first = build(&store, &cov, &opts).expect("first build");
    let second = build(&store, &cov, &opts).expect("second build");

    assert_eq!(first.canonical_json, second.canonical_json);
    assert_eq!(first.sha256, second.sha256);
    assert_eq!(first.sha256.len(), 64);
    assert_eq!(first.brief.schema_version, BRIEF_SCHEMA_VERSION);
    assert_eq!(
        first.brief.provenance.commit_sha.as_deref(),
        Some("0123456789abcdef")
    );
    assert!(!first.brief.provenance.truncated);
    assert!(first.brief.focus.intent_present);
    assert!(
        first
            .brief
            .focus
            .matched_symbols
            .iter()
            .any(|s| s.name == "compute_score" && s.match_mode == "verbatim"),
        "backtick-cited compute_score must land in matched_symbols as verbatim"
    );
}

#[test]
fn budget_enforcement_respects_max_bytes_and_preserves_totals() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (graph, mut cov) = index_fixture(tmp.path());
    // Inject enough coverage gap entries to exceed MIN_MAX_BYTES (4096 bytes).
    for i in 0..80 {
        cov.files.insert(
            format!("src/generated_module_{i:03}.rs"),
            FileCoverage {
                kind: CoverageKind::ParsePartial,
                detail: format!(
                    "synthetic parse error detail for budget test #{i:03} padding padding"
                ),
                error_ranges: vec![(1, 5)],
            },
        );
    }
    let store = GraphStore::open_or_create(&graph).expect("open");

    let built = build(
        &store,
        &cov,
        &BuildOptions {
            intent: Some("Refactor `entry_workflow` and `compute_score`"),
            commit_sha: None,
            graph_path: Some(&graph),
            max_bytes: MIN_MAX_BYTES,
        },
    )
    .expect("budgeted build");

    assert!(
        built.canonical_json.len() <= MIN_MAX_BYTES,
        "serialized brief ({} bytes) must fit within MIN_MAX_BYTES ({MIN_MAX_BYTES})",
        built.canonical_json.len()
    );
    assert!(built.brief.provenance.truncated);
    assert_eq!(built.brief.epistemic_gaps.parse_incomplete_count, 80);
    assert!(
        built
            .brief
            .epistemic_gaps
            .warnings
            .iter()
            .any(|w| w.code == "budget_truncated"),
        "truncated brief must carry budget_truncated warning"
    );
}

#[test]
fn unclustered_graph_emits_no_community_warning() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let repo = tmp.path().join("repo");
    fs::create_dir_all(repo.join("src")).expect("src");
    fs::write(repo.join("src/lib.rs"), "pub fn solo() -> i32 { 1 }\n").expect("lib");
    let out = tmp.path().join("out");
    let graph = out.join("graph");
    fs::create_dir_all(&out).expect("out");
    let opts = indexer::IndexOptions {
        language_filter: Some(Language::Rust),
        ..Default::default()
    };
    let idx = indexer::index_codebase_with_language(&repo, &graph, &opts).expect("index");
    let cov = idx.coverage;
    let store = GraphStore::open_or_create(&graph).expect("open");

    let built = build(
        &store,
        &cov,
        &BuildOptions {
            intent: None,
            commit_sha: None,
            graph_path: Some(&graph),
            max_bytes: DEFAULT_MAX_BYTES,
        },
    )
    .expect("build");

    assert_eq!(built.brief.provenance.search_backend, "none");
    assert!(!built.brief.focus.intent_present);
    assert!(built
        .brief
        .epistemic_gaps
        .warnings
        .iter()
        .any(|w| w.code == "no_community"));
}

#[test]
fn enforce_budget_errors_when_mandatory_header_exceeds_max_bytes() {
    let mut brief = CodebaseBrief {
        schema_version: BRIEF_SCHEMA_VERSION.to_string(),
        provenance: BriefProvenance {
            commit_sha: Some("a".repeat(5_000)),
            search_backend: "none".to_string(),
            budget_bytes: MIN_MAX_BYTES,
            truncated: false,
        },
        inventory: BriefInventory {
            files_indexed: 0,
            node_counts: Default::default(),
            edge_counts: Default::default(),
        },
        architecture: BriefArchitecture {
            communities_total: 0,
            communities: Vec::new(),
            processes_total: 0,
            processes: Vec::new(),
            god_nodes_total: 0,
            god_nodes: Vec::new(),
            god_node_fence: None,
        },
        focus: BriefFocus::default(),
        epistemic_gaps: BriefEpistemicGaps {
            parse_incomplete_count: 0,
            parse_incomplete_files: Vec::new(),
            unresolved_call_sites_count: 0,
            unresolved_samples: Vec::new(),
            pruned_directories: Default::default(),
            no_extraction_by_extension: None,
            warnings: Vec::new(),
        },
    };
    let err = budget::enforce_budget(&mut brief, MIN_MAX_BYTES)
        .expect_err("oversized mandatory header must return Err");
    assert!(err.contains("exceeds max_bytes"), "got: {err}");
}
