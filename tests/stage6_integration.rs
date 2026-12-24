// stage6_integration — end-to-end tests for validate_prd_against_graph.
//
// Index a small fixture, then:
// 1. Prove the hallucinated-symbol critical finding fires.
// 2. Prove community-consistency warning/critical severities fire.
// 3. Prove process-impact contradiction fires.

use crate::common;
use ai_architect_mcp::clustering;
use ai_architect_mcp::graph_store::GraphStore;
use ai_architect_mcp::indexer;
use ai_architect_mcp::prd_validator;
use ai_architect_mcp::resolver;
use common::TempDirExt;
use serde_json::json;
use std::fs;
use std::path::PathBuf;

const FIXTURE_MAIN: &str = r#"
fn main() {
    handle_tool_call("probe");
}

fn handle_tool_call(name: &str) -> String {
    let resolved = resolve_name(name);
    format!("{}", resolved)
}

fn resolve_name(name: &str) -> String {
    name.to_string()
}

pub struct Tool {
    pub name: String,
}
"#;

fn tmp(tag: &str) -> common::TestTempDir {
    // issue #25 audit: process::id() collides across processes under PID
    // reuse; tempfile's random suffix does not (tag is kept as a
    // human-readable prefix for debuggability, not for uniqueness). Callers
    // immediately `remove_dir_all` this path, so handing back an
    // already-`tempdir()`-created directory is harmless.
    tempfile::Builder::new()
        .prefix(&format!("stage6_{tag}_"))
        .tempdir()
        .expect("create temp dir")
        .keep_managed()
}

fn build_fixture_graph(fixture_dir: &std::path::Path, graph_dir: &std::path::Path) -> GraphStore {
    fs::create_dir_all(fixture_dir.join("src")).unwrap();
    fs::write(fixture_dir.join("src/main.rs"), FIXTURE_MAIN).unwrap();
    let _ = indexer::index_codebase(&fixture_dir.join("src"), graph_dir).expect("index");
    let store = GraphStore::open_or_create(graph_dir).unwrap();
    let _ = resolver::resolve_graph(&store);
    let _ = clustering::cluster_graph(&store, 1.0);
    // Close the writer before reopening so our caller sees the committed state.
    drop(store);
    GraphStore::open_or_create(graph_dir).unwrap()
}

fn write_prd(dir: &std::path::Path, body: &str) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    let p = dir.join("stage-5.prd.md");
    fs::write(&p, body).unwrap();
    p
}

fn write_affected(dir: &std::path::Path, value: serde_json::Value) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    let p = dir.join("stage-5.affected_symbols.json");
    fs::write(&p, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
    p
}

#[test]
fn test_hallucinated_symbol_produces_critical_finding() {
    let root = tmp("hallucinate");
    let _ = fs::remove_dir_all(&root);
    let fixture_dir = root.join("fixture");
    let graph_dir = root.join("graph");
    let store = build_fixture_graph(&fixture_dir, &graph_dir);

    let prd_dir = root.join("prd");
    let prd_path = write_prd(
        &prd_dir,
        "modify `handle_tool_call` and `totally_fake_symbol`",
    );
    let affected = write_affected(
        &prd_dir,
        json!({
            "affected_symbols": [
                { "qualified_name": "main.rs::handle_tool_call", "change_kind": "modify", "rationale": "real" },
                { "qualified_name": "main.rs::totally_fake_symbol", "change_kind": "modify", "rationale": "hallucinated" }
            ],
            "scope_claims": []
        }),
    );

    let report = prd_validator::validate_prd(&store, &prd_path, Some(&affected)).expect("validate");

    let hallucination: Vec<_> = report
        .findings
        .iter()
        .filter(|f| f.axis == "symbol_hallucination" && f.severity == "critical")
        .collect();
    assert!(
        !hallucination.is_empty(),
        "expected at least one critical symbol_hallucination finding; got {:?}",
        report
            .findings
            .iter()
            .map(|f| (f.axis.clone(), f.severity.clone(), f.symbol.clone()))
            .collect::<Vec<_>>()
    );
    assert!(
        hallucination.iter().any(
            |f| f.symbol.as_deref() == Some("main.rs::totally_fake_symbol")
                && f.message.contains("not found")
        ),
        "hallucinated symbol must be named in the finding"
    );
    assert_eq!(report.validation_status, "fail");
    assert_eq!(report.summary.hallucinated_symbols, 1);
    // `Absent` is a regex-fallback verdict only; the contract decides here.
    assert_eq!(report.summary.absent_symbols, 0);
    let _ = fs::remove_dir_all(&root);
}

