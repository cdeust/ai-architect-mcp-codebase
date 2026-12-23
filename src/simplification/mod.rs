//! `simplification` — unified deterministic post-build verification and
//! simplification analyzer (`codebase_verify_v1`).
//!
//! Combines two-snapshot `semantic_diff`, security gates `S1..S5`, tree-sitter
//! complexity & structural AST clone detection across all 11 supported
//! languages, epistemically-guarded new dead-symbol analysis, god-node deltas,
//! and optional anchored `doc_claims` verification into one canonical verdict
//! (`pass | simplify_recommended | block`) with zero LLM calls and zero writes.

mod ast_kinds;
mod ast_metrics;
mod dead_code;
pub mod schema;
mod touched;
mod verify_verdict;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::doc_claims::{self, Claim, Verdict as DocVerdict};
use crate::git_diff::{self, RefRange};
use crate::graph_store::{GraphStore, NODE_FUNCTION, NODE_METHOD};
use crate::language_provider::extract_file_prefix;
use crate::security_gates;
use crate::semantic_diff::{self, SemanticDiffArgs};
use crate::wiki::god_nodes;
use verify_verdict::{verify_verdict, Findings};

pub use schema::{
    CloneGroup, CloneOccurrence, CodebaseVerifyReport, ComplexityFinding, DeadSymbolFinding,
    GodNodeDelta, SimplificationThresholds, VerifyDocClaimRow, VerifyDocClaimsSummary,
    VerifySecurityFlag, VerifySecuritySummary, VerifySemanticSummary, VerifySimplificationFindings,
    VerifyVerdict, VERIFY_SCHEMA_VERSION,
};

/// Inputs for `verify`.
pub struct VerifyOptions<'a> {
    pub before_graph_path: &'a Path,
    pub after_graph_path: &'a Path,
    pub codebase_path: &'a Path,
    pub diff_text: Option<&'a str>,
    pub base_ref: Option<&'a str>,
    pub head_ref: Option<&'a str>,
    pub doc_claims: Vec<Claim>,
    pub thresholds: SimplificationThresholds,
}

/// Output of `verify`: the structured report, canonical compact JSON, and
/// lowercase hex SHA-256 digest over those bytes.
pub struct VerifiedChanges {
    pub report: CodebaseVerifyReport,
    pub canonical_json: String,
    pub sha256: String,
}

