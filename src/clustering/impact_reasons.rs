// clustering::impact_reasons — epistemic-boundary reason building, plus the
// attribution of the open call sites that name a target.

use crate::epistemic;
use crate::graph_store::{cypher_str, GraphStore, NODE_CALL_SITE};
use crate::language_provider::extract_file_prefix_or_self;

use super::impact_facts::{bare_name, Dependents, ImpactFacts};
use super::impact_sites::{names_a_callee, SiteGroup};

/// Everything `get_impact` needs about the unresolved `CallSite` nodes that
/// name a target by its bare identifier: the total (issue #283 (a)) and, when
/// the graph's `CallSite.unresolved_reason` column exists (issue #284, lot
/// 5), how many of them — and which files — are attributed "outside the
/// compiled Cargo targets".
pub(super) struct UnresolvedCallsiteAttribution<'f> {
    pub(super) total: u64,
    pub(super) outside_targets: u64,
    pub(super) outside_target_files: Vec<String>,
    /// Sites left open because the callee is a set of `#[cfg]` twins (issue #353).
    pub(super) cfg_twins: u64,
    /// Every site of `total` by its recorded reason (issue #393).
    pub(super) by_reason: std::collections::BTreeMap<String, u64>,
    /// Open sites with the target's bare name that the count leaves out because
    /// their spelling names another owner (`Vec::new` for `TaskSet::new`, issue
    /// #392). Not part of `total`.
    pub(super) excluded_other_owner: u64,
    /// The sites of `total` (`impact_sites::listed_sites` writes them out).
    pub(super) kept: Vec<&'f SiteGroup>,
}

/// Attributes the unresolved `CallSite` nodes that name `target`: the evidence `resolve_calls`
/// (src/resolver/calls.rs) would have consumed had resolution succeeded, for every language and every reason
/// resolution can fail. The sites that provably name another owner are left out and counted (issue #392); how many
/// sit outside the compiled Cargo targets, and in which files, comes from the reason
/// `lsp_resolver::pass::LspPass::mark_resolved` writes (issue #284). A graph from before a column has it empty:
/// every site is then `not_recorded` and none is left out.
pub(super) fn unresolved_callsite_attribution<'f>(
    facts: &'f ImpactFacts<'_>,
    target: &str,
) -> UnresolvedCallsiteAttribution<'f> {
    let naming = facts.open_sites.naming(&bare_name(target));
    let filter = match naming.is_empty() {
        true => None,
        false => facts.other_owner_filter(target),
    };
    let another = |group: &&SiteGroup| filter.as_ref().is_some_and(|f| f.excludes(group));
    let (excluded, kept): (Vec<&SiteGroup>, Vec<&SiteGroup>) = naming.iter().partition(another);
    let count = |groups: &[&SiteGroup]| groups.iter().map(|g| g.sites.len() as u64).sum::<u64>();
    let left_open_as = |reason: &str| {
        let groups = kept.iter().filter(|group| group.reason == reason);
        groups.copied().collect::<Vec<&SiteGroup>>()
    };
    let outside = left_open_as(crate::graph_store::CALLSITE_UNRESOLVED_REASON_OUTSIDE_TARGETS);
    let outside_files: std::collections::BTreeSet<String> = outside
        .iter()
        .flat_map(|group| &group.sites)
        .map(|(id, _)| extract_file_prefix_or_self(id))
        .collect();
    let mut by_reason = std::collections::BTreeMap::new();
    for group in &kept {
        let reason = crate::graph_store::callsite_reasons::reason_or_not_recorded(&group.reason);
        *by_reason.entry(reason).or_insert(0) += group.sites.len() as u64;
    }
    UnresolvedCallsiteAttribution {
        total: count(&kept),
        outside_targets: count(&outside),
        outside_target_files: outside_files.into_iter().collect(),
        cfg_twins: count(&left_open_as(
            crate::graph_store::CALLSITE_UNRESOLVED_REASON_CFG_TWINS,
        )),
        by_reason,
        excluded_other_owner: count(&excluded),
        kept,
    }
}