// source: review finding #1 on issue #13's fix — a multi-segment qualified
// name (`file::Struct::method`) must have its file_path extracted from the
// FIRST `::`, not the last. Splitting on the last `::` mis-derives the file
// path (`main.rs::Tool` instead of `main.rs`), which then fails the
// extension check and wrongly downgrades a real hallucination to
// `Unverifiable`. `Tool` is a real struct in the fixture; the claimed method
// on it does not exist, and the containing file (`main.rs`) IS indexed, so
// this must stay a `critical` finding.
#[test]
fn test_multi_segment_qualified_name_extracts_correct_file_path() {
    let root = tmp("multi_segment_qn");
    let _ = fs::remove_dir_all(&root);
    let fixture_dir = root.join("fixture");
    let graph_dir = root.join("graph");
    let store = build_fixture_graph(&fixture_dir, &graph_dir);

    let prd_dir = root.join("prd");
    let prd_path = write_prd(&prd_dir, "modify `Tool::nonexistent_method`");
    let affected = write_affected(
        &prd_dir,
        json!({
            "affected_symbols": [
                { "qualified_name": "main.rs::Tool::nonexistent_method", "change_kind": "modify", "rationale": "hallucinated method on a real struct" }
            ],
            "scope_claims": []
        }),
    );

    let report = prd_validator::validate_prd(&store, &prd_path, Some(&affected)).expect("validate");

    let critical: Vec<_> = report
        .findings
        .iter()
        .filter(|f| {
            f.axis == "symbol_hallucination"
                && f.severity == "critical"
                && f.symbol.as_deref() == Some("main.rs::Tool::nonexistent_method")
        })
        .collect();
    assert_eq!(
        critical.len(),
        1,
        "a multi-segment QN in an indexed file must still be a critical hallucination; got {:?}",
        report
            .findings
            .iter()
            .map(|f| (f.axis.clone(), f.severity.clone(), f.symbol.clone()))
            .collect::<Vec<_>>()
    );
    assert_eq!(report.summary.hallucinated_symbols, 1);
    assert_eq!(
        report.summary.unverifiable_symbols, 0,
        "the last-'::' split bug used to mis-route this into unverifiable"
    );
    assert_eq!(report.validation_status, "fail");
    let _ = fs::remove_dir_all(&root);
}

// source: review finding #2 on issue #13's fix — the indexer strips a
// leading path component (e.g. `src/`) when it builds qualified_names, so a
// PRD claim spelled `src/main.rs::totally_fake_symbol` must be checked
// against the graph's stripped form (`main.rs`) too, the same retry
// search::resolve_qualified_name performs at its layer 2. Without that
// retry, this real hallucination is wrongly downgraded to `Unverifiable`
// ("file not present in the indexed graph") purely because of a leading
// path segment, silently masking the claim.
#[test]
fn test_leading_path_component_is_stripped_before_unverifiable_verdict() {
    let root = tmp("path_stripping");
    let _ = fs::remove_dir_all(&root);
    let fixture_dir = root.join("fixture");
    let graph_dir = root.join("graph");
    let store = build_fixture_graph(&fixture_dir, &graph_dir);

    let prd_dir = root.join("prd");
    let prd_path = write_prd(&prd_dir, "modify `totally_fake_symbol` in `src/main.rs`");
    let affected = write_affected(
        &prd_dir,
        json!({
            "affected_symbols": [
                { "qualified_name": "src/main.rs::totally_fake_symbol", "change_kind": "modify", "rationale": "hallucinated, spelled with a leading src/ the graph doesn't store" }
            ],
            "scope_claims": []
        }),
    );

    let report = prd_validator::validate_prd(&store, &prd_path, Some(&affected)).expect("validate");

    let critical: Vec<_> = report
        .findings
        .iter()
        .filter(|f| {
            f.axis == "symbol_hallucination"
                && f.severity == "critical"
                && f.symbol.as_deref() == Some("src/main.rs::totally_fake_symbol")
        })
        .collect();
    assert_eq!(
        critical.len(),
        1,
        "a leading src/ prefix must not mask a real hallucination as unverifiable; got {:?}",
        report
            .findings
            .iter()
            .map(|f| (f.axis.clone(), f.severity.clone(), f.symbol.clone()))
            .collect::<Vec<_>>()
    );
    assert_eq!(report.summary.hallucinated_symbols, 1);
    assert_eq!(report.summary.unverifiable_symbols, 0);
    assert_eq!(report.validation_status, "fail");
    let _ = fs::remove_dir_all(&root);
}

