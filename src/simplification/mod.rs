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
mod clones;
mod dead_code;
mod findings;
pub mod schema;
mod scope;
mod touched;

use std::collections::BTreeSet;
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::decisions::god_node::{Page, Symbol};
use crate::decisions::verify_verdict::Findings;
use crate::decisions::{select, Selection};
use crate::doc_claims::{self, Claim};
use crate::graph_store::GraphStore;
use crate::security_gates::{self, SecurityReport};
use crate::semantic_diff::{self, SemanticDiffArgs, SemanticDiffOutcome};
use crate::wiki::god_nodes;

use dead_code::DeadCodeAnalysis;
use findings::Evidence;
use scope::{Change, Touched};
use touched::TouchedAstReport;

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

impl VerifyOptions<'_> {
    /// Refuses thresholds and selectors that cannot be used, before a graph is
    /// read.
    pub fn check(&self) -> Result<(), String> {
        self.thresholds.validate()?;
        scope::select_change(self).map(|_| ())
    }
}

/// What each analysis gives, with the answer to its own question.
struct Analyses {
    semantic: SemanticDiffOutcome,
    is_scope_known: bool,
    touched: Touched,
    security: SecurityReport,
    god_nodes: GodNodes,
    dead: DeadCodeAnalysis,
    ast: TouchedAstReport,
    docs: Option<DocClaims>,
}

struct GodNodes {
    added: Selection<String>,
    removed: Vec<String>,
}

struct DocClaims {
    summary: VerifyDocClaimsSummary,
    is_contradicted: bool,
}

