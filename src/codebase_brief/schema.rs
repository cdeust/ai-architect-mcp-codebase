//! Serializable schema for `codebase_brief_v1` (`ai-architect.codebase-brief/1`).
//!
//! Pure data types with deterministic ordering (`BTreeMap` maps, canonically
//! sorted `Vec` lists) so the same graph and inputs always produce
//! byte-identical canonical JSON and identical SHA-256 digests.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Embedded schema identifier. Bump on breaking shape changes.
pub const BRIEF_SCHEMA_VERSION: &str = "ai-architect.codebase-brief/1";

/// Default UTF-8 byte budget for the serialized `brief` payload.
pub const DEFAULT_MAX_BYTES: usize = 32 * 1024;
/// Minimum accepted UTF-8 byte budget.
pub const MIN_MAX_BYTES: usize = 4 * 1024;
/// Maximum accepted UTF-8 byte budget.
pub const MAX_MAX_BYTES: usize = 128 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CodebaseBrief {
    pub schema_version: String,
    pub provenance: BriefProvenance,
    pub inventory: BriefInventory,
    pub architecture: BriefArchitecture,
    pub focus: BriefFocus,
    pub epistemic_gaps: BriefEpistemicGaps,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefProvenance {
    pub commit_sha: Option<String>,
    pub search_backend: String,
    pub budget_bytes: usize,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefInventory {
    pub files_indexed: u64,
    pub node_counts: BTreeMap<String, u64>,
    pub edge_counts: BriefEdgeCounts,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefEdgeCounts {
    pub calls: u64,
    pub imports: u64,
    pub defines: u64,
    pub file_changes_with: u64,
    pub unresolved_call_sites: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefArchitecture {
    pub communities_total: usize,
    pub communities: Vec<BriefCommunity>,
    pub processes_total: usize,
    pub processes: Vec<BriefProcess>,
    pub god_nodes_total: usize,
    pub god_nodes: Vec<BriefGodNode>,
    pub god_node_fence: Option<BriefFence>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefLocation {
    pub file: String,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefSymbolRef {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub location: BriefLocation,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefCommunity {
    pub id: String,
    pub title: String,
    pub member_count: usize,
    pub source_files: Vec<String>,
    pub top_symbols: Vec<BriefSymbolRef>,
    pub cross_community_edges: BTreeMap<String, u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefProcess {
    pub id: String,
    pub title: String,
    pub member_count: usize,
    pub source_files: Vec<String>,
    pub top_symbols: Vec<BriefSymbolRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefGodNode {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub location: BriefLocation,
    pub incident_edge_count: usize,
    pub cross_community_edges: BTreeMap<String, u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefFence {
    pub q1_quarters: u64,
    pub q3_quarters: u64,
    pub limit_quarters: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BriefFocus {
    pub intent_present: bool,
    pub matched_total: usize,
    pub matched_symbols: Vec<BriefSymbolHit>,
    pub candidate_total: usize,
    pub candidate_symbols: Vec<BriefSymbolHit>,
    pub impacted_communities: Vec<String>,
    pub impacted_processes: Vec<String>,
    pub cochange_total: usize,
    pub cochange_partners: Vec<BriefCochange>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BriefSymbolHit {
    pub qualified_name: String,
    pub name: String,
    pub kind: String,
    pub file: String,
    pub line: Option<u32>,
    pub match_mode: String,
    pub confidence: f64,
    pub community_id: Option<String>,
    pub calls_count: usize,
    pub called_by_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefCochange {
    pub file: String,
    pub partner: String,
    pub cochange_count: i64,
    pub coupling: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefEpistemicGaps {
    pub parse_incomplete_count: usize,
    pub parse_incomplete_files: Vec<BriefCoverageGap>,
    pub unresolved_call_sites_count: u64,
    pub unresolved_samples: Vec<BriefUnresolvedSite>,
    pub pruned_directories: BTreeMap<String, String>,
    pub no_extraction_by_extension: Option<BTreeMap<String, u64>>,
    pub warnings: Vec<BriefWarning>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefCoverageGap {
    pub file: String,
    pub kind: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefUnresolvedSite {
    pub file: String,
    pub line: u32,
    pub callee: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefWarning {
    pub code: String,
    pub message: String,
}
