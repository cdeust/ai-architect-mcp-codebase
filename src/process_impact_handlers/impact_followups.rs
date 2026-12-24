//! Stage 3c — `get_impact` follow-up sections: co-change partners (issue
//! #58), cross-repo foreign callers, and the `next_steps` suggestions.
//!
//! Split from `impact.rs` (issue #284, lot 5) when this lot's
//! outside-target hint would have pushed that file past the §4.1 500-line
//! cap — a clean concern boundary: `impact.rs` assembles the core
//! reverse-dependency envelope, this file assembles the "what else might
//! help" sections layered on top of it. Pure move except `impact_next_steps`,
//! whose unresolved-callsite hint gained the outside-target clause.

use crate::bridge;
use crate::clustering;
use crate::epistemic;
use crate::graph_store;
use crate::response_budget::ListsPage;
use crate::token_surface;
use serde_json::{json, Value};
use std::path::Path;

/// Columns of a co-change partner row (issue #58) in get_impact.
pub(crate) const COCHANGE_PARTNER_COLUMNS: &[&str] =
    &["file", "cochange_count", "coupling", "jaccard"];

/// The FILE_CHANGES_WITH partners of `file` (issue #58), strongest coupling
/// first, as homogeneous objects ready for the token surface. A graph mined
/// without cochange yields an empty list.
pub(crate) fn cochange_partners(
    store: &graph_store::GraphStore,
    file: &str,
) -> Result<Vec<Value>, String> {
    // Undirected: FILE_CHANGES_WITH stores one edge per pair (a<b), so match both
    // directions to find every partner of `file`.
    let q = format!(
        "MATCH (f:File)-[r:FILE_CHANGES_WITH]-(g:File) WHERE f.id = {} \
         RETURN g.id, r.cochange_count, r.coupling, r.jaccard \
         ORDER BY r.coupling DESC, g.id",
        graph_store::cypher_str(file)
    );
    let partner = |row: &Vec<String>| {
        json!({
            "file": row[0],
            "cochange_count": row[1].parse::<i64>().unwrap_or(0),
            "coupling": row[2],
            "jaccard": row[3],
        })
    };
    let rows = store.held_rows(&q, Vec::new())?;
    Ok(rows.iter().map(partner).collect())
}

/// Issue #58: the symbol's FILE co-change partners are impact candidates the
/// static call graph cannot see (files that historically change together —
/// the architect agent's churning-pairs signal). Added as a section under the
/// same detail/format surface. Partners have their own shape ({file,
/// cochange_count, coupling, jaccard}), so they render with their own
/// columns/id — NOT the impact columns.
///
/// The caller finds the partners of the resolved `File.id` from
/// `search::resolve_impact_target`, not of the input split on `::`: that is what
/// made this section return `[]` for the stored qualified-name form (review
/// finding 5), as `main.rs::foo` yielded `main.rs`, which is no `File.id`. An
/// unresolvable file yields an empty section.
pub(super) fn attach_cochange_section(
    out: &mut Value,
    page: &ListsPage,
    args: &serde_json::Map<String, Value>,
) {
    let partner_view = token_surface::render_list(
        page.items("cochange_partners"),
        COCHANGE_PARTNER_COLUMNS,
        "file",
        &token_surface::parse_detail(args),
        &token_surface::parse_format(args),
    );
    out["cochange_partners"] = partner_view.value;
    out["cochange_partners_total"] = json!(page.total("cochange_partners"));
    if partner_view.columns.is_some() {
        out["cochange_partner_columns"] = json!(COCHANGE_PARTNER_COLUMNS);
    }
}

/// Cross-repo bridge: when sibling graphs are supplied, also surfaces callers
/// that live in OTHER repos. These are reported in their own section (not
/// merged into the local `callers`/`dependents_total`) so blast radius keeps
/// local and foreign impact distinct. Absent the arg this is a no-op.
/// source: cross-repo bridge spec (bridge module).
///
/// Cross-repo edges are name-matched without a shared linker, so any foreign
/// caller makes the blast radius a lower bound (and stays one even if the
/// local set was exact). source: epistemic module contract.
pub(super) fn foreign_callers(arguments: &Value, graph_path: &Path, qn: &str) -> ForeignCallers {
    let siblings = bridge::SiblingGraphs::from_arg(arguments, graph_path);
    if siblings.is_empty() {
        return ForeignCallers(None);
    }
    let answer = bridge::foreign_callers(&siblings, bridge::last_segment(qn));
    ForeignCallers(Some((
        answer.found.iter().map(|f| f.to_json()).collect(),
        answer.skipped,
    )))
}