/// Runs the unified deterministic verification & simplification pass on two
/// already-open read-only graph stores.
pub fn verify(
    before_store: &GraphStore,
    after_store: &GraphStore,
    opts: &VerifyOptions<'_>,
) -> Result<VerifiedChanges, String> {
    let report = analyze(before_store, after_store, opts)?.into_report(&opts.thresholds)?;
    // Through `serde_json::Value`, whose map is a BTreeMap when `preserve_order`
    // is off, so that the keys are sorted and `verify_sha256` is the digest of
    // `serde_json::to_string(&resp["report"])`.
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

fn analyze(
    before_store: &GraphStore,
    after_store: &GraphStore,
    opts: &VerifyOptions<'_>,
) -> Result<Analyses, String> {
    let thresholds = &opts.thresholds;
    thresholds.validate()?;
    let change = scope::select_change(opts)?;
    let semantic = semantic_diff::diff_stores(
        before_store,
        after_store,
        &SemanticDiffArgs {
            before_graph_path: opts.before_graph_path.to_path_buf(),
            after_graph_path: opts.after_graph_path.to_path_buf(),
        },
        "deterministic".to_string(),
    )?;
    let added = &semantic.added_nodes;
    let touched = scope::collect_touched(before_store, after_store, change, added)?;
    let symbols: Vec<String> = touched.symbols.iter().cloned().collect();
    Ok(Analyses {
        is_scope_known: !matches!(change, Change::Unknown),
        security: security_gates::check_gates(after_store, &symbols)?,
        god_nodes: compare_god_nodes(before_store, after_store, thresholds)?,
        dead: dead_code::find_new_dead_symbols(
            after_store,
            added,
            thresholds.max_dead_symbols_added,
        )?,
        ast: touched::analyze_touched_ast(after_store, opts.codebase_path, &touched, thresholds)?,
        docs: check_doc_claims(after_store, opts)?,
        semantic,
        touched,
    })
}

impl Analyses {
    fn findings(&self) -> Findings {
        Findings {
            dangling_reference: self.semantic.is_dangling,
            new_cycle: self.semantic.new_components.is_over_limit,
            security_failed: !self.security.gates_passed,
            doc_contradicted: self.docs.as_ref().is_some_and(|docs| docs.is_contradicted),
            scope_incomplete: !self.is_scope_known,
            over_threshold: self.ast.complexity_findings.is_over_limit,
            cloned: self.ast.clone_groups.is_over_limit,
            dead_symbol: self.dead.findings.is_over_limit,
            god_node: self.god_nodes.added.is_over_limit,
        }
    }

    fn into_report(
        self,
        thresholds: &SimplificationThresholds,
    ) -> Result<CodebaseVerifyReport, String> {
        let found = self.findings();
        let semantic = VerifySemanticSummary::from(&self.semantic);
        let security = VerifySecuritySummary::from(&self.security);
        let docs = self.docs.map(|docs| docs.summary);
        let simplification = VerifySimplificationFindings {
            complexity_findings: self.ast.complexity_findings.rows,
            clone_groups: self.ast.clone_groups.rows,
            dead_symbols: self.dead.findings.rows,
            dead_symbols_suppressed_unresolved: self.dead.suppressed_due_to_unresolved,
            god_node_delta: GodNodeDelta {
                added: self.god_nodes.added.rows,
                removed: self.god_nodes.removed,
            },
            files_skipped: self.ast.files_skipped,
        };
        let (verdict, reasons) = Evidence {
            found,
            semantic: &semantic,
            new_cycles: self.semantic.new_components.rows.len(),
            security: &security,
            docs: docs.as_ref(),
            simplification: &simplification,
            thresholds,
        }
        .judge()?;
        Ok(CodebaseVerifyReport {
            schema_version: VERIFY_SCHEMA_VERSION.to_string(),
            verdict,
            change_scope_complete: self.is_scope_known,
            reasons,
            thresholds: thresholds.clone(),
            changed_files: self.touched.files.into_iter().collect(),
            changed_symbols: self.touched.symbols.into_iter().collect(),
            semantic_diff: semantic,
            security_gates: security,
            simplification,
            doc_claims: docs,
        })
    }
}

impl From<&SemanticDiffOutcome> for VerifySemanticSummary {
    fn from(outcome: &SemanticDiffOutcome) -> Self {
        let summary = &outcome.summary;
        Self {
            verdict: outcome.verdict.to_string(),
            regression_score: outcome.regression_score,
            nodes_added: summary.nodes_added,
            nodes_removed: summary.nodes_removed,
            edges_added: summary.edges_added,
            edges_removed: summary.edges_removed,
            dangling_references: summary.dangling_references,
            new_unresolved_delta: summary.new_unresolved_delta,
            new_cycles: summary.new_cycles,
        }
    }
}

impl From<&SecurityReport> for VerifySecuritySummary {
    fn from(report: &SecurityReport) -> Self {
        let mut flags: Vec<VerifySecurityFlag> = report
            .flags
            .iter()
            .map(|flag| VerifySecurityFlag {
                gate: flag.gate.clone(),
                severity: flag.severity.clone(),
                symbol: flag.symbol.clone(),
                message: flag.message.clone(),
            })
            .collect();
        flags.sort_by(|a, b| {
            (&a.severity, &a.gate, &a.symbol, &a.message).cmp(&(
                &b.severity,
                &b.gate,
                &b.symbol,
                &b.message,
            ))
        });
        Self {
            gates_passed: report.gates_passed,
            assessment_complete: report.assessment_complete(),
            changed_symbols: report.summary.changed_symbols,
            critical_count: report.summary.critical_count,
            warning_count: report.summary.warning_count,
            info_count: report.summary.info_count,
            flags,
        }
    }
}

/// The god nodes that have a page in one graph and not in the other.
fn compare_god_nodes(
    before_store: &GraphStore,
    after_store: &GraphStore,
    thresholds: &SimplificationThresholds,
) -> Result<GodNodes, String> {
    let ids = |store| -> Result<BTreeSet<String>, String> {
        let pages = god_nodes::god_node_pages(store)?.pages;
        Ok(pages.into_iter().map(|page| page.id).collect())
    };
    let (before, after) = (ids(before_store)?, ids(after_store)?);
    let removed = before.difference(&after).cloned().collect();
    let added = select(thresholds.max_god_nodes_added, after, |id| {
        // It has a page after the change, so it is beyond the fence and located.
        let symbol = Symbol {
            beyond_fence: true,
            located: true,
            had_page: before.contains(id),
        };
        Ok(symbol.decide()? == Page::New)
    })?;
    Ok(GodNodes { added, removed })
}

fn check_doc_claims(
    after_store: &GraphStore,
    opts: &VerifyOptions<'_>,
) -> Result<Option<DocClaims>, String> {
    if opts.doc_claims.is_empty() {
        return Ok(None);
    }
    let report =
        doc_claims::check_claims(after_store, opts.codebase_path, opts.doc_claims.clone())?;
    let contradicted = report.contradicted()?;
    Ok(Some(DocClaims {
        is_contradicted: contradicted.is_over_limit,
        summary: VerifyDocClaimsSummary {
            total: report.rows.len(),
            counts: report
                .counts()
                .into_iter()
                .map(|(verdict, count)| (verdict.to_string(), count))
                .collect(),
            contradicted: contradicted.rows.into_iter().map(Into::into).collect(),
        },
    }))
}

impl From<&doc_claims::Row> for VerifyDocClaimRow {
    fn from(row: &doc_claims::Row) -> Self {
        let claim = &row.claim;
        Self {
            id: claim.id.clone(),
            file: claim.file.clone(),
            line: claim.line,
            kind: claim.kind.clone(),
            subject: claim.subject.clone(),
            expected: claim.expected.clone(),
            verdict: row.outcome.verdict.as_str().to_string(),
        }
    }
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
mod facts_tests;
#[cfg(test)]
mod measures_tests;
#[cfg(test)]
mod reading_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_extra;