// source: issue #13 — ai-architect-mcp-codebase does not index bash function
// symbols (light_link's shell extractor resolves file-level `source`/import
// references only, per issue #205 — no tree-sitter grammar for bash exists);
// claiming to modify a real bash function must not be reported as a
// `critical` hallucination (the file was never in the indexer's coverage,
// so the graph cannot confirm or refute the claim).
#[test]
fn test_unindexed_language_symbol_is_unverifiable_not_hallucinated() {
    let root = tmp("unindexed_lang");
    let _ = fs::remove_dir_all(&root);
    let fixture_dir = root.join("fixture");
    let graph_dir = root.join("graph");
    let store = build_fixture_graph(&fixture_dir, &graph_dir);

    let prd_dir = root.join("prd");
    let prd_path = write_prd(&prd_dir, "modify `grad_rgb` in `statusline-command.sh`");
    let affected = write_affected(
        &prd_dir,
        json!({
            "affected_symbols": [
                { "qualified_name": "statusline-command.sh::grad_rgb", "change_kind": "modify", "rationale": "bash function, really exists on disk" }
            ],
            "scope_claims": []
        }),
    );

    let report = prd_validator::validate_prd(&store, &prd_path, Some(&affected)).expect("validate");

    let critical: Vec<_> = report
        .findings
        .iter()
        .filter(|f| f.axis == "symbol_hallucination" && f.severity == "critical")
        .collect();
    assert!(
        critical.is_empty(),
        "an unindexed-language symbol must never be reported critical; got {:?}",
        critical
            .iter()
            .map(|f| f.message.clone())
            .collect::<Vec<_>>()
    );

    let info: Vec<_> = report
        .findings
        .iter()
        .filter(|f| {
            f.axis == "symbol_hallucination"
                && f.severity == "info"
                && f.symbol.as_deref() == Some("statusline-command.sh::grad_rgb")
        })
        .collect();
    assert_eq!(
        info.len(),
        1,
        "expected exactly one unverifiable info finding"
    );
    assert!(
        info[0].message.contains("could not be verified"),
        "got {:?}",
        info[0].message
    );

    assert_eq!(
        report.summary.hallucinated_symbols, 0,
        "unverifiable symbols must not inflate hallucinated_symbols"
    );
    assert_eq!(report.summary.unverifiable_symbols, 1);
    assert_ne!(
        report.validation_status, "fail",
        "validation_status must not fail on an unverifiable symbol alone"
    );
    let _ = fs::remove_dir_all(&root);
}

