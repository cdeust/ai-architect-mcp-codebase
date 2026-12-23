use std::collections::HashMap;

use crate::epistemic::Boundary;
use crate::graph_store::GraphStore;

use super::impact_facts::{Dependents, ImpactFacts};
use super::{impact_reasons, impact_sites};

/// A reverse-dependency edge endpoint, carried as a re-queryable handle
/// (id + qualified_name + label) rather than a flattened name string, so a
/// consumer can keep traversing the graph through MCP from this node instead
/// of receiving a terminal summary.
/// source: anti-flattening principle — `get_impact` must hand back traversal
/// handles, not a dead-end digest (the caller continues via get_symbol /
/// get_context / query_graph on `id`).
pub struct ImpactNode {
    pub id: String,
    pub qualified_name: String,
    pub label: String,
    /// Confidence of the reverse-dependency edge connecting this dependent to
    /// the target: the stored `confidence` edge property when present, else the
    /// per-relation-type floor (`epistemic::relation_confidence_floor`). A value
    /// < 1.0 means this dependency was resolved heuristically and may be wrong.
    pub confidence: f64,
    /// For a caller: `production`, `test`, `bench`, `example`, `proof` or
    /// `unknown` (issue #354, see `impact_context`); empty for every other
    /// section, which is not classified.
    pub context: String,
}

pub struct ImpactResult {
    pub communities: Vec<String>,
    pub processes: Vec<String>,
    /// Reverse `Calls` — functions/methods that call the target.
    pub callers: Vec<ImpactNode>,
    /// Reverse `Imports` — files/modules that import the target.
    pub importers: Vec<ImpactNode>,
    /// Reverse `Uses` — symbols that use the target type.
    pub users: Vec<ImpactNode>,
    /// Reverse `Implements` — types that implement the target trait.
    pub implementors: Vec<ImpactNode>,
    /// Reverse `References` — non-code files (Markdown docs, shell scripts)
    /// that point at the target file (issue #205). File→file, no symbol
    /// resolution; kept as its own section (not folded into `importers`,
    /// which is code-dependency-only) so a caller can see the code/reference
    /// split explicitly.
    pub references: Vec<ImpactNode>,
    /// Whether the captured dependent set is exhaustive (`Exact`) or a lower
    /// bound on true impact (`LowerBound`) — see `epistemic` module.
    pub epistemic: Boundary,
    /// Human-readable carriers of epistemic uncertainty (empty when `Exact`).
    pub epistemic_reasons: Vec<String>,
    /// Count of unresolved `CallSite` nodes (`is_resolved = false`) whose
    /// `callee_name` names this target by its bare identifier but were never
    /// linked to a `Calls` edge. Structured twin of the prose carrier
    /// `unresolved_callsite_reason` folds into `epistemic_reasons`: an empty
    /// `callers` list with this field > 0 means "N call sites name the
    /// target and none resolved", which is a materially different finding
    /// from "this symbol has no callers" (`callers` empty AND this field
    /// == 0) — the two were indistinguishable to a caller before this field
    /// existed. source: issue #283 (a).
    pub unresolved_callsites_naming_target: u64,
    /// Of `unresolved_callsites_naming_target`, how many are attributed
    /// "outside the compiled Cargo targets" — a file the LSP pass proved sits
    /// outside every target `cargo metadata` reports, so the language server
    /// never had a chance to resolve them (`lsp_resolver::pass`,
    /// `indexer::cargo_targets::TargetMap`). 0 on a graph indexed before this
    /// lot (no `CallSite.unresolved_reason` column) — see
    /// `impact_reasons::unresolved_callsite_attribution`. source: issue #284
    /// (lot 5, the `get_impact` half — the LSP-pass half is `lsp_resolve`).
    pub unresolved_callsites_outside_targets: u64,
    /// The files of those outside-target sites, sorted, one entry per file.
    /// Empty when `unresolved_callsites_outside_targets` is 0. Issue #318.
    pub unresolved_callsite_outside_target_files: Vec<String>,
    /// Of `unresolved_callsites_naming_target`, how many were left open on
    /// purpose: every candidate for the callee is a twin of one item under
    /// exclusive `#[cfg]` gates and the default build does not choose one
    /// (`CallSite.unresolved_reason = cfg_twins`). 0 on a graph without the
    /// column. Issue #353.
    pub unresolved_callsites_cfg_twins: u64,
    /// `unresolved_callsites_naming_target` split by the reason each site
    /// carries (issue #393); a site with no recorded reason counts as
    /// `not_recorded`, and the values sum to that count.
    pub unresolved_callsites_by_reason: std::collections::BTreeMap<String, u64>,
    /// Open call sites with this target's bare name that are NOT counted in
    /// `unresolved_callsites_naming_target` because their spelling names another
    /// owner: a path to another type (`Vec::new`, `io::BufWriter::new` for
    /// `TaskSet::new`) or a receiver hint of another type. Only a Rust method of
    /// a struct or enum of the repository is filtered; a site with an unknown
    /// receiver is kept. Issue #392.
    pub unresolved_callsites_excluded_other_owner: u64,
    /// Where the sites of `unresolved_callsites_naming_target` are (id, file,
    /// line, spelling, reason), by file then line: what the agent reads
    /// when `callers` is incomplete. On a graph without the `unresolved_reason`
    /// column every site carries `not_recorded`. Issue #445.
    pub unresolved_callsites: Vec<impact_sites::UnresolvedSite>,
    /// The twins of the target, itself included, with their gate and whether the
    /// default build compiles them; empty when the target is not a twin.
    /// Issue #353.
    pub cfg_twins: Vec<crate::graph_store::TwinRow>,
    /// Where the callers' `context` comes from: `cargo+source`, `source_only`,
    /// or `absent` (a graph without code-context columns: every caller is
    /// `unknown`). Issue #354.
    pub code_context_basis: &'static str,
}

