//! Stage 3c — `get_impact`: reverse-dependency blast radius.
//!
//! Split from `process_impact_handlers` when the shared file crossed the
//! §4.1 500-line cap. The two halves share only the module's imports: the
//! `get_processes` handler answers "what execution flows exist", this one
//! answers "what depends on this target". Nothing calls across the seam.

use crate::clustering;
use crate::decisions::graph_boundary::{Boundary, Callers};
use crate::decisions::Answer;
use crate::graph_cache;
use crate::graph_store;
use crate::measured_rates;
use crate::response_budget::{self, ListsPage};
use crate::search;
use crate::token_surface;
use serde_json::{json, Value};
use std::path::Path;

use super::coverage_evidence::JavaPass;
use super::impact_followups;
// ---------------------------------------------------------------------------
// Stage 3c — get_impact
// ---------------------------------------------------------------------------

pub(crate) fn run_get_impact(arguments: &Value) -> Value {
    let mut out = match do_get_impact(arguments) {
        Ok(v) => v,
        Err(msg) => json!({
            "stage": 3, "status": "error", "reason": "impact_failed", "message": msg
        }),
    };
    // fleet-watch#112: the tool's single exit, so the freshness receipt reaches
    // every answer — including a store-open or query failure, which is what an
    // in-progress re-index looks like from here.
    crate::graph_freshness::attach_from_arguments(&mut out, arguments);
    out
}

/// Scalar columns of a reverse-dependency handle, in tabular-projection order
/// (issue #56). Shared by all five impact sections (they are homogeneous):
/// callers/importers/users/implementors/references (references added by
/// issue #205).
///
/// `context` (issue #354) is set on callers only: `production`, `test`, `bench`,
/// `example`, `proof` or `unknown`. It is null in the other sections in tabular
/// form and absent in json form.
pub(crate) const IMPACT_COLUMNS: &[&str] =
    &["qualified_name", "label", "confidence", "id", "context"];

/// The lists of `dependents_total`: what depends on the target in code.
const CODE_LISTS: [&str; 4] = ["callers", "importers", "users", "implementors"];

pub(crate) fn do_get_impact(arguments: &Value) -> Result<Value, String> {
    let args = arguments.as_object().ok_or("arguments must be an object")?;
    let graph_str = args
        .get("graph_path")
        .and_then(|v| v.as_str())
        .ok_or("missing required field 'graph_path'")?;
    let qn = args
        .get("qualified_name")
        .and_then(|v| v.as_str())
        .ok_or("missing required field 'qualified_name'")?;
    let offset = args.get("offset").and_then(|v| v.as_u64()).unwrap_or(0);

    let graph_path = Path::new(graph_str);
    if !graph_path.exists() {
        return Err(format!("graph_path does not exist: {graph_str}"));
    }

    // Read-only tool: reuse cached handle. source: graph_cache module docs.
    let store = graph_cache::open_cached(graph_path)?;

    // fleet-watch#19: resolve the caller's target to the stored form before the
    // impact query, exactly as get_symbol/get_context/check_gates do.
    // clustering::get_impact does only strict `n.id`/`n.qualified_name`
    // equality, and the parser strips the leading path component when building
    // qualified_names — so the README's `src/main.rs::foo` form matched no node
    // and returned empty callers/users with `epistemic: "no-known-gap"`, a misleading
    // empty result instead of an error. On a genuine miss return
    // `symbol_not_found` with suggestions, like the peer tools, rather than a
    // vacuous "no-known-gap" blast radius.
    //
    // The resolver is `search::resolve_impact_target`, not the symbol-only
    // `resolve_qualified_name` the peer tools use, because this tool also
    // answers File-target fan-in (issue #205) — see that module.
    let target = match search::resolve_impact_target(&store, qn)? {
        Ok(t) => t,
        Err(nf) => return Ok(target_not_found_response(nf)),
    };
    impact_response(&store, arguments, args, graph_path, &target, offset)
}

/// The answer when neither a symbol nor a file in this graph matches the
/// caller's target.
///
/// The freshness receipt is NOT attached here: `run_get_impact` stamps it onto
/// whatever this tool returns, so every exit carries it without each exit
/// having to remember (fleet-watch#112 review round 3).
fn target_not_found_response(nf: search::SymbolNotFound) -> Value {
    json!({
        "stage": 3,
        "status": "error",
        "reason": "symbol_not_found",
        "message": format!("not found: {}", nf.input),
        "did_you_mean": nf.did_you_mean,
        "did_you_mean_total": nf.candidates_total,
    })
}