/// A read-only `query_graph` statement that lists the unresolved call sites
/// naming `qualified_name` that are attributed outside every compiled Cargo
/// target: the sites `unresolved_callsites_outside_targets` counts (issue
/// #318). `#[cfg]` gates are stripped before the bare name is taken, as for the
/// count.
pub fn outside_target_sites_query(qualified_name: &str) -> String {
    let reason = cypher_str(crate::graph_store::CALLSITE_UNRESOLVED_REASON_OUTSIDE_TARGETS);
    format!(
        "MATCH (cs:{NODE_CALL_SITE}) WHERE {} AND cs.unresolved_reason = {reason} \
         RETURN cs.id ORDER BY cs.id",
        names_a_callee(&bare_name(qualified_name))
    )
}

/// Assembles the epistemic-boundary reasons for a `get_impact` result:
/// dynamic-dispatch surface, heuristically-resolved edges, unresolved call
/// sites naming the target, and (issue #205) unindexed markdown/shell
/// references. An empty result means `Boundary::Exact`.
///
/// Epistemic boundary: the dependent set is a LOWER BOUND on true impact when
/// (a) the target is a dynamic-dispatch surface (calls through the
/// interface/trait bind to an implementor at runtime and are not
/// exhaustively static), (b) any contributing edge was resolved
/// heuristically (confidence < 1.0), (c) the graph holds unresolved
/// `CallSite` nodes that name the target by its bare identifier but were
/// never resolved into a `Calls`/`Uses` edge (resolution failed — static or
/// LSP — for any reason: dynamic dispatch, a resolver gap, a timeout, an
/// unsupported language tier, or a file outside the compiled Cargo targets —
/// issue #284), or (d) the target is a File with zero inbound references in a
/// graph that predates reference-edge indexing. Otherwise it is exact.
/// source: epistemic module contract.
///
/// `attribution` is the count/split `get_impact` already computed (via
/// `unresolved_callsite_attribution`) for the structured `ImpactResult`
/// fields — passed in rather than recomputed, so the prose reason and the
/// structured counts can never drift apart.
pub(super) fn build_epistemic_reasons(
    facts: &ImpactFacts<'_>,
    target: &str,
    attribution: &UnresolvedCallsiteAttribution<'_>,
    deps: &Dependents,
) -> Vec<String> {
    let mut reasons = Vec::new();

    if let Some(reason) = dynamic_dispatch_reason(facts, target, deps.implementors.len()) {
        reasons.push(reason);
    }
    if let Some(reason) = heuristic_edge_reason(deps) {
        reasons.push(reason);
    }
    if let Some(reason) = unresolved_callsite_reason(attribution) {
        reasons.push(reason);
    }
    // File-level fan-in honesty (issue #205): when the target is itself a
    // File and this graph contains markdown/shell files but zero
    // References_File_File edges anywhere, code-only fan-in over it is a
    // lower bound — either the graph predates reference-edge indexing, or
    // (much less likely on a doc/script-heavy repo) these files are
    // genuinely unreferenced. This graph cannot tell those two cases apart,
    // so it is reported rather than silently assumed complete.
    if deps.references.is_empty() && facts.is_file(target) {
        reasons.extend(facts.reference_gap());
    }

    reasons
}

/// `Some(reason)` when the target resolves to a dynamic-dispatch surface
/// (trait/interface) — see `build_epistemic_reasons` doc for the argument.
fn dynamic_dispatch_reason(
    facts: &ImpactFacts<'_>,
    target: &str,
    implementors: usize,
) -> Option<String> {
    let label = facts.symbol_label(target)?;
    if !epistemic::is_dynamic_dispatch_surface(label) {
        return None;
    }
    Some(format!(
        "target is a {label} (dynamic-dispatch surface): call sites that \
         invoke it polymorphically are not exhaustively captured by static \
         resolution; the {implementors} implementor(s) and direct callers shown are a \
         lower bound"
    ))
}

/// `Some(reason)` when any reverse-dependency edge was resolved below full
/// confidence — see `build_epistemic_reasons` doc for the argument.
fn heuristic_edge_reason(deps: &Dependents) -> Option<String> {
    let heuristic_count = deps
        .callers
        .iter()
        .chain(deps.importers.iter())
        .chain(deps.users.iter())
        .chain(deps.implementors.iter())
        .chain(deps.references.iter())
        .filter(|n| epistemic::is_heuristic_edge(n.confidence))
        .count();
    if heuristic_count == 0 {
        return None;
    }
    Some(format!(
        "{heuristic_count} reverse-dependency edge(s) were resolved \
         heuristically (confidence < 1.0) and may be incomplete or incorrect"
    ))
}

