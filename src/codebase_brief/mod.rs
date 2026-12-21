//! `codebase_brief` — bounded, deterministic codebase brief (`codebase_brief_v1`)
//! for downstream specification and planning pipelines (`capture-intent`,
//! `plan:spec`).
//!
//! Pure read-only synthesis over a resolved + clustered `GraphStore` and its
//! `index_coverage.json` sidecar: zero LLM calls, zero network calls, zero
//! subprocesses, zero disk writes.

mod budget;
mod queries;
pub mod schema;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::graph_store::GraphStore;
use crate::indexer::coverage::{CoverageKind, CoverageReport};
use crate::prd_input::matching::{self, MatchedSymbol};
use crate::search;
use crate::wiki::{self, Page, PageKind, Symbol};

pub use schema::{
    BriefArchitecture, BriefCochange, BriefCommunity, BriefCoverageGap, BriefEdgeCounts,
    BriefEpistemicGaps, BriefFence, BriefFocus, BriefGodNode, BriefInventory, BriefLocation,
    BriefProcess, BriefProvenance, BriefSymbolHit, BriefSymbolRef, BriefUnresolvedSite,
    BriefWarning, CodebaseBrief, BRIEF_SCHEMA_VERSION, DEFAULT_MAX_BYTES, MAX_MAX_BYTES,
    MIN_MAX_BYTES,
};

const MAX_COMMUNITIES_INITIAL: usize = 24;
const MAX_PROCESSES_INITIAL: usize = 24;
const MAX_GOD_NODES_INITIAL: usize = 16;
const MAX_TOP_SYMBOLS_PER_PAGE: usize = 8;
const MAX_SOURCE_FILES_PER_PAGE: usize = 12;
const MAX_UNRESOLVED_SAMPLES: usize = 32;
const MAX_PARSE_INCOMPLETE_SAMPLES: usize = 32;
const MAX_COCHANGE_PARTNERS: usize = 24;

/// Options controlling brief construction.
#[derive(Debug, Clone)]
pub struct BuildOptions<'a> {
    /// Optional free-text intent / feature description to focus the brief on.
    pub intent: Option<&'a str>,
    /// Optional validated hex commit SHA. When `None`, read from `meta.json`
    /// beside `graph_path` if available.
    pub commit_sha: Option<String>,
    /// Graph directory path, used solely to locate optional read-only siblings
    /// (`meta.json`, `search_index`).
    pub graph_path: Option<&'a Path>,
    /// Hard UTF-8 byte ceiling for the canonical JSON representation of `brief`.
    pub max_bytes: usize,
}

/// Output of `build`: the structured brief, its canonical compact JSON bytes,
/// and the lowercase hex SHA-256 of those bytes.
#[derive(Debug, Clone)]
pub struct BuiltBrief {
    pub brief: CodebaseBrief,
    pub canonical_json: String,
    pub sha256: String,
}

/// Builds a bounded, canonical `CodebaseBrief` from `store` and `coverage`.
pub fn build(
    store: &GraphStore,
    coverage: &CoverageReport,
    opts: &BuildOptions<'_>,
) -> Result<BuiltBrief, String> {
    let budget_bytes = opts.max_bytes.clamp(MIN_MAX_BYTES, MAX_MAX_BYTES);
    let commit_sha = opts.commit_sha.clone().or_else(|| {
        opts.graph_path
            .and_then(Path::parent)
            .and_then(queries::read_meta_commit_sha)
    });

    let inventory = queries::collect_inventory(store, coverage.files_indexed)?;
    let wiki_export = wiki::export(store, coverage)?;
    let architecture = build_architecture(&wiki_export);
    let (focus, search_backend) = build_focus(store, opts.intent, opts.graph_path);
    let epistemic_gaps = build_epistemic_gaps(store, coverage, &inventory, &architecture)?;

    let mut brief = CodebaseBrief {
        schema_version: BRIEF_SCHEMA_VERSION.to_string(),
        provenance: BriefProvenance {
            commit_sha,
            search_backend: search_backend.to_string(),
            budget_bytes,
            truncated: false,
        },
        inventory,
        architecture,
        focus,
        epistemic_gaps,
    };

    let canonical_json = budget::enforce_budget(&mut brief, budget_bytes)?;
    let digest = Sha256::digest(canonical_json.as_bytes());
    let sha256 = hex_lower(&digest);

    Ok(BuiltBrief {
        brief,
        canonical_json,
        sha256,
    })
}