// ---------------------------------------------------------------------------
// get_impact — blast radius for a symbol
// source: stages/stage-3c.md §5 get_impact
// ---------------------------------------------------------------------------

///
/// The answer is a set of re-queryable handles, not a digest: the caller keeps
/// walking the graph from them. Doc and script cross-references (issue #205)
/// stay apart from `importers`: they are file-level References_File_File edges,
/// not a code dependency.
pub fn get_impact(store: &GraphStore, qualified_name: &str) -> Result<ImpactResult, String> {
    let mut facts = ImpactFacts::load(store, &[qualified_name.to_string()]);
    let dependents = facts.take_dependents(qualified_name);
    let trust = epistemics(&facts, qualified_name, &dependents);
    let attribution = trust.attribution;
    Ok(ImpactResult {
        communities: facts.communities(qualified_name),
        processes: facts.processes(qualified_name),
        callers: dependents.callers,
        importers: dependents.importers,
        users: dependents.users,
        implementors: dependents.implementors,
        references: dependents.references,
        epistemic: trust.boundary,
        epistemic_reasons: trust.reasons,
        unresolved_callsites_naming_target: attribution.total,
        unresolved_callsites_outside_targets: attribution.outside_targets,
        unresolved_callsite_outside_target_files: attribution.outside_target_files,
        unresolved_callsites_cfg_twins: attribution.cfg_twins,
        unresolved_callsites_by_reason: attribution.by_reason,
        unresolved_callsites_excluded_other_owner: attribution.excluded_other_owner,
        unresolved_callsites: impact_sites::listed_sites(&attribution.kept),
        cfg_twins: trust.twins,
        code_context_basis: facts.code_context_basis,
    })
}

/// What `detect_changes` needs of one changed symbol's impact.
pub struct ImpactDigest {
    pub communities: Vec<String>,
    pub processes: Vec<String>,
    /// The confidence of each code dependent's edge.
    pub confidences: Vec<f64>,
    pub epistemic: Boundary,
    pub epistemic_reasons: Vec<String>,
}

/// The digest of every symbol of `names`, by name, from one read of the graph
/// whatever their number: the same facts and rules as [`get_impact`].
pub fn impact_digests(store: &GraphStore, names: &[String]) -> HashMap<String, ImpactDigest> {
    let mut facts = ImpactFacts::load(store, names);
    let mut digests = HashMap::with_capacity(names.len());
    for name in names {
        if digests.contains_key(name) {
            continue;
        }
        let dependents = facts.take_dependents(name);
        let trust = epistemics(&facts, name, &dependents);
        let code = [
            &dependents.callers,
            &dependents.importers,
            &dependents.users,
            &dependents.implementors,
        ];
        let digest = ImpactDigest {
            communities: facts.communities(name),
            processes: facts.processes(name),
            confidences: code.into_iter().flatten().map(|n| n.confidence).collect(),
            epistemic: trust.boundary,
            epistemic_reasons: trust.reasons,
        };
        digests.insert(name.clone(), digest);
    }
    digests
}

/// What `get_impact` knows about how far its answer can be trusted, and the
/// twins of the target (issue #353).
struct Epistemics<'f> {
    attribution: impact_reasons::UnresolvedCallsiteAttribution<'f>,
    reasons: Vec<String>,
    boundary: Boundary,
    twins: Vec<crate::graph_store::TwinRow>,
}

/// Resolves the epistemic boundary of a target: the attribution of the open call
/// sites that name it, the prose reasons built from it (plus dynamic-dispatch,
/// heuristic-edge and file-fan-in carriers) and the resulting `Boundary`. The
/// attribution is computed once and read by every surface, so the prose and the
/// structured counts can never disagree.
///
/// A target that has a twin under another gate is never `Exact`: the dependents
/// are those of THIS twin, and a caller that names the item without a gate is
/// recorded on a twin only when the default build decides which one it reaches.
fn epistemics<'f>(
    facts: &'f ImpactFacts<'_>,
    target: &str,
    dependents: &Dependents,
) -> Epistemics<'f> {
    let attribution = impact_reasons::unresolved_callsite_attribution(facts, target);
    let mut reasons =
        impact_reasons::build_epistemic_reasons(facts, target, &attribution, dependents);
    let twins = facts.twins(target);
    reasons.extend(impact_reasons::cfg_twin_reason(&twins, &attribution));
    let boundary = match reasons.is_empty() {
        true => Boundary::Exact,
        false => Boundary::LowerBound,
    };
    Epistemics {
        attribution,
        reasons,
        boundary,
        twins,
    }
}

#[cfg(test)]
#[path = "impact_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "impact_outside_targets_tests.rs"]
mod outside_targets_tests;

#[cfg(test)]
#[path = "impact_sites_tests.rs"]
mod sites_tests;
