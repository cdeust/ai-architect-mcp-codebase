// resolver::phases — running the Stage-3b resolution phases and folding
// their per-phase tallies into the public `ResolutionResult`.
//
// Split out of `resolver/mod.rs` so `resolve_graph` reads as the composition
// root it is (build the index, run the phases, flush, aggregate) and that
// file stays within the §4.1 size cap.

use super::*;

/// One phase's `(resolved, total, unresolved)` outcome, named so the six of
/// them travel as one value instead of eighteen locals.
struct Tally {
    resolved: u64,
    total: u64,
    unresolved: Vec<UnresolvedRef>,
}

impl From<(u64, u64, Vec<UnresolvedRef>)> for Tally {
    /// Names the phase triple every `resolve_*` returns (see `PhaseResult`).
    fn from(phase: (u64, u64, Vec<UnresolvedRef>)) -> Self {
        Tally {
            resolved: phase.0,
            total: phase.1,
            unresolved: phase.2,
        }
    }
}

impl Tally {
    /// Adds the references of the same kind that a phase of one language decided.
    fn with(mut self, (resolved, total, unresolved): cobol::Count) -> Self {
        self.resolved += resolved;
        self.total += total;
        self.unresolved.extend(unresolved);
        self
    }
}

/// Every resolution phase's tally, in run order.
pub(super) struct PhaseTallies {
    imports: Tally,
    calls: Tally,
    implements: Tally,
    extends: Tally,
    uses: Tally,
    macros: Tally,
    /// Sites of macros that call nothing: in no other count (issue #345).
    no_call_macro_sites: u64,
}

/// Runs the resolution phases in order against the shared edge buffer.
/// Extracted from `resolve_graph` so that function is the composition root
/// (build the index, run, flush, aggregate) and nothing else.
pub(super) fn run_phases(
    store: &GraphStore,
    idx: &SymbolIndex,
    file_imports: &HashMap<String, Vec<String>>,
    buf: &mut EdgeBuffer,
) -> Result<PhaseTallies, String> {
    let imports: Tally = imports::resolve_imports(store, idx, buf)?.into();
    let calls: Tally = calls::resolve_calls(store, idx, file_imports, buf)?.into();
    let implements: Tally = implements::resolve_implements(store, idx, file_imports, buf)?.into();
    let extends: Tally = extends::resolve_extends(store, idx, file_imports, buf)?.into();
    let uses: Tally = uses::resolve_uses(store, idx, file_imports, buf)?.into();
    // The phases above leave out the rows of these two languages, which these decide (ADR-0070, ADR-0069).
    let cobol = cobol::resolve(store, buf)?;
    let csharp = csharp::resolve(store, buf)?;

    // 3b-v2 Layer 4/5 — macro + stdlib expansion. Lives in resolver_layers
    // so resolver.rs's function surface stays stable for Q8 ground truth.
    // source: stages/stage-3b-v2.md §5.
    //
    // source: issue #28 — macro refs used to contribute only to the
    // numerator (`macro_resolved` folded into `calls_resolved` with no
    // matching denominator), which let `resolution_rate` exceed 1.0.
    // `run_macro_expansion` now returns the same (resolved, total,
    // unresolved) shape as every other phase; its total is folded into
    // `total_refs` by `into_result`.
    let macro_outcome = crate::resolver_layers::run_macro_expansion(
        store,
        buf,
        &crate::resolver_layers::MacroContext {
            caller_label_of: &|qn: &str| determine_caller_label(idx, qn),
            is_type_defined_in_file: &|file: &str, name: &str| {
                is_type_defined_in_file(idx, file, name)
            },
        },
    )?;
    // Issue #393: every open call site now carries its reason; issue #408: said
    // only of a graph whose rows are all of the current form.
    store.write_callsite_reason_marker()?;

    Ok(PhaseTallies {
        imports: imports.with(cobol.imports).with(csharp.imports),
        calls: calls.with(cobol.calls).with(csharp.calls),
        implements: implements.with(csharp.implements),
        extends: extends.with(csharp.extends),
        uses: uses.with(csharp.uses),
        macros: macro_outcome.phase.into(),
        no_call_macro_sites: macro_outcome.no_call_sites,
    })
}

impl PhaseTallies {
    /// Folds the per-phase tallies into the public result. Macro expansion is
    /// counted into the Calls phase on both sides of the ratio (issue #28).
    pub(super) fn into_result(self, start: Instant) -> ResolutionResult {
        let calls_resolved = self.calls.resolved + self.macros.resolved;
        let calls_total = self.calls.total + self.macros.total;

        let total_edges = self.imports.resolved
            + calls_resolved
            + self.implements.resolved
            + self.extends.resolved
            + self.uses.resolved;
        let total_refs = self.imports.total
            + calls_total
            + self.implements.total
            + self.extends.total
            + self.uses.total;

        let mut unresolved = self.imports.unresolved;
        unresolved.extend(self.calls.unresolved);
        unresolved.extend(self.macros.unresolved);
        unresolved.extend(self.implements.unresolved);
        unresolved.extend(self.extends.unresolved);
        unresolved.extend(self.uses.unresolved);

        // invariant: every reference enters `total_refs` exactly once and
        // produces exactly one resolved-or-unresolved outcome. Each phase
        // upholds this locally (see the per-phase postconditions); this
        // asserts it holds in aggregate. source: issue #28 §"resolved +
        // unresolved == total_refs must hold exactly".
        debug_assert_eq!(
            total_edges + unresolved.len() as u64,
            total_refs,
            "resolution accounting invariant violated: total_edges ({total_edges}) + \
             unresolved ({}) != total_refs ({total_refs})",
            unresolved.len()
        );

        ResolutionResult {
            imports_resolved: self.imports.resolved,
            calls_resolved,
            impls_resolved: self.implements.resolved,
            extends_resolved: self.extends.resolved,
            uses_resolved: self.uses.resolved,
            total_edges,
            total_refs,
            no_call_macro_sites: self.no_call_macro_sites,
            unresolved,
            elapsed_ms: start.elapsed().as_millis() as u64,
        }
    }
}
