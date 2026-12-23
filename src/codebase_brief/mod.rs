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
    BriefProcess, BriefProvenance, BriefSymbolHit, BriefSymbolRef, BriefTerm, BriefUnresolvedSite,
    BriefWarning, CodebaseBrief, BRIEF_SCHEMA_VERSION, DEFAULT_MAX_BYTES,
};

/// How many of its symbols, files and neighbours a community, a process or a god node shows. A display sample:
/// each has its total beside it, and `export_wiki_skeleton` writes every page whole.
const PAGE_SAMPLE: usize = 8;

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
    /// Hard UTF-8 byte ceiling for the canonical JSON representation of `brief`:
    /// the only bound of its lists. One that cannot hold the counts is an error.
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
    let budget_bytes = opts.max_bytes;
    let commit_sha = opts.commit_sha.clone().or_else(|| {
        opts.graph_path
            .and_then(Path::parent)
            .and_then(queries::read_meta_commit_sha)
    });

    let inventory = queries::collect_inventory(store, coverage.files_indexed)?;
    let wiki_export = wiki::export(store, coverage)?;
    let architecture = build_architecture(&wiki_export);
    let (focus, search_backend) = build_focus(store, opts.intent, opts.graph_path)?;
    let mut epistemic_gaps = build_epistemic_gaps(coverage, &inventory, &architecture);
    epistemic_gaps.unresolved_samples = queries::collect_unresolved_samples(store, budget_bytes)?;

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
        source_files_total: page.source_files().len(),
        source_files: sample(page.source_files(), String::clone),
        top_symbols: sample(&page.members, symbol_ref),
        cross_community_total: page.cross_community_edges.len(),
        cross_community_edges: strongest(&page.cross_community_edges),
    }
}

fn process_from_page(page: &Page) -> BriefProcess {
    BriefProcess {
        id: page.id.clone(),
        title: page.title.clone(),
        member_count: page.members.len(),
        source_files_total: page.source_files().len(),
        source_files: sample(page.source_files(), String::clone),
        top_symbols: sample(&page.members, symbol_ref),
    }
}

fn sample<T, U>(items: &[T], show: impl Fn(&T) -> U) -> Vec<U> {
    items.iter().take(PAGE_SAMPLE).map(show).collect()
}

/// The communities that share the most edges with the page.
fn strongest(edges: &BTreeMap<String, u64>) -> BTreeMap<String, u64> {
    let mut edges: Vec<(&String, &u64)> = edges.iter().collect();
    edges.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    let edges = edges.into_iter().take(PAGE_SAMPLE);
    edges.map(|(id, count)| (id.clone(), *count)).collect()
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
        cross_community_total: page.cross_community_edges.len(),
        cross_community_edges: strongest(&page.cross_community_edges),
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
) -> Result<(BriefFocus, &'static str), String> {
    let Some(text) = intent.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok((BriefFocus::default(), "none"));
    };

    let search_index_dir = graph_path.and_then(search::resolve_search_index_dir);
    let backend = if search_index_dir.is_some() {
        "hybrid"
    } else {
        "substring_fallback"
    };

    let outcome = matching::match_text(store, "", text, search_index_dir.as_deref())?;
    Ok((focus_from_matches(store, &outcome)?, backend))
}

fn focus_from_matches(
    store: &GraphStore,
    outcome: &matching::MatchOutcome,
) -> Result<BriefFocus, String> {
    let targets = outcome.matched.iter().chain(&outcome.candidates);
    let targets = targets.map(|s| (s.label.as_str(), s.qualified_name.as_str()));
    let lines = queries::lookup_symbol_start_lines(store, targets)?;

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
    let cochange_partners = queries::collect_cochange_partners(store, &matched_files)?;
    let terms = outcome.terms.iter().map(|t| BriefTerm {
        term: t.term.clone(),
        listed: t.listed,
        total: t.total,
    });

    Ok(BriefFocus {
        intent_present: true,
        matched_total: matched_symbols.len(),
        matched_symbols,
        candidate_total: candidate_symbols.len(),
        candidate_symbols,
        candidate_terms_total: outcome.terms.len(),
        candidate_terms: terms.collect(),
        impacted_communities_total: impacted_communities.len(),
        impacted_communities,
        impacted_processes_total: impacted_processes.len(),
        impacted_processes,
        cochange_total: cochange_partners.len(),
        cochange_partners,
    })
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

/// The gaps, but for the unresolved call sites.
fn build_epistemic_gaps(
    coverage: &CoverageReport,
    inventory: &BriefInventory,
    architecture: &BriefArchitecture,
) -> BriefEpistemicGaps {
    let parse_incomplete_count = coverage.files.len();
    let parse_incomplete_files = coverage
        .files
        .iter()
        .map(|(file, cov)| BriefCoverageGap {
            file: file.clone(),
            kind: coverage_kind_str(cov.kind).to_string(),
            detail: cov.detail.clone(),
        })
        .collect();

    let mut warnings = Vec::new();
    if architecture.communities_total == 0 {
        warnings.push(BriefWarning {
            code: "no_community".to_string(),
            message: "graph holds no community; run cluster_graph (or analyze_codebase) \
                      for full architecture grouping"
                .to_string(),
        });
    }

    let no_extraction = coverage.no_extraction.clone();
    BriefEpistemicGaps {
        parse_incomplete_count,
        parse_incomplete_files,
        unresolved_call_sites_count: inventory.edge_counts.unresolved_call_sites,
        unresolved_samples: Vec::new(),
        pruned_directories_total: coverage.pruned_dirs.len(),
        pruned_directories: coverage.pruned_dirs.clone(),
        no_extraction_total: no_extraction.as_ref().map(BTreeMap::len),
        no_extraction_by_extension: no_extraction,
        warnings,
    }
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