/// Assembles the `get_impact` response for an already-resolved target.
///
/// Every graph lookup below keys off `target`, not the caller's raw input:
/// mixing the two is what made the impact query and the co-change section
/// disagree (review finding 5). `target.key` is still echoed to the caller as
/// `qualified_name` by `impact_envelope`, so the response names the node the
/// numbers actually describe.
fn impact_response(
    store: &graph_store::GraphStore,
    arguments: &Value,
    args: &serde_json::Map<String, Value>,
    graph_path: &Path,
    target: &search::ImpactTarget,
    offset: u64,
) -> Result<Value, String> {
    let mut impact = match clustering::get_impact(store, &target.key) {
        Ok(i) => i,
        Err(e) => {
            return Ok(json!({
                "stage": 3, "status": "error", "reason": "query_failed", "message": e
            }))
        }
    };
    sort_impact_lists(&mut impact);

    let foreign = impact_followups::foreign_callers(arguments, graph_path, &target.key);
    let partners = target.file.as_deref();
    let partners = partners.map(|f| impact_followups::cochange_partners(store, f));
    let partners = partners.transpose()?;
    let lists = lists_of(
        &impact,
        args,
        partners.unwrap_or_default(),
        foreign.handles(),
    );
    // Two sections' share: the rest of the response is for the envelope.
    let page = ListsPage::of(lists, offset, 2 * response_budget::per_section_chars())?;
    let mut out = impact_envelope(&page, &impact, &target.key, args);
    impact_followups::attach_cochange_section(&mut out, &page, args);

    // Suggested follow-up traversals from this blast-radius result.
    out["next_steps"] = impact_followups::impact_next_steps(&impact, &target.key);

    foreign.attach(&mut out, &page);
    // `no-known-gap` is close to a completeness claim, and every other surface of this server
    // disclaims completeness. It must rest on a positive coverage signal rather
    // than on the absence of a negative one. source: ADR-9839.
    let java = JavaPass::of(store, impact.is_callable)?;
    super::coverage_evidence::require_coverage_evidence(
        &mut out,
        graph_path,
        foreign.are_possible(),
        java,
    )?;
    attach_callers_completeness(&mut out, &impact)?;
    // ADR-0072: the label names no certainty, so the answer carries how often such a one was right.
    let judged = measured_rates::Judged {
        qualified_name: &target.key,
        is_callable: impact.is_callable,
        is_as_measured: java != JavaPass::Missing && !foreign.are_possible(),
    };
    let label = out["epistemic"].as_str().unwrap_or_default();
    out["completeness_probability"] = measured_rates::probability(judged, label);
    Ok(out)
}

/// Issue #445: `epistemic` alone says `lower-bound` both of an answer without a
/// caller and of a partial one. Sets `callers_completeness` from the response as it stands, so
/// it must run after every step that can lower `epistemic` (foreign callers,
/// the coverage check). Cross-repo callers count as callers found (they lower
/// `epistemic` too), so their presence is never reported as "none_found".
pub(super) fn attach_callers_completeness(
    out: &mut Value,
    impact: &clustering::ImpactResult,
) -> Result<(), String> {
    let foreign = out["foreign_callers_total"].as_u64().unwrap_or(0);
    let callers = Callers {
        has_no_known_gap: out["epistemic"].as_str() == Some(Boundary::NoKnownGap.as_str()),
        some_caller: !impact.callers.is_empty() || foreign > 0,
    };
    out["callers_completeness"] = json!(callers.decide()?.name());
    Ok(())
}

/// Cursor stability: each reverse-dependency list is assembled in
/// clustering::impact::reverse_dependents by iterating REL_TABLES and, per
/// table, the engine's unordered scan rows (no ORDER BY) — neither order is a
/// guaranteed-stable contract across calls. We impose a deterministic total
/// order at the read boundary by (qualified_name, id). `id` is the node's
/// unique graph id, so the pair is tie-free, giving a total order safe to page.
/// source: cursor-correctness requirement (response_budget::BoundedPage docs).
fn sort_impact_lists(impact: &mut clustering::ImpactResult) {
    let sort_nodes = |nodes: &mut Vec<clustering::ImpactNode>| {
        nodes.sort_by(|a, b| {
            a.qualified_name
                .cmp(&b.qualified_name)
                .then_with(|| a.id.cmp(&b.id))
        });
    };
    sort_nodes(&mut impact.callers);
    sort_nodes(&mut impact.importers);
    sort_nodes(&mut impact.users);
    sort_nodes(&mut impact.implementors);
    sort_nodes(&mut impact.references);
}