/// Runs the unified deterministic verification & simplification pass on two
/// already-open read-only graph stores.
pub fn verify(
    before_store: &GraphStore,
    after_store: &GraphStore,
    opts: &VerifyOptions<'_>,
) -> Result<VerifiedChanges, String> {
    opts.thresholds.validate()?;
    let has_diff = opts.diff_text.is_some_and(|d| !d.trim().is_empty());
    let has_refs = opts.base_ref.is_some() || opts.head_ref.is_some();
    if opts.base_ref.is_some() != opts.head_ref.is_some() {
        return Err("provide both 'base_ref' and 'head_ref', or neither".to_string());
    }
    if has_diff && has_refs {
        return Err("provide either 'diff' or ('base_ref', 'head_ref'), not both".to_string());
    }

    let sem_args = SemanticDiffArgs {
        before_graph_path: opts.before_graph_path.to_path_buf(),
        after_graph_path: opts.after_graph_path.to_path_buf(),
    };
    let sem = semantic_diff::diff_stores(
        before_store,
        after_store,
        &sem_args,
        "deterministic".to_string(),
    )?;

    let change_scope_complete = has_diff || has_refs;
    let added_symbols = &sem.added_nodes;
    let (changed_files, changed_symbols) = collect_changed_scope(
        before_store,
        after_store,
        opts,
        added_symbols,
        change_scope_complete,
    )?;

    let sec = security_gates::check_gates(after_store, &changed_symbols)?;
    let god_delta = compute_god_node_delta(before_store, after_store)?;
    let dead = dead_code::find_new_dead_symbols(after_store, added_symbols)?;
    let ast_report = touched::analyze_touched_ast(
        after_store,
        opts.codebase_path,
        &changed_files,
        &changed_symbols,
        &opts.thresholds,
    )?;
    let (complexity_findings, clone_groups, files_skipped) = (
        ast_report.complexity_findings,
        ast_report.clone_groups,
        ast_report.files_skipped,
    );

    let doc_summary = if opts.doc_claims.is_empty() {
        None
    } else {
        Some(run_doc_claims(
            after_store,
            opts.codebase_path,
            opts.doc_claims.clone(),
        )?)
    };

    let semantic_summary = VerifySemanticSummary {
        verdict: sem.verdict.to_string(),
        regression_score: sem.regression_score,
        nodes_added: sem.summary.nodes_added,
        nodes_removed: sem.summary.nodes_removed,
        edges_added: sem.summary.edges_added,
        edges_removed: sem.summary.edges_removed,
        dangling_references: sem.summary.dangling_references,
        new_unresolved_delta: sem.summary.new_unresolved_delta,
        new_cycles: sem.summary.new_cycles,
    };

    let mut sec_flags: Vec<VerifySecurityFlag> = sec
        .flags
        .iter()
        .map(|f| VerifySecurityFlag {
            gate: f.gate.clone(),
            severity: f.severity.clone(),
            symbol: f.symbol.clone(),
            message: f.message.clone(),
        })
        .collect();
    sec_flags.sort_by(|a, b| {
        a.severity
            .cmp(&b.severity)
            .then(a.gate.cmp(&b.gate))
            .then(a.symbol.cmp(&b.symbol))
            .then(a.message.cmp(&b.message))
    });
    let security_summary = VerifySecuritySummary {
        gates_passed: sec.gates_passed,
        assessment_complete: sec.assessment_complete(),
        changed_symbols: sec.summary.changed_symbols,
        critical_count: sec.summary.critical_count,
        warning_count: sec.summary.warning_count,
        info_count: sec.summary.info_count,
        flags: sec_flags,
    };

    let simplification = VerifySimplificationFindings {
        complexity_findings,
        clone_groups,
        dead_symbols: dead.findings,
        dead_symbols_suppressed_unresolved: dead.suppressed_due_to_unresolved,
        god_node_delta: god_delta,
        files_skipped,
    };

    let multi_node_new_cycles = sem.new_cycles.iter().filter(|c| c.contains(',')).count();
    let (verdict, reasons) = decide_verdict(&VerdictInput {
        sem: &semantic_summary,
        multi_node_new_cycles,
        sec: &security_summary,
        simp: &simplification,
        docs: doc_summary.as_ref(),
        thresholds: &opts.thresholds,
        change_scope_complete,
    })?;

    let report = CodebaseVerifyReport {
        schema_version: VERIFY_SCHEMA_VERSION.to_string(),
        verdict,
        change_scope_complete,
        reasons,
        thresholds: opts.thresholds.clone(),
        changed_files,
        changed_symbols,
        semantic_diff: semantic_summary,
        security_gates: security_summary,
        simplification,
        doc_claims: doc_summary,
    };

    // Round-trip through `serde_json::Value` (backed by BTreeMap when
    // `preserve_order` is disabled) so keys are lexicographically sorted and
    // `verify_sha256` matches `serde_json::to_string(&resp["report"])`.
    let canonical_value = serde_json::to_value(&report)
        .map_err(|e| format!("codebase_verify: canonical value: {e}"))?;
    let canonical_json = serde_json::to_string(&canonical_value)
        .map_err(|e| format!("codebase_verify: serialise: {e}"))?;
    let sha256 = hex_lower(&Sha256::digest(canonical_json.as_bytes()));

    Ok(VerifiedChanges {
        report,
        canonical_json,
        sha256,
    })
}

struct VerdictInput<'a> {
    sem: &'a VerifySemanticSummary,
    multi_node_new_cycles: usize,
    sec: &'a VerifySecuritySummary,
    simp: &'a VerifySimplificationFindings,
    docs: Option<&'a VerifyDocClaimsSummary>,
    thresholds: &'a SimplificationThresholds,
    change_scope_complete: bool,
}