/// The callers in sibling graphs, and the graphs that did not answer. `None` without the argument.
pub(super) struct ForeignCallers(Option<(Vec<Value>, Vec<String>)>);

impl ForeignCallers {
    pub(super) fn handles(&self) -> Vec<Value> {
        self.0
            .as_ref()
            .map_or(Vec::new(), |(found, _)| found.clone())
    }

    /// A sibling holds a caller, or did not answer: either way the callers of this graph are not all of them.
    pub(super) fn are_possible(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|(found, skipped)| !found.is_empty() || !skipped.is_empty())
    }

    /// `coverage_evidence` settles the boundary; the reason is written here.
    pub(super) fn attach(&self, out: &mut Value, page: &ListsPage) {
        let Some((foreign, skipped)) = &self.0 else {
            return;
        };
        out["foreign_callers"] = json!(page.items("foreign_callers"));
        out["foreign_callers_total"] = json!(foreign.len());
        if !skipped.is_empty() {
            out["sibling_graphs_skipped"] = json!(skipped);
            if let Some(reasons) = out["epistemic_reasons"].as_array_mut() {
                reasons.push(json!(format!(
                    "{} sibling graph(s) did not answer (sibling_graphs_skipped); whether they hold a caller is \
                     unknown",
                    skipped.len()
                )));
            }
        }
        if !foreign.is_empty() {
            if let Some(reasons) = out["epistemic_reasons"].as_array_mut() {
                reasons.push(json!(format!(
                    "{} cross-repo caller(s) were matched by symbol name across \
                 sibling graphs without a shared linker (confidence 0.50); \
                 foreign blast radius is heuristic",
                    foreign.len()
                )));
            }
        }
    }
}

/// Suggests the natural follow-up tool calls after a `get_impact` result, so a
/// caller continues traversing the graph rather than stopping at the digest.
/// Hints are graph-grounded (only suggested when the corresponding dimension is
/// non-empty / relevant), never speculative.
pub(crate) fn impact_next_steps(impact: &clustering::ImpactResult, qn: &str) -> Value {
    let mut steps = Vec::new();
    if !impact.callers.is_empty() {
        steps.push(
            "inspect a caller's own blast radius: get_impact on a `callers[].qualified_name`"
                .to_string(),
        );
    }
    // Issue #283 (a): an empty `callers` list reads as "no callers" unless the
    // caller also sees `unresolved_callsites_naming_target > 0`; this hint
    // names the distinguishing action. The language-server advice covers only
    // the sites it can reach: sites outside every compiled Cargo target get
    // their own entry below (issue #318), whatever `callers` holds.
    let outside = impact.unresolved_callsites_outside_targets;
    let unresolved = impact.unresolved_callsites_naming_target;
    if impact.callers.is_empty() && unresolved > 0 {
        steps.push(if outside >= unresolved {
            format!(
                "{unresolved} call site(s) name this symbol but none resolved, and all of \
                 them sit outside the compiled Cargo targets, which the language server \
                 cannot see: see the next step"
            )
        } else {
            format!(
                "{unresolved} call site(s) name this symbol but none resolved: run \
                 analyze_codebase with lsp: true (Rust receiver calls need it) or check \
                 query_graph(graph=\"missed\") for files the language server cannot see"
            )
        });
    }
    if outside > 0 {
        steps.push(outside_targets_step(impact, qn));
    }
    if impact.epistemic == epistemic::Boundary::LowerBound {
        steps.push(format!(
            "this is a lower bound — run get_context on '{qn}' to review its \
             interface relationships, or lsp_resolve to tighten dynamic-dispatch edges"
        ));
    }
    if !impact.implementors.is_empty() {
        steps.push(
            "review an implementor directly: get_symbol on an `implementors[].qualified_name`"
                .to_string(),
        );
    }
    json!(steps)
}

