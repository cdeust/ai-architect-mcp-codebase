//! Serializable schema for `codebase_verify_v1` (`ai-architect.codebase-verify/1`).
//!
//! Consolidates two-snapshot semantic diff, security gates S1..S5, tree-sitter
//! complexity & structural AST clone metrics, newly-introduced dead symbol
//! analysis, god-node deltas, and optional anchored doc-claim verification into
//! one deterministic verdict (`pass | simplify_recommended | block`).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Embedded schema identifier. Bump on breaking shape changes.
pub const VERIFY_SCHEMA_VERSION: &str = "ai-architect.codebase-verify/1";

/// Policy thresholds controlling when `simplify_recommended` triggers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SimplificationThresholds {
    pub max_cyclomatic: u32,
    pub max_cognitive: u32,
    pub max_nesting_depth: u32,
    pub max_function_lines: u32,
    pub min_clone_nodes: usize,
    pub max_god_nodes_added: usize,
    pub max_dead_symbols_added: usize,
}

impl SimplificationThresholds {
    /// Enforces the JSON Schema minimums so degenerate thresholds (e.g. 0) fail closed.
    pub fn validate(&self) -> Result<(), String> {
        if self.max_cyclomatic < 1 {
            return Err("thresholds.max_cyclomatic must be >= 1".to_string());
        }
        if self.max_cognitive < 1 {
            return Err("thresholds.max_cognitive must be >= 1".to_string());
        }
        if self.max_nesting_depth < 1 {
            return Err("thresholds.max_nesting_depth must be >= 1".to_string());
        }
        if self.max_function_lines < 5 {
            return Err("thresholds.max_function_lines must be >= 5".to_string());
        }
        if self.min_clone_nodes < 10 {
            return Err("thresholds.min_clone_nodes must be >= 10".to_string());
        }
        Ok(())
    }
}

impl Default for SimplificationThresholds {
    fn default() -> Self {
        Self {
            max_cyclomatic: 15,
            max_cognitive: 20,
            max_nesting_depth: 4,
            max_function_lines: 80,
            min_clone_nodes: 25,
            max_god_nodes_added: 0,
            max_dead_symbols_added: 0,
        }
    }
}

/// Top-level deterministic gate verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerifyVerdict {
    Pass,
    SimplifyRecommended,
    Block,
}

impl VerifyVerdict {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::SimplifyRecommended => "simplify_recommended",
            Self::Block => "block",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CodebaseVerifyReport {
    pub schema_version: String,
    pub verdict: VerifyVerdict,
    pub change_scope_complete: bool,
    pub reasons: Vec<String>,
    pub thresholds: SimplificationThresholds,
    pub changed_files: Vec<String>,
    pub changed_symbols: Vec<String>,
    pub semantic_diff: VerifySemanticSummary,
    pub security_gates: VerifySecuritySummary,
    pub simplification: VerifySimplificationFindings,
    pub doc_claims: Option<VerifyDocClaimsSummary>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerifySemanticSummary {
    pub verdict: String,
    pub regression_score: f64,
    pub nodes_added: u64,
    pub nodes_removed: u64,
    pub edges_added: u64,
    pub edges_removed: u64,
    pub dangling_references: u64,
    pub new_unresolved_delta: i64,
    pub new_cycles: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifySecuritySummary {
    pub gates_passed: bool,
    pub assessment_complete: bool,
    pub changed_symbols: u64,
    pub critical_count: u64,
    pub warning_count: u64,
    pub info_count: u64,
    pub flags: Vec<VerifySecurityFlag>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifySecurityFlag {
    pub gate: String,
    pub severity: String,
    pub symbol: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifySimplificationFindings {
    pub complexity_findings: Vec<ComplexityFinding>,
    pub clone_groups: Vec<CloneGroup>,
    pub dead_symbols: Vec<DeadSymbolFinding>,
    pub dead_symbols_suppressed_unresolved: usize,
    pub god_node_delta: GodNodeDelta,
    pub files_skipped: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComplexityFinding {
    pub qualified_name: String,
    pub name: String,
    pub file: String,
    pub start_line: u32,
    pub end_line: u32,
    pub cyclomatic: usize,
    pub cognitive: usize,
    pub max_nesting: usize,
    pub line_count: usize,
    pub breached_metrics: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneGroup {
    pub fingerprint: String,
    pub node_count: usize,
    pub occurrences: Vec<CloneOccurrence>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneOccurrence {
    pub file: String,
    pub start_line: u32,
    pub end_line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeadSymbolFinding {
    pub qualified_name: String,
    pub name: String,
    pub kind: String,
    pub file: String,
    pub start_line: Option<u32>,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GodNodeDelta {
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifyDocClaimsSummary {
    pub total: usize,
    pub counts: BTreeMap<String, usize>,
    pub contradicted: Vec<VerifyDocClaimRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifyDocClaimRow {
    pub id: String,
    pub file: String,
    pub line: u64,
    pub kind: String,
    pub subject: String,
    pub expected: String,
    pub verdict: String,
}