/// The findings that the verdict rests on.
fn findings(input: &VerdictInput<'_>) -> Findings {
    Findings {
        dangling_reference: input.sem.dangling_references > 0,
        new_cycle: input.multi_node_new_cycles > 0,
        security_failed: !input.sec.gates_passed,
        doc_contradicted: input.docs.is_some_and(|d| !d.contradicted.is_empty()),
        scope_incomplete: !input.change_scope_complete,
        over_threshold: !input.simp.complexity_findings.is_empty(),
        cloned: !input.simp.clone_groups.is_empty(),
        dead_symbol: input.simp.dead_symbols.len() > input.thresholds.max_dead_symbols_added,
        god_node: input.simp.god_node_delta.added.len() > input.thresholds.max_god_nodes_added,
    }
}

fn decide_verdict(input: &VerdictInput<'_>) -> Result<(VerifyVerdict, Vec<String>), String> {
    let found = findings(input);
    let verdict = verify_verdict(found)?;
    let reasons = match verdict {
        VerifyVerdict::Block => block_reasons(input, found),
        VerifyVerdict::SimplifyRecommended => simplification_reasons(input, found),
        VerifyVerdict::Pass => Vec::new(),
    };
    Ok((verdict, reasons))
}

fn block_reasons(input: &VerdictInput<'_>, found: Findings) -> Vec<String> {
    let contradicted = input.docs.map_or(0, |d| d.contradicted.len());
    [
        (found.dangling_reference, format!(
            "semantic_diff detected {} dangling reference(s)",
            input.sem.dangling_references
        )),
        (found.new_cycle, format!(
            "semantic_diff detected {} new multi-node dependency cycle(s)",
            input.multi_node_new_cycles
        )),
        (found.security_failed, format!(
            "security_gates failed with {} critical flag(s)",
            input.sec.critical_count
        )),
        (found.doc_contradicted, format!(
            "doc_claims found {contradicted} contradicted documentation claim(s)"
        )),
        (found.scope_incomplete,
            "no 'diff' or 'base_ref'+'head_ref' selector provided: cannot verify existing symbols whose line spans and graph properties did not change".to_string(),
        ),
    ]
    .into_iter()
    .filter_map(|(is_found, reason)| is_found.then_some(reason))
    .collect()
}

fn simplification_reasons(input: &VerdictInput<'_>, found: Findings) -> Vec<String> {
    let VerdictInput {
        simp, thresholds, ..
    } = *input;
    [
        (
            found.over_threshold,
            format!(
                "{} function(s) exceed complexity/size thresholds",
                simp.complexity_findings.len()
            ),
        ),
        (
            found.cloned,
            format!(
                "{} structural AST clone group(s) detected in touched files",
                simp.clone_groups.len()
            ),
        ),
        (
            found.dead_symbol,
            format!(
                "{} newly added unreferenced private symbol(s) (limit {})",
                simp.dead_symbols.len(),
                thresholds.max_dead_symbols_added
            ),
        ),
        (
            found.god_node,
            format!(
                "{} new god node(s) introduced (limit {})",
                simp.god_node_delta.added.len(),
                thresholds.max_god_nodes_added
            ),
        ),
    ]
    .into_iter()
    .filter_map(|(is_found, reason)| is_found.then_some(reason))
    .collect()
}

fn collect_changed_scope(
    before_store: &GraphStore,
    after_store: &GraphStore,
    opts: &VerifyOptions<'_>,
    added_symbols: &[(String, String)],
    change_scope_complete: bool,
) -> Result<(Vec<String>, Vec<String>), String> {
    let mut files = BTreeSet::new();
    let mut symbols = BTreeSet::new();

    for (_, qn) in added_symbols {
        symbols.insert(qn.clone());
        if let Some(f) = extract_file_prefix(qn) {
            files.insert(f.to_string());
        }
    }

    if let Some(diff_text) = opts.diff_text.filter(|d| !d.trim().is_empty()) {
        for hunk in git_diff::parse_unified_diff(diff_text)? {
            if !hunk.file_path.is_empty() {
                files.insert(hunk.file_path);
            }
        }
        let analysis = git_diff::analyze_diff(after_store, diff_text)?;
        for s in analysis.symbols_affected {
            if !s.file_path.is_empty() {
                files.insert(s.file_path);
            }
            symbols.insert(s.qualified_name);
        }
    } else if let (Some(base), Some(head)) = (opts.base_ref, opts.head_ref) {
        let cmp = git_diff::compare_snapshots(
            after_store,
            before_store,
            &RefRange {
                codebase_path: opts.codebase_path,
                base_ref: base,
                head_ref: head,
            },
        )?;
        for s in cmp.head.symbols_affected {
            if !s.file_path.is_empty() {
                files.insert(s.file_path);
            }
            symbols.insert(s.qualified_name);
        }
    } else if !change_scope_complete {
        // Without a diff/ref selector we still capture graph-observable
        // callable modifications (e.g. an existing safe function becoming
        // `unsafe`, changing visibility, or changing line span) while
        // `decide_verdict` fails closed rather than returning `pass`.
        for qn in collect_graph_modified_callables(before_store, after_store)? {
            if let Some(f) = extract_file_prefix(&qn) {
                files.insert(f);
            }
            symbols.insert(qn);
        }
    }

    Ok((files.into_iter().collect(), symbols.into_iter().collect()))
}