/// The `next_steps` entry for unresolved call sites that sit outside every
/// compiled Cargo target (issue #318): which files, why `lsp_resolve` cannot
/// resolve them, and the two read-only calls that list them.
fn outside_targets_step(impact: &clustering::ImpactResult, qn: &str) -> String {
    let files = &impact.unresolved_callsite_outside_target_files;
    let where_ = if files.is_empty() {
        String::new()
    } else {
        format!(" ({})", files.join(", "))
    };
    format!(
        "{n} unresolved call site(s) naming this symbol sit in files outside every compiled \
         Cargo target{where_}; the language server never loads those files, so lsp_resolve \
         cannot resolve them. List the sites with query_graph(query=\"{query}\"), and the \
         files with query_graph(graph=\"missed\") under coverage.outside_build_targets.files",
        n = impact.unresolved_callsites_outside_targets,
        query = clustering::outside_target_sites_query(qn),
    )
}

#[cfg(test)]
#[path = "impact_boundary_tests.rs"]
mod boundary_tests;

#[cfg(test)]
mod impact_next_steps_tests {
    use super::*;
    use crate::clustering::{ImpactNode, ImpactResult};

    fn caller_node(qualified_name: &str) -> ImpactNode {
        ImpactNode {
            id: qualified_name.to_string(),
            qualified_name: qualified_name.to_string(),
            label: "Function".to_string(),
            confidence: 1.0,
            context: String::new(),
        }
    }

    fn base_impact() -> ImpactResult {
        ImpactResult {
            communities: Vec::new(),
            processes: Vec::new(),
            callers: Vec::new(),
            importers: Vec::new(),
            users: Vec::new(),
            implementors: Vec::new(),
            references: Vec::new(),
            epistemic: epistemic::Boundary::Exact,
            epistemic_reasons: Vec::new(),
            unresolved_callsites_naming_target: 0,
            unresolved_callsites_outside_targets: 0,
            unresolved_callsites_by_reason: Default::default(),
            unresolved_callsites_excluded_other_owner: 0,
            unresolved_callsite_outside_target_files: Vec::new(),
            unresolved_callsites_cfg_twins: 0,
            unresolved_callsites: Vec::new(),
            cfg_twins: Vec::new(),
            code_context_basis: "absent",
        }
    }

    fn has_unresolved_callsite_hint(steps: &Value) -> bool {
        steps
            .as_array()
            .expect("next_steps is a JSON array")
            .iter()
            .any(|s| s.as_str().unwrap_or_default().contains("name this symbol"))
    }

    /// Positive branch of the `callers.is_empty() && unresolved_count > 0`
    /// guard (issue #283 (a)): no callers, but unresolved call sites name the
    /// target -> the hint must appear.
    #[test]
    fn hints_unresolved_callsites_when_callers_empty() {
        let mut impact = base_impact();
        impact.unresolved_callsites_naming_target = 3;

        let steps = impact_next_steps(&impact, "crate::foo::bar");

        assert!(
            has_unresolved_callsite_hint(&steps),
            "expected the unresolved-callsite hint, got: {steps}"
        );
    }

    /// Negative branch of the same guard, previously untested: `callers` is
    /// non-empty even though unresolved call sites also name the target. A
    /// mutant that deletes the `impact.callers.is_empty()` conjunct (or the
    /// guard entirely) would surface the hint here too; this test fails
    /// against that mutant and passes only with the guard intact.
    #[test]
    fn omits_unresolved_callsites_hint_when_callers_non_empty() {
        let mut impact = base_impact();
        impact.callers = vec![caller_node("crate::foo::caller")];
        impact.unresolved_callsites_naming_target = 3;

        let steps = impact_next_steps(&impact, "crate::foo::bar");

        assert!(
            !has_unresolved_callsite_hint(&steps),
            "unresolved-callsite hint must not fire while callers is non-empty, got: {steps}"
        );
    }

    /// Issue #284 (lot 5): when some of the unresolved sites are attributed
    /// outside the compiled Cargo targets, the hint must name that — steering
    /// the caller away from re-running `lsp_resolve` on sites it can never
    /// reach.
    #[test]
    fn hints_outside_targets_when_present() {
        let mut impact = base_impact();
        impact.unresolved_callsites_naming_target = 5;
        impact.unresolved_callsites_outside_targets = 5;

        let steps = impact_next_steps(&impact, "crate::foo::bar");

        let joined = steps
            .as_array()
            .expect("array")
            .iter()
            .map(|s| s.as_str().unwrap_or_default())
            .collect::<Vec<_>>()
            .join(" | ");
        assert!(
            joined.contains("outside the compiled Cargo targets"),
            "expected the outside-targets clause, got: {joined}"
        );
    }