/// Every list of the response, in the order in which `offset` walks them.
fn lists_of(
    impact: &clustering::ImpactResult,
    args: &serde_json::Map<String, Value>,
    partners: Vec<Value>,
    foreign: Vec<Value>,
) -> Vec<(&'static str, Vec<Value>)> {
    vec![
        ("callers", impact_handles(&impact.callers)),
        ("importers", impact_handles(&impact.importers)),
        ("users", impact_handles(&impact.users)),
        ("implementors", impact_handles(&impact.implementors)),
        ("references", impact_handles(&impact.references)),
        ("unresolved_callsites", unresolved_rows(impact, args)),
        ("cochange_partners", partners),
        ("foreign_callers", foreign),
        ("communities", names(&impact.communities)),
        ("processes", names(&impact.processes)),
    ]
}

/// Serializes reverse-dependency endpoints as re-queryable handles so the
/// caller can keep traversing through MCP (get_symbol/get_context on `id`)
/// rather than receiving a flattened terminal digest. `confidence` < 1.0
/// marks a heuristically-resolved dependency edge.
fn impact_handles(nodes: &[clustering::ImpactNode]) -> Vec<Value> {
    nodes
        .iter()
        .map(|n| {
            let mut handle = json!({
                "id": n.id,
                "qualified_name": n.qualified_name,
                "label": n.label,
                "confidence": format!("{:.2}", n.confidence),
            });
            if !n.context.is_empty() {
                handle["context"] = json!(n.context);
            }
            handle
        })
        .collect()
}

/// Sorted, so that a page of them is the same on every call.
fn names(names: &[String]) -> Vec<Value> {
    let mut names = names.to_vec();
    names.sort();
    names.into_iter().map(Value::String).collect()
}

/// Builds the `get_impact` response envelope from one page of its lists.
///
/// `offset` walks all the lists as one sequence, in the order of `paged_lists`.
/// The totals count the full lists, so the caller always sees the true size of
/// the blast radius. `dependents_total` is code only: the `counts` object splits
/// code from reference fan-in (doc and script cross-references, issue #205).
///
/// Token-surface shaping (issue #56): each reverse-dependency section renders
/// under the shared detail/format. ids → bare qualified names; tabular →
/// columns-once rows (one `columns` header covers the homogeneous sections).
/// The `counts` object reports code vs. reference fan-in together (issue
/// #205) so a caller does not have to sum sections itself. `epistemic` is the
/// honesty marker: `lower-bound` means real impact may exceed what is shown —
/// dynamic dispatch and/or heuristically-resolved edges; `epistemic_reasons`
/// names the carriers of uncertainty (source: epistemic module).
fn impact_envelope(
    page: &ListsPage,
    impact: &clustering::ImpactResult,
    qn: &str,
    args: &serde_json::Map<String, Value>,
) -> Value {
    let dependents: usize = CODE_LISTS.iter().map(|list| page.total(list)).sum();
    let mut out = json!({
        "stage": 3,
        "status": "ok",
        "tool": "get_impact",
        "qualified_name": qn,
        "communities": page.items("communities"),
        "communities_affected": impact.communities.len(),
        "processes": page.items("processes"),
        "processes_affected": impact.processes.len(),
        "dependents_total": dependents,
        "counts": { "code": dependents, "references": page.total("references") },
        "epistemic": impact.epistemic.as_str(),
        "epistemic_reasons": impact.epistemic_reasons,
    });
    page.write_cursor(&mut out);
    let detail = token_surface::parse_detail(args);
    let format = token_surface::parse_format(args);
    for list in CODE_LISTS.into_iter().chain(["references"]) {
        let rows = page.items(list);
        let view =
            token_surface::render_list(rows, IMPACT_COLUMNS, "qualified_name", &detail, &format);
        out[list] = view.value;
        out[format!("{list}_total")] = json!(page.total(list));
        out["detail"] = json!(view.detail);
        out["format"] = json!(view.format);
        if view.columns.is_some() {
            // One header covers all homogeneous sections.
            out["columns"] = json!(IMPACT_COLUMNS);
        }
    }
    attach_unresolved_callsites(&mut out, impact, page, args);
    attach_cfg_twins(&mut out, impact, qn);
    attach_caller_contexts(&mut out, impact, dependents);
    out
}