// source: issue #13 — a supported-language file that simply was never part
// of the indexed graph (outside scope, pruned, or excluded) is a distinct
// unverifiable case from an unsupported language, but resolves to the same
// info-severity outcome.
#[test]
fn test_supported_language_but_unindexed_file_is_unverifiable() {
    let root = tmp("unindexed_file");
    let _ = fs::remove_dir_all(&root);
    let fixture_dir = root.join("fixture");
    let graph_dir = root.join("graph");
    let store = build_fixture_graph(&fixture_dir, &graph_dir);

    let prd_dir = root.join("prd");
    let prd_path = write_prd(&prd_dir, "modify `other_fn` in `other.rs`");
    let affected = write_affected(
        &prd_dir,
        json!({
            "affected_symbols": [
                { "qualified_name": "other.rs::other_fn", "change_kind": "modify", "rationale": "file never indexed" }
            ],
            "scope_claims": []
        }),
    );

    let report = prd_validator::validate_prd(&store, &prd_path, Some(&affected)).expect("validate");

    let critical_count = report
        .findings
        .iter()
        .filter(|f| f.axis == "symbol_hallucination" && f.severity == "critical")
        .count();
    assert_eq!(critical_count, 0);
    assert_eq!(report.summary.unverifiable_symbols, 1);
    assert_eq!(report.summary.hallucinated_symbols, 0);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_process_impact_contradiction_fires() {
    let root = tmp("processimpact");
    let _ = fs::remove_dir_all(&root);
    let fixture_dir = root.join("fixture");
    let graph_dir = root.join("graph");
    let store = build_fixture_graph(&fixture_dir, &graph_dir);

    let prd_dir = root.join("prd");
    let prd_path = write_prd(&prd_dir, "change handle_tool_call only; no main impact");

    // Process IDs follow process::<qualified_name> (clustering.rs §489).
    // main() lives at `main.rs::main`, hence process `process::main.rs::main`.
    let affected = write_affected(
        &prd_dir,
        json!({
            "affected_symbols": [
                { "qualified_name": "main.rs::handle_tool_call", "change_kind": "modify", "rationale": "modify body" }
            ],
            "scope_claims": [
                { "kind": "process_exclusion", "processes": ["process::main.rs::main"] }
            ]
        }),
    );

    let report = prd_validator::validate_prd(&store, &prd_path, Some(&affected)).expect("validate");
    let critical: Vec<_> = report
        .findings
        .iter()
        .filter(|f| f.axis == "process_impact" && f.severity == "critical")
        .collect();
    assert!(
        !critical.is_empty(),
        "expected critical process_impact finding; got {:?}",
        report
            .findings
            .iter()
            .map(|f| (f.axis.clone(), f.severity.clone()))
            .collect::<Vec<_>>()
    );
    assert!(critical[0].message.contains("main"));
    assert_eq!(report.validation_status, "fail");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_regex_fallback_when_structured_contract_missing() {
    let root = tmp("fallback");
    let _ = fs::remove_dir_all(&root);
    let fixture_dir = root.join("fixture");
    let graph_dir = root.join("graph");
    let store = build_fixture_graph(&fixture_dir, &graph_dir);

    let prd_dir = root.join("prd");
    let prd_path = write_prd(&prd_dir, "modify `handle_tool_call` in `src/main.rs`");

    let report = prd_validator::validate_prd(&store, &prd_path, None).expect("validate");
    assert!(report.contract_missing, "must flag contract_missing");
    assert_eq!(report.extraction_mode, "regex_fallback");
    // Regex fallback extracts at least handle_tool_call and src/main.rs.
    // `src/main.rs` must resolve via layer-2 strip-prefix (main.rs::...);
    // bare `handle_tool_call` only yields did-you-mean suggestions, so it
    // surfaces as an info-level unresolved token rather than a hit.
    assert!(
        report.summary.claimed_symbols >= 2,
        "expected >= 2 claims from regex fallback; got {}",
        report.summary.claimed_symbols
    );
    let info_count = report
        .findings
        .iter()
        .filter(|f| f.axis == "symbol_hallucination" && f.severity == "info")
        .count();
    assert!(
        info_count >= 1,
        "regex fallback must surface unresolved tokens as info findings"
    );
    // No critical findings expected — structured-modify gate doesn't fire.
    let critical = report
        .findings
        .iter()
        .filter(|f| f.severity == "critical")
        .count();
    assert_eq!(
        critical, 0,
        "regex fallback unresolved tokens must not be critical"
    );
    let _ = fs::remove_dir_all(&root);
}

// source: issue #450 — called the way the README flow suggests (PRD only, no
// stage-5 sidecar), a PRD naming a fabricated class reported zero
// hallucinated symbols and status `ok`: every regex-fallback token was
// `info`. A backticked token that matches no symbol by qualified name or by
// name must now be a warning, counted in `absent_symbols`, while a real
// symbol named bare (`Tool`, `handle_tool_call`) must not be.
#[test]
fn test_regex_fallback_flags_fabricated_class_without_sidecar() {
    let root = tmp("fabricated");
    let _ = fs::remove_dir_all(&root);
    let fixture_dir = root.join("fixture");
    let graph_dir = root.join("graph");
    let store = build_fixture_graph(&fixture_dir, &graph_dir);

    let prd_dir = root.join("prd");
    let prd_path = write_prd(
        &prd_dir,
        "Modify `QuantumToolRegistry` so that `handle_tool_call` registers each `Tool`.",
    );

    // No affected_symbols path: the sidecar is absent, as in the README flow.
    let report = prd_validator::validate_prd(&store, &prd_path, None).expect("validate");
    assert_eq!(report.extraction_mode, "regex_fallback");

    let warnings: Vec<_> = report
        .findings
        .iter()
        .filter(|f| f.axis == "symbol_hallucination" && f.severity == "warning")
        .collect();
    assert_eq!(
        warnings
            .iter()
            .map(|f| f.symbol.clone())
            .collect::<Vec<_>>(),
        vec![Some("QuantumToolRegistry".to_string())],
        "only the fabricated class is a warning; findings: {:?}",
        report
            .findings
            .iter()
            .map(|f| (f.symbol.clone(), f.severity.clone()))
            .collect::<Vec<_>>()
    );
    // The warning replaces the info finding for that token, never doubles it.
    assert!(!report
        .findings
        .iter()
        .any(|f| f.severity == "info" && f.symbol.as_deref() == Some("QuantumToolRegistry")));
    assert_eq!(report.summary.absent_symbols, 1);
    // Contract-backed count stays critical-only: change_kind is unknown here.
    assert_eq!(report.summary.hallucinated_symbols, 0);
    assert_eq!(report.validation_status, "warning");
    let _ = fs::remove_dir_all(&root);
}

// source: PR #487 review — name_lookup's suggestion list covers only
// SEARCHABLE_LABELS, which omit Variant and Field. A backticked real enum
// variant or struct field must not be reported as matching nothing.
#[test]
fn test_regex_fallback_does_not_flag_real_variant_or_field() {
    let root = tmp("variant_field");
    let _ = fs::remove_dir_all(&root);
    let fixture_dir = root.join("fixture");
    let graph_dir = root.join("graph");
    fs::create_dir_all(fixture_dir.join("src")).unwrap();
    fs::write(
        fixture_dir.join("src/main.rs"),
        "pub enum Status { Pending, Done }\n\
         pub struct Job { pub retry_count: u32 }\n\
         fn main() { let _ = Status::Pending; }\n",
    )
    .unwrap();
    let _ = indexer::index_codebase(&fixture_dir.join("src"), &graph_dir).expect("index");
    let store = GraphStore::open_or_create(&graph_dir).unwrap();

    let prd_dir = root.join("prd");
    let prd_path = write_prd(
        &prd_dir,
        "Retry `Status::Pending` jobs until `retry_count` hits the cap.",
    );
    let report = prd_validator::validate_prd(&store, &prd_path, None).expect("validate");
    assert_eq!(report.extraction_mode, "regex_fallback");
    assert_eq!(
        report.summary.absent_symbols,
        0,
        "a real variant and a real field are not absent; findings: {:?}",
        report
            .findings
            .iter()
            .map(|f| (f.symbol.clone(), f.severity.clone()))
            .collect::<Vec<_>>()
    );
    assert!(!report.findings.iter().any(|f| f.severity == "warning"));
    // Both tokens must actually be extracted and judged, or this test proves
    // nothing: each is an unresolved-but-real name, so exactly one `info`.
    assert_eq!(report.summary.claimed_symbols, 2);
    for tok in ["Status::Pending", "retry_count"] {
        let sev: Vec<_> = report
            .findings
            .iter()
            .filter(|f| f.symbol.as_deref() == Some(tok))
            .map(|f| f.severity.as_str())
            .collect();
        assert_eq!(sev, vec!["info"], "{tok}");
    }
    let _ = fs::remove_dir_all(&root);
}

// source: PR #487 review — the boundaries of the `Absent` verdict.
//   * A qualified token is judged by its leaf only, so a fabricated owner with
//     a real leaf (`QuantumToolRegistry::handle_tool_call`) is NOT absent. This
//     pins the known limitation: tightening it must be a deliberate test change.
//   * An unresolved file-path token stays `info`: only backticked identifiers
//     are names an author writes as code.
#[test]
fn test_regex_fallback_absent_boundaries() {
    let root = tmp("absent_bounds");
    let _ = fs::remove_dir_all(&root);
    let store = build_fixture_graph(&root.join("fixture"), &root.join("graph"));
    let prd_path = write_prd(
        &root.join("prd"),
        "Move `QuantumToolRegistry::handle_tool_call` into src/nonexistent.rs \
         and `src/other_missing.rs` today",
    );
    let report = prd_validator::validate_prd(&store, &prd_path, None).expect("validate");
    let severity_of = |tok: &str| {
        report
            .findings
            .iter()
            .filter(|f| f.symbol.as_deref() == Some(tok))
            .map(|f| f.severity.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        severity_of("QuantumToolRegistry::handle_tool_call"),
        vec!["info".to_string()],
        "known limitation: a real leaf keeps a qualified token at info"
    );
    assert_eq!(severity_of("src/nonexistent.rs"), vec!["info".to_string()]);
    assert_eq!(
        severity_of("src/other_missing.rs"),
        vec!["info".to_string()]
    );
    assert_eq!(report.summary.absent_symbols, 0);
    assert_eq!(report.validation_status, "ok");
    let _ = fs::remove_dir_all(&root);
}

// source: PR #487 review — in structured mode a claim that ADDS a new name is
// legitimately absent from the graph and must not warn.
#[test]
fn test_structured_add_of_new_symbol_stays_ok() {
    let root = tmp("structured_add");
    let _ = fs::remove_dir_all(&root);
    let store = build_fixture_graph(&root.join("fixture"), &root.join("graph"));
    let prd_dir = root.join("prd");
    let prd_path = write_prd(&prd_dir, "add `QuantumToolRegistry`");
    let affected = write_affected(
        &prd_dir,
        json!({
            "affected_symbols": [
                { "qualified_name": "main.rs::QuantumToolRegistry", "change_kind": "add", "rationale": "new type" }
            ],
            "scope_claims": []
        }),
    );
    let report = prd_validator::validate_prd(&store, &prd_path, Some(&affected)).expect("validate");
    assert_eq!(report.extraction_mode, "structured");
    assert_eq!(report.summary.absent_symbols, 0);
    assert_eq!(report.summary.hallucinated_symbols, 0);
    assert_eq!(report.validation_status, "ok");
    let _ = fs::remove_dir_all(&root);
}

// source: PR #487 review — the extractor keeps any `[A-Za-z0-9_:]` run, so a
// token with a trailing `::` or a single `:` must not be judged by a leaf
// that is not an identifier (`Tool::` would probe the empty name).
#[test]
fn test_regex_fallback_non_identifier_leaf_is_not_absent() {
    let root = tmp("non_ident_leaf");
    let _ = fs::remove_dir_all(&root);
    let store = build_fixture_graph(&root.join("fixture"), &root.join("graph"));
    let prd_path = write_prd(
        &root.join("prd"),
        "Extend the `Tool::` methods; bind `localhost:8080` behind `feature:fast` for `9lives`.",
    );
    let report = prd_validator::validate_prd(&store, &prd_path, None).expect("validate");
    assert_eq!(
        report.summary.absent_symbols,
        0,
        "findings: {:?}",
        report
            .findings
            .iter()
            .map(|f| (f.symbol.clone(), f.severity.clone()))
            .collect::<Vec<_>>()
    );
    assert_eq!(report.validation_status, "ok");
    // Every token must be extracted and judged, or the guard goes unexercised.
    assert_eq!(report.summary.claimed_symbols, 4);
    for tok in ["Tool::", "localhost:8080", "feature:fast", "9lives"] {
        let sev: Vec<_> = report
            .findings
            .iter()
            .filter(|f| f.symbol.as_deref() == Some(tok))
            .map(|f| f.severity.as_str())
            .collect();
        assert_eq!(sev, vec!["info"], "{tok}");
    }
    let _ = fs::remove_dir_all(&root);
}