    /// The outside-targets clause must not appear when no site is attributed
    /// outside the compiled targets — a mutant that always appends it would
    /// fail this test.
    #[test]
    fn omits_outside_targets_clause_when_zero() {
        let mut impact = base_impact();
        impact.unresolved_callsites_naming_target = 3;
        impact.unresolved_callsites_outside_targets = 0;

        let steps = impact_next_steps(&impact, "crate::foo::bar");

        let joined = steps
            .as_array()
            .expect("array")
            .iter()
            .map(|s| s.as_str().unwrap_or_default())
            .collect::<Vec<_>>()
            .join(" | ");
        assert!(
            !joined.contains("outside the compiled Cargo targets"),
            "clause must be absent when nothing is attributed outside targets, got: {joined}"
        );
    }

    fn joined(steps: &Value) -> String {
        steps
            .as_array()
            .expect("array")
            .iter()
            .map(|s| s.as_str().unwrap_or_default())
            .collect::<Vec<_>>()
            .join(" | ")
    }

    /// Issue #318: the outside-targets entry was only reachable when `callers`
    /// was empty, so a symbol with resolved callers AND sites in a Kani harness
    /// (dy-wcet `Response::meets`) got no pointer at those sites.
    #[test]
    fn names_outside_target_sites_even_with_resolved_callers() {
        let mut impact = base_impact();
        impact.callers = vec![caller_node("src/lib.rs::caller")];
        impact.unresolved_callsites_naming_target = 4;
        impact.unresolved_callsites_outside_targets = 4;
        impact.unresolved_callsite_outside_target_files = vec!["kani/response_bounds.rs".into()];

        let text = joined(&impact_next_steps(&impact, "src/lib.rs::Response::meets"));

        assert!(
            text.contains("outside every compiled Cargo target"),
            "{text}"
        );
        assert!(text.contains("(kani/response_bounds.rs)"), "{text}");
        assert!(
            text.contains("cs.unresolved_reason = 'outside_compiled_targets'"),
            "the step must hand out the query that lists the sites: {text}"
        );
        assert!(
            text.contains("regexp_replace(cs.callee_name, '(?s)^.*([.]|::)', '') = 'meets'"),
            "{text}"
        );
        assert!(
            text.contains("coverage.outside_build_targets.files"),
            "{text}"
        );
    }

    /// With every unresolved site outside the compiled targets, running the
    /// language server again cannot help, so the hint must not suggest it.
    #[test]
    fn does_not_suggest_lsp_when_every_site_is_outside_the_targets() {
        let mut impact = base_impact();
        impact.unresolved_callsites_naming_target = 2;
        impact.unresolved_callsites_outside_targets = 2;

        let text = joined(&impact_next_steps(&impact, "src/lib.rs::f"));

        assert!(!text.contains("lsp: true"), "{text}");
        assert!(
            text.contains("outside every compiled Cargo target"),
            "{text}"
        );
    }

    /// Some sites reachable, some not: the language-server advice stays for
    /// the reachable ones and the outside entry is added.
    #[test]
    fn keeps_the_lsp_advice_when_some_sites_are_reachable() {
        let mut impact = base_impact();
        impact.unresolved_callsites_naming_target = 3;
        impact.unresolved_callsites_outside_targets = 1;

        let text = joined(&impact_next_steps(&impact, "src/lib.rs::f"));

        assert!(text.contains("lsp: true"), "{text}");
        assert!(
            text.contains("outside every compiled Cargo target"),
            "{text}"
        );
    }

    /// No outside-target site, resolved callers: no outside entry.
    #[test]
    fn omits_the_outside_entry_when_no_site_is_outside() {
        let mut impact = base_impact();
        impact.callers = vec![caller_node("src/lib.rs::caller")];
        impact.unresolved_callsites_naming_target = 2;

        let text = joined(&impact_next_steps(&impact, "src/lib.rs::f"));

        assert!(
            !text.contains("outside every compiled Cargo target"),
            "{text}"
        );
    }
}
