//! Stage 3d `get_context`: one symbol with every list of what it is linked to, by pages.

use crate::{epistemic, graph_cache, response_budget, search};
use serde_json::{json, Value};
use std::path::Path;

pub(crate) fn run_get_context(arguments: &Value) -> Value {
    match do_get_context(arguments) {
        Ok(v) => v,
        Err(msg) => json!({
            "stage": 3, "status": "error", "reason": "context_failed", "message": msg
        }),
    }
}

pub(crate) fn do_get_context(arguments: &Value) -> Result<Value, String> {
    let args = arguments.as_object().ok_or("arguments must be an object")?;
    let graph_str = args
        .get("graph_path")
        .and_then(|v| v.as_str())
        .ok_or("missing required field 'graph_path'")?;
    let qn = args
        .get("qualified_name")
        .and_then(|v| v.as_str())
        .ok_or("missing required field 'qualified_name'")?;

    let graph_path = Path::new(graph_str);
    if !graph_path.exists() {
        return Err(format!("graph_path does not exist: {graph_str}"));
    }

    // Read-only tool: reuse cached handle. source: graph_cache module docs.
    let store = graph_cache::open_cached(graph_path)?;
    let ctx = match search::get_context(&store, qn) {
        Ok(c) => c,
        Err(search::GetContextError::NotFound(nf)) => {
            // source: C-correctness bug 2 — prefer a clean `symbol_not_found`
            // with did_you_mean over a cryptic string error. Return Ok(Value)
            // because the outer `run_get_context` would otherwise wrap this
            // under `context_failed`.
            return Ok(json!({
                "stage": 3,
                "status": "error",
                "reason": "symbol_not_found",
                "message": format!("not found: {}", nf.input),
                "did_you_mean": nf.did_you_mean,
                "did_you_mean_total": nf.candidates_total,
            }));
        }
        Err(search::GetContextError::Other(m)) => return Err(m),
    };

    let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0);
    context_envelope(&ctx, offset)
}

/// One JSON object per related symbol, in the shape every relationship list of
/// `get_context` uses.
fn related_symbols_json(items: &[search::RelatedSymbol]) -> Vec<Value> {
    items
        .iter()
        .map(|s| {
            json!({
                "name": s.name,
                "qualified_name": s.qualified_name,
                "kind": s.label,
            })
        })
        .collect()
}

/// Epistemic honesty: when the symbol is a dynamic-dispatch surface (a
/// trait/interface), its reverse relationships (`called_by`, `used_by`) are a
/// LOWER BOUND — polymorphic call sites that go through the interface are not
/// exhaustively attributable to it by static resolution. A symbol of a
/// language that is not proven complete is a lower bound too (ADR-0070);
/// other concrete symbols are exact. source: epistemic module.
fn context_epistemic(ctx: &search::SymbolContext) -> (&'static str, Vec<String>) {
    let mut reasons: Vec<String> = epistemic::unproven_language_reason(&ctx.qualified_name)
        .into_iter()
        .collect();
    if epistemic::is_dynamic_dispatch_surface(&ctx.label) {
        reasons.push(format!(
            "'{}' is a {} (dynamic-dispatch surface): `called_by`/`used_by` \
             omit call sites that reach it polymorphically; treat the reverse \
             relationships as a lower bound and consult `implemented_by`",
            ctx.qualified_name, ctx.label
        ));
    }
    let boundary = match reasons.is_empty() {
        true => epistemic::Boundary::Exact,
        false => epistemic::Boundary::LowerBound,
    };
    (boundary.as_str(), reasons)
}

/// Suggested follow-up traversals. The second step is offered only when there
/// is something concrete to enumerate behind the dispatch surface.
fn context_next_steps(ctx: &search::SymbolContext) -> Vec<String> {
    let mut steps = vec![format!(
        "trace blast radius: get_impact on '{}'",
        ctx.qualified_name
    )];
    if epistemic::is_dynamic_dispatch_surface(&ctx.label) && !ctx.implemented_by.is_empty() {
        steps.push(
            "enumerate concrete behaviour: get_symbol on an `implemented_by[].qualified_name`"
                .to_string(),
        );
    }
    steps
}

/// The lists of `relationships`, in the order of the pages.
const RELATIONSHIPS: [&str; 8] = [
    "calls",
    "called_by",
    "uses",
    "used_by",
    "implements",
    "implemented_by",
    "imports",
    "imported_by",
];

fn context_lists(ctx: &search::SymbolContext) -> Vec<(&'static str, Vec<Value>)> {
    let related = [
        &ctx.calls,
        &ctx.called_by,
        &ctx.uses,
        &ctx.used_by,
        &ctx.implements,
        &ctx.implemented_by,
        &ctx.imports,
        &ctx.imported_by,
    ];
    let related = related.map(|items| related_symbols_json(items));
    let mut lists: Vec<_> = RELATIONSHIPS.into_iter().zip(related).collect();
    let processes = ctx.processes.iter();
    let processes = processes.map(|p| json!({ "name": p.name, "role": p.role }));
    lists.push(("processes", processes.collect()));
    lists
}

/// The `get_context` response envelope for a resolved symbol, with one page of
/// its lists. `offset` walks them as one sequence, in the order of `paged_lists`.
fn context_envelope(ctx: &search::SymbolContext, offset: u64) -> Result<Value, String> {
    let (epistemic_status, epistemic_reasons) = context_epistemic(ctx);
    let budget = 2 * response_budget::per_section_chars();
    let page = response_budget::ListsPage::of(context_lists(ctx), offset, budget)?;
    let of_page = |list: &str| (list.to_string(), json!(page.items(list)));
    let totals = |list: &str| (list.to_string(), json!(page.total(list)));
    let mut out = json!({
        "stage": 3,
        "status": "ok",
        "tool": "get_context",
        "symbol": {
            "qualified_name": ctx.qualified_name,
            "name": ctx.name,
            "kind": ctx.label,
            "file_path": ctx.file_path,
            "start_line": ctx.start_line,
            "end_line": ctx.end_line,
            "visibility": ctx.visibility,
        },
        "relationships": RELATIONSHIPS.map(of_page).into_iter().collect::<serde_json::Map<_, _>>(),
        "relationship_totals": RELATIONSHIPS.map(totals).into_iter().collect::<serde_json::Map<_, _>>(),
        "community": ctx.community.as_ref().map(|c| json!({
            "id": c.id,
            "name": c.name,
            "member_count": c.member_count,
        })),
        "processes": page.items("processes"),
        "processes_total": page.total("processes"),
        "epistemic": epistemic_status,
        "epistemic_reasons": epistemic_reasons,
        "next_steps": context_next_steps(ctx),
    });
    page.write_cursor(&mut out);
    Ok(out)
}

#[cfg(test)]
#[path = "context_handlers_tests.rs"]
mod tests;