/// `Some(reason)` when the graph holds unresolved `CallSite` nodes naming the
/// target — see `build_epistemic_reasons` doc for the argument. Takes the
/// already-computed attribution (see that function's doc); does not query.
///
/// Issue #284 (lot 5): when any of the unresolved sites are attributed
/// "outside the compiled Cargo targets", names the count and the file(s) —
/// the distinction between "this resolver has a gap" and "this file was
/// never in the language server's crate graph to begin with, so no resolver
/// gap explains it".
fn unresolved_callsite_reason(attribution: &UnresolvedCallsiteAttribution<'_>) -> Option<String> {
    if attribution.total == 0 {
        return None;
    }
    let mut reason = format!(
        "{n} unresolved call site(s) name this symbol — {n} `CallSite` node(s) in the graph \
         reference it by name but were never resolved to a Calls edge; the reported callers \
         are a lower bound",
        n = attribution.total
    );
    if attribution.outside_targets > 0 {
        reason.push_str(&format!(
            "; {out} of them sit in files outside the compiled Cargo targets ({files}) — \
             unresolvable by the language server; static receiver binding may still resolve \
             them",
            out = attribution.outside_targets,
            files = attribution.outside_target_files.join(", ")
        ));
    }
    if attribution.excluded_other_owner > 0 {
        reason.push_str(&format!(
            "; {out} more open call site(s) with the same bare name were left out because \
             their path or receiver names another type",
            out = attribution.excluded_other_owner
        ));
    }
    Some(reason)
}

/// `Some(reason)` when the target is one of several twins of one item under
/// exclusive `#[cfg]` gates (issue #353): what each twin is under the default
/// build, and how many call sites naming the item were left open because the
/// build does not choose one. Takes the twins and the attribution `get_impact`
/// already computed; does not query.
pub(super) fn cfg_twin_reason(
    twins: &[crate::graph_store::TwinRow],
    attribution: &UnresolvedCallsiteAttribution<'_>,
) -> Option<String> {
    if twins.len() < 2 {
        return None;
    }
    let listing: Vec<String> = twins
        .iter()
        .map(|t| format!("cfg({}) is {}", t.cfg_gate, t.cfg_active))
        .collect();
    let mut reason = format!(
        "target is one of {n} twins of one item under exclusive #[cfg] gates ({listing}) under \
         the default build; a caller that names the item without a gate reaches whichever twin the \
         build compiles, and is recorded on that twin only when the default build decides it",
        n = twins.len(),
        listing = listing.join("; ")
    );
    if attribution.cfg_twins > 0 {
        reason.push_str(&format!(
            "; {open} call site(s) naming the item were left unresolved because the default \
             build does not decide which twin they reach",
            open = attribution.cfg_twins
        ));
    }
    Some(reason)
}

/// See the call site in `build_epistemic_reasons` for the honesty argument.
/// Returns `None` when there are no markdown/shell files in the graph at all
/// (nothing to be blind to) or when at least one `References_File_File` edge
/// exists anywhere (this graph WAS built with reference-edge indexing).
pub(super) fn missing_reference_indexing_reason(store: &GraphStore) -> Option<String> {
    let doc_script_count = store
        .execute_query(
            "MATCH (f:File) WHERE f.id ENDS WITH '.md' OR f.id ENDS WITH '.markdown' \
             OR f.id ENDS WITH '.mdx' OR f.id ENDS WITH '.sh' OR f.id ENDS WITH '.bash' \
             RETURN count(f)",
        )
        .ok()
        .and_then(|qr| {
            qr.rows
                .first()
                .and_then(|r| r.first())
                .and_then(|c| c.parse::<i64>().ok())
        })
        .unwrap_or(0);
    if doc_script_count == 0 {
        return None;
    }
    let has_reference_edges = store
        .execute_query("MATCH (:File)-[r:References_File_File]->(:File) RETURN r LIMIT 1")
        .map(|qr| !qr.rows.is_empty())
        .unwrap_or(false);
    if has_reference_edges {
        return None;
    }
    Some(format!(
        "{doc_script_count} markdown/shell file(s) exist in this graph but it \
         contains zero References_File_File edges — either this graph predates \
         reference-edge indexing (issue #205) or these files are genuinely \
         unreferenced; code-only fan-in over a File target is a lower bound"
    ))
}
