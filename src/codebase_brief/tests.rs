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

fn build_with(graph: &Path, cov: &CoverageReport, max_bytes: usize) -> Result<BuiltBrief, String> {
    let store = GraphStore::open_or_create(graph).expect("open");
    let options = BuildOptions {
        intent: Some("Refactor `entry_workflow` and `compute_score`"),
        commit_sha: None,
        graph_path: Some(graph),
        max_bytes,
    };
    build(&store, cov, &options)
}

/// A brief listed 32 incomplete files at most, and gave the long list nothing that the others left.
#[test]
fn the_budget_is_shared_between_the_lists_and_is_their_only_bound() {
    const GAPS: usize = 1_000;
    let tmp = tempfile::tempdir().expect("tempdir");
    let (graph, mut cov) = index_fixture(tmp.path());
    for i in 0..GAPS {
        let gap = FileCoverage {
            kind: CoverageKind::ParsePartial,
            detail: format!("synthetic parse error detail for budget test #{i:03}"),
            error_ranges: vec![(1, 5)],
        };
        cov.files
            .insert(format!("src/generated_module_{i:03}.rs"), gap);
        let dir = format!("vendor/generated_{i:03}");
        cov.pruned_dirs
            .insert(dir, "dependency directory".to_string());
    }
    for max_bytes in [6 * 1024, DEFAULT_MAX_BYTES, 128 * 1024] {
        let built = build_with(&graph, &cov, max_bytes).expect("budgeted build");
        assert!(built.canonical_json.len() <= max_bytes);
        assert!(built.brief.provenance.truncated);
        let (gaps, focus) = (&built.brief.epistemic_gaps, &built.brief.focus);
        assert_eq!(
            (gaps.parse_incomplete_count, gaps.pruned_directories_total),
            (GAPS, GAPS)
        );
        assert_eq!(focus.matched_symbols.len(), focus.matched_total);
        assert!(!gaps.parse_incomplete_files.is_empty() && !gaps.pruned_directories.is_empty());
        let warned = gaps
            .warnings
            .iter()
            .filter(|w| w.code == "budget_truncated");
        assert_eq!(warned.count(), 1);
    }
    let whole = build_with(&graph, &cov, 1 << 20).expect("whole");
    assert!(!whole.brief.provenance.truncated);
    assert_eq!(
        whole.brief.epistemic_gaps.parse_incomplete_files.len(),
        GAPS
    );
}

#[test]
fn a_budget_that_cannot_hold_the_counts_is_refused_with_the_one_that_can() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (graph, cov) = index_fixture(tmp.path());
    let refused = build_with(&graph, &cov, 10).expect_err("too small");
    let least = refused
        .rsplit(' ')
        .next()
        .unwrap()
        .parse()
        .expect("a number");
    let built = build_with(&graph, &cov, least).expect("the least that fits");
    assert!(built.canonical_json.len() <= least);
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