type CallableFingerprints = BTreeMap<String, BTreeSet<(String, String, String, String)>>;

fn collect_graph_modified_callables(
    before_store: &GraphStore,
    after_store: &GraphStore,
) -> Result<Vec<String>, String> {
    let before = load_callable_fingerprints(before_store)?;
    let after = load_callable_fingerprints(after_store)?;
    let mut modified = Vec::new();
    for (qn, after_fp) in &after {
        if let Some(before_fp) = before.get(qn) {
            if before_fp != after_fp {
                modified.push(qn.clone());
            }
        }
    }
    Ok(modified)
}

fn load_callable_fingerprints(store: &GraphStore) -> Result<CallableFingerprints, String> {
    let mut map: CallableFingerprints = BTreeMap::new();
    for label in [NODE_FUNCTION, NODE_METHOD] {
        let with_unsafe = format!(
            "MATCH (n:{label}) RETURN n.qualified_name, n.visibility, n.start_line, n.end_line, n.is_unsafe"
        );
        let qr = match store.execute_query(&with_unsafe) {
            Ok(res) => res,
            Err(e) if e.contains("is_unsafe") || e.contains("Cannot find property") => store
                .execute_query(&format!(
                    "MATCH (n:{label}) RETURN n.qualified_name, n.visibility, n.start_line, n.end_line, 'false'"
                ))
                .map_err(|e2| format!("simplification: callable fingerprints: {e2}"))?,
            Err(e) => return Err(format!("simplification: callable fingerprints: {e}")),
        };
        for row in &qr.rows {
            if row.len() >= 5 && !row[0].is_empty() {
                map.entry(row[0].clone()).or_default().insert((
                    row[1].clone(),
                    row[2].clone(),
                    row[3].clone(),
                    row[4].clone(),
                ));
            }
        }
    }
    Ok(map)
}

fn compute_god_node_delta(
    before_store: &GraphStore,
    after_store: &GraphStore,
) -> Result<GodNodeDelta, String> {
    let before_pages = god_nodes::god_node_pages(before_store)?;
    let after_pages = god_nodes::god_node_pages(after_store)?;
    let before_ids: BTreeSet<String> = before_pages.pages.into_iter().map(|p| p.id).collect();
    let after_ids: BTreeSet<String> = after_pages.pages.into_iter().map(|p| p.id).collect();
    Ok(GodNodeDelta {
        added: after_ids.difference(&before_ids).cloned().collect(),
        removed: before_ids.difference(&after_ids).cloned().collect(),
    })
}

fn run_doc_claims(
    after_store: &GraphStore,
    codebase_path: &Path,
    claims: Vec<Claim>,
) -> Result<VerifyDocClaimsSummary, String> {
    let report = doc_claims::check_claims(after_store, codebase_path, claims)?;
    let counts = report
        .counts()
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
    let contradicted = report
        .rows
        .iter()
        .filter(|r| r.outcome.verdict == DocVerdict::Contradicted)
        .map(|r| VerifyDocClaimRow {
            id: r.claim.id.clone(),
            file: r.claim.file.clone(),
            line: r.claim.line,
            kind: r.claim.kind.clone(),
            subject: r.claim.subject.clone(),
            expected: r.claim.expected.clone(),
            verdict: r.outcome.verdict.as_str().to_string(),
        })
        .collect();
    Ok(VerifyDocClaimsSummary {
        total: report.rows.len(),
        counts,
        contradicted,
    })
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_extra;