/// The open call sites that name the target, how they split by reason, and
/// (issue #392) how many were left out because their spelling names another
/// owner. Issue #445: the sites themselves (file and line), those of this page.
pub(super) fn attach_unresolved_callsites(
    out: &mut Value,
    impact: &clustering::ImpactResult,
    page: &ListsPage,
    args: &serde_json::Map<String, Value>,
) {
    let listed = page.items("unresolved_callsites");
    out["unresolved_callsites_naming_target"] = json!(impact.unresolved_callsites_naming_target);
    if matches!(site_rows(args), SiteRows::Tabular) {
        out["unresolved_callsites_columns"] = json!(UNRESOLVED_SITE_COLUMNS);
    }
    out["unresolved_callsites_truncated"] =
        json!((listed.len() as u64) < impact.unresolved_callsites_naming_target);
    out["unresolved_callsites"] = json!(listed);
    out["unresolved_callsites_outside_targets"] =
        json!(impact.unresolved_callsites_outside_targets);
    out["unresolved_callsites_by_reason"] = json!(impact.unresolved_callsites_by_reason);
    out["unresolved_callsites_excluded_other_owner"] =
        json!(impact.unresolved_callsites_excluded_other_owner);
}

/// Row layout of `unresolved_callsites` under `format='tabular'`. Issue #445.
const UNRESOLVED_SITE_COLUMNS: &[&str] = &["id", "file", "line", "callee_name", "reason"];

/// How one open call site is written.
enum SiteRows {
    Ids,
    Tabular,
    Full,
}

fn site_rows(args: &serde_json::Map<String, Value>) -> SiteRows {
    match (
        token_surface::parse_detail(args),
        token_surface::parse_format(args),
    ) {
        (token_surface::Detail::Ids, _) => SiteRows::Ids,
        (_, token_surface::Format::Tabular) => SiteRows::Tabular,
        _ => SiteRows::Full,
    }
}

/// Every open call site that names the target, `file:line` under `detail='ids'`.
pub(super) fn unresolved_rows(
    impact: &clustering::ImpactResult,
    args: &serde_json::Map<String, Value>,
) -> Vec<Value> {
    let rows = site_rows(args);
    let sites = impact.unresolved_callsites.iter();
    let sites = sites.map(|s| match rows {
        SiteRows::Ids => json!(format!("{}:{}", s.file, s.line)),
        SiteRows::Tabular => json!([s.id, s.file, s.line, s.callee_name, s.reason]),
        SiteRows::Full => clustering::UnresolvedSite::to_json(s),
    });
    sites.collect()
}

/// Issue #353: when the target is one of several twins of one item under
/// exclusive `#[cfg]` gates, its own gate and whether the default build compiles
/// it, the twins of the item, and how many call sites naming the item were left
/// open. Absent for a target that is not a twin, so the shape of every other
/// answer is unchanged.
fn attach_cfg_twins(out: &mut Value, impact: &clustering::ImpactResult, qn: &str) {
    if impact.cfg_twins.is_empty() {
        return;
    }
    if let Some(own) = impact.cfg_twins.iter().find(|t| t.id == qn) {
        out["cfg_gate"] = json!(own.cfg_gate);
        out["cfg_active"] = json!(own.cfg_active);
    }
    out["cfg_twins"] = json!(impact
        .cfg_twins
        .iter()
        .map(graph_store::TwinRow::to_json)
        .collect::<Vec<_>>());
    out["unresolved_callsites_cfg_twins"] = json!(impact.unresolved_callsites_cfg_twins);
}

/// Issue #354: how many of the callers are production code, so "who calls this
/// in production" is one field. Additive: `callers`, `callers_total` and
/// `dependents_total` are unchanged and still count every caller.
/// `callers_production_total` is the callers not PROVEN non-production
/// (`production` plus `unknown`); `dependents_production_total` is
/// `dependents_total` less the callers proven non-production. `code_context_basis`
/// says where the contexts come from: `cargo+source`, `source_only` (no Cargo
/// map: only the attributes and `#[cfg(test)]` of the source), or `absent` (a
/// graph without the columns: every caller `unknown`, reindex to get them).
fn attach_caller_contexts(out: &mut Value, impact: &clustering::ImpactResult, dependents: usize) {
    let summary = clustering::summarize_caller_contexts(&impact.callers);
    let proven_away = impact.callers.len() - summary.production_total;
    out["callers_by_context"] = json!(summary.by_context);
    out["callers_production_total"] = json!(summary.production_total);
    out["dependents_production_total"] = json!(dependents - proven_away);
    out["code_context_basis"] = json!(impact.code_context_basis);
}

#[cfg(test)]
#[path = "impact_sites_tests.rs"]
mod sites_tests;