fn build_architecture(export: &wiki::Export) -> BriefArchitecture {
    let mut communities = Vec::new();
    let mut processes = Vec::new();
    let mut god_nodes = Vec::new();

    for page in export.skeleton.pages() {
        match page.kind {
            PageKind::Community => communities.push(community_from_page(page)),
            PageKind::Process => processes.push(process_from_page(page)),
            PageKind::GodNode => {
                if let Some(gn) = god_node_from_page(page) {
                    god_nodes.push(gn);
                }
            }
        }
    }

    // Highest-mass communities, deepest processes, and highest-degree god nodes
    // first, with deterministic id tie-breaker.
    communities.sort_by(|a, b| b.member_count.cmp(&a.member_count).then(a.id.cmp(&b.id)));
    processes.sort_by(|a, b| b.member_count.cmp(&a.member_count).then(a.id.cmp(&b.id)));
    god_nodes.sort_by(|a, b| {
        b.incident_edge_count
            .cmp(&a.incident_edge_count)
            .then(a.id.cmp(&b.id))
    });

    let communities_total = communities.len();
    let processes_total = processes.len();
    let god_nodes_total = god_nodes.len();
    communities.truncate(MAX_COMMUNITIES_INITIAL);
    processes.truncate(MAX_PROCESSES_INITIAL);
    god_nodes.truncate(MAX_GOD_NODES_INITIAL);

    BriefArchitecture {
        communities_total,
        communities,
        processes_total,
        processes,
        god_nodes_total,
        god_nodes,
        god_node_fence: export.report.god_node_fence.map(|f| BriefFence {
            q1_quarters: f.q1_quarters(),
            q3_quarters: f.q3_quarters(),
            limit_quarters: f.limit_quarters(),
        }),
    }
}

fn community_from_page(page: &Page) -> BriefCommunity {
    BriefCommunity {
        id: page.id.clone(),
        title: page.title.clone(),
        member_count: page.members.len(),
        source_files: page
            .source_files()
            .iter()
            .take(MAX_SOURCE_FILES_PER_PAGE)
            .cloned()
            .collect(),
        top_symbols: page
            .members
            .iter()
            .take(MAX_TOP_SYMBOLS_PER_PAGE)
            .map(symbol_ref)
            .collect(),
        cross_community_edges: page.cross_community_edges.clone(),
    }
}

fn process_from_page(page: &Page) -> BriefProcess {
    BriefProcess {
        id: page.id.clone(),
        title: page.title.clone(),
        member_count: page.members.len(),
        source_files: page
            .source_files()
            .iter()
            .take(MAX_SOURCE_FILES_PER_PAGE)
            .cloned()
            .collect(),
        top_symbols: page
            .members
            .iter()
            .take(MAX_TOP_SYMBOLS_PER_PAGE)
            .map(symbol_ref)
            .collect(),
    }
}

fn god_node_from_page(page: &Page) -> Option<BriefGodNode> {
    let sym = page.members.first()?;
    Some(BriefGodNode {
        id: sym.id.clone(),
        name: sym.name.clone(),
        kind: sym.kind.clone(),
        location: BriefLocation {
            file: sym.location.file().to_string(),
            line: sym.location.line(),
        },
        incident_edge_count: page.edges.len(),
        cross_community_edges: page.cross_community_edges.clone(),
    })
}

fn symbol_ref(sym: &Symbol) -> BriefSymbolRef {
    BriefSymbolRef {
        id: sym.id.clone(),
        name: sym.name.clone(),
        kind: sym.kind.clone(),
        location: BriefLocation {
            file: sym.location.file().to_string(),
            line: sym.location.line(),
        },
    }
}

fn build_focus(
    store: &GraphStore,
    intent: Option<&str>,
    graph_path: Option<&Path>,
) -> (BriefFocus, &'static str) {
    let Some(text) = intent.map(str::trim).filter(|s| !s.is_empty()) else {
        return (BriefFocus::default(), "none");
    };

    let search_index_dir = graph_path.and_then(search::resolve_search_index_dir);
    let backend = if search_index_dir.is_some() {
        "hybrid"
    } else {
        "substring_fallback"
    };

    let outcome = match matching::match_text(store, "", text, search_index_dir.as_deref()) {
        Ok(result) => result,
        Err(err) => {
            eprintln!("codebase brief: cannot verify references: {err}");
            return (BriefFocus::default(), backend);
        }
    };
    (focus_from_matches(store, &outcome), backend)
}

fn focus_from_matches(store: &GraphStore, outcome: &matching::MatchOutcome) -> BriefFocus {
    let targets: Vec<(String, String)> = outcome
        .matched
        .iter()
        .chain(outcome.candidates.iter())
        .map(|s| (s.label.clone(), s.qualified_name.clone()))
        .collect();
    let lines = queries::lookup_symbol_start_lines(store, &targets);

    let mut matched_symbols: Vec<BriefSymbolHit> = outcome
        .matched
        .iter()
        .map(|s| symbol_hit(s, &lines))
        .collect();
    let mut candidate_symbols: Vec<BriefSymbolHit> = outcome
        .candidates
        .iter()
        .map(|s| symbol_hit(s, &lines))
        .collect();
    sort_hits(&mut matched_symbols);
    sort_hits(&mut candidate_symbols);

    let mut impacted_communities =
        matching::dedup_keys(&outcome.matched, |s| s.community_id.clone());
    impacted_communities.sort();
    let mut impacted_processes = matching::impacted_processes_from_symbols(&outcome.matched);
    impacted_processes.sort();

    let matched_files: BTreeSet<String> = outcome
        .matched
        .iter()
        .filter(|s| !s.file_path.is_empty())
        .map(|s| s.file_path.clone())
        .collect();
    let mut cochange_partners = queries::collect_cochange_partners(store, &matched_files);
    let cochange_total = cochange_partners.len();
    cochange_partners.truncate(MAX_COCHANGE_PARTNERS);

    BriefFocus {
        intent_present: true,
        matched_total: matched_symbols.len(),
        matched_symbols,
        candidate_total: candidate_symbols.len(),
        candidate_symbols,
        impacted_communities,
        impacted_processes,
        cochange_total,
        cochange_partners,
    }
}

fn symbol_hit(sym: &MatchedSymbol, lines: &BTreeMap<String, u32>) -> BriefSymbolHit {
    BriefSymbolHit {
        qualified_name: sym.qualified_name.clone(),
        name: sym.name.clone(),
        kind: sym.label.clone(),
        file: sym.file_path.clone(),
        line: lines.get(&sym.qualified_name).copied(),
        match_mode: sym.match_mode.as_str().to_string(),
        confidence: sym.confidence,
        community_id: sym.community_id.clone(),
        calls_count: sym.calls.len(),
        called_by_count: sym.called_by.len(),
    }
}

fn sort_hits(hits: &mut [BriefSymbolHit]) {
    hits.sort_by(|a, b| {
        mode_order(&b.match_mode)
            .cmp(&mode_order(&a.match_mode))
            .then(b.confidence.total_cmp(&a.confidence))
            .then(a.qualified_name.cmp(&b.qualified_name))
    });
}

fn mode_order(mode: &str) -> u8 {
    match mode {
        "verbatim" => 2,
        "exact_name" => 1,
        _ => 0,
    }
}

fn build_epistemic_gaps(
    store: &GraphStore,
    coverage: &CoverageReport,
    inventory: &BriefInventory,
    architecture: &BriefArchitecture,
) -> Result<BriefEpistemicGaps, String> {
    let parse_incomplete_count = coverage.files.len();
    let parse_incomplete_files = coverage
        .files
        .iter()
        .take(MAX_PARSE_INCOMPLETE_SAMPLES)
        .map(|(file, cov)| BriefCoverageGap {
            file: file.clone(),
            kind: coverage_kind_str(cov.kind).to_string(),
            detail: cov.detail.clone(),
        })
        .collect();
    let unresolved_samples = queries::collect_unresolved_samples(store, MAX_UNRESOLVED_SAMPLES)?;

    let mut warnings = Vec::new();
    if architecture.communities_total == 0 {
        warnings.push(BriefWarning {
            code: "no_community".to_string(),
            message: "graph holds no community; run cluster_graph (or analyze_codebase) \
                      for full architecture grouping"
                .to_string(),
        });
    }

    Ok(BriefEpistemicGaps {
        parse_incomplete_count,
        parse_incomplete_files,
        unresolved_call_sites_count: inventory.edge_counts.unresolved_call_sites,
        unresolved_samples,
        pruned_directories: coverage.pruned_dirs.clone(),
        no_extraction_by_extension: coverage.no_extraction.clone(),
        warnings,
    })
}

fn coverage_kind_str(kind: CoverageKind) -> &'static str {
    match kind {
        CoverageKind::ParsePartial => "parse_partial",
        CoverageKind::Skipped => "skipped",
        CoverageKind::Quarantined => "quarantined",
        CoverageKind::OutsideBuildTargets => "outside_build_targets",
        CoverageKind::UnlinkedFile => "unlinked_file",
        CoverageKind::FeatureGated => "feature_gated",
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
mod tests;
