// lsp_resolver::pass — the running tally of one LSP resolution pass.
//
// Split from `lsp_resolver` when that file crossed the §4.1 500-line cap.
// Owning the counters in one type is what lets `skipped` be derived from an
// invariant rather than accumulated across branches — see `LspPass`.

use super::edges::{lsp_edge, LspEdge, NotAdded, SiteContext};
use super::sites::UnresolvedCallSite;
use crate::decisions::language_server::{Next, Requests};
use crate::graph_store::GraphStore;
use crate::lsp_client::{self, LspResolutionResult, ServerHealth, UnlinkedFileCheck};
use std::collections::BTreeMap;

/// Running tally of one LSP resolution pass.
///
/// `skipped` is DERIVED — `total - resolved - failed - outside_targets`
/// (`outside_targets` added by issue #284, lot 5) — rather than accumulated.
/// Why (review finding 7): the previous accounting added, on
/// budget exhaustion, `sites.len() - (resolved_count + failed_count)`, mixing
/// the CURRENT file's site count with counters accumulated across ALL files.
/// Once a second file was reached the subtraction saturated to zero, so a
/// truncated pass reported the same `skipped_count: 0` as an exhaustive one
/// and a caller could not tell a complete answer from a partial one. The
/// identity holds by construction: a site is skipped exactly when the pass
/// never obtained an answer for it, whatever the reason — file unreadable,
/// `didOpen` refused, request timed out, or the server gone before its turn.
pub(super) struct LspPass {
    total: u64,
    resolved: u64,
    failed: u64,
    /// Issue #284 (lot 5): sites whose file the pass proved sits outside
    /// every compiled Cargo target — see `mark_outside_targets`.
    outside_targets: u64,
    /// §10.4 invariant: `is_resolved` flips when the callee resolved to a
    /// graph target, whichever pass found it — mirrors `resolver::calls`.
    /// Without this a rerun re-queries every LSP-resolved site.
    newly_resolved: Vec<String>,
    /// Ids to write `unresolved_reason` on at the end of the pass — see
    /// `mark_outside_targets` / `mark_resolved`.
    outside_target_ids: Vec<String>,
    /// Issue #366: sites the server resolved to a `#[cfg]` twin the build
    /// compiles out; they keep the reason `cfg_twins`.
    compiled_out_twin_ids: Vec<String>,
    /// Issue #393: sites the server answered with a definition outside the
    /// analyzed root: their callee is external, whatever the static pass knew.
    external_ids: Vec<String>,
    /// Issue #292: rust-analyzer's `unlinked-file` cross-check (ADR-9845).
    pub(super) unlinked: UnlinkedFileCheck,
    /// Issue #393: the failed sites by what the answer lacked.
    failed_by_reason: BTreeMap<String, u64>,
    not_opened: u64,
    unanswered: u64,
    last_two: Requests,
}

impl LspPass {
    pub(super) fn new(total_sites: usize, pull_supported: bool) -> Self {
        LspPass {
            total: total_sites as u64,
            resolved: 0,
            failed: 0,
            outside_targets: 0,
            newly_resolved: Vec::new(),
            outside_target_ids: Vec::new(),
            compiled_out_twin_ids: Vec::new(),
            external_ids: Vec::new(),
            unlinked: UnlinkedFileCheck {
                pull_supported,
                ..UnlinkedFileCheck::default()
            },
            failed_by_reason: BTreeMap::new(),
            not_opened: 0,
            unanswered: 0,
            last_two: Requests::default(),
        }
    }

    /// The server's last two requests expired with no answer between them. One may be a site that is too hard for it;
    /// after a second one, waiting as long for each site that is left would only bring the same.
    pub(super) fn what_next(&self) -> Result<Next, String> {
        self.last_two.decide()
    }

    /// The sites of a file that is missing or unreadable, or that the server refused.
    pub(super) fn mark_not_opened(&mut self, sites: &[&UnresolvedCallSite]) {
        self.not_opened += sites.len() as u64;
    }

    fn skipped_by_reason(&self, skipped: u64) -> BTreeMap<String, u64> {
        let not_asked = skipped - self.unanswered - self.not_opened;
        let reasons = [
            ("no_answer", self.unanswered),
            ("file_not_opened", self.not_opened),
            ("not_asked", not_asked),
        ];
        let present = reasons.into_iter().filter(|(_, count)| *count > 0);
        present
            .map(|(why, count)| (why.to_string(), count))
            .collect()
    }

    /// Counts one failed site under `why`.
    fn fail(&mut self, why: &str) {
        self.failed += 1;
        *self.failed_by_reason.entry(why.to_string()).or_insert(0) += 1;
    }

    /// Attributes every site in `sites` to "outside every compiled Cargo
    /// target" (issue #284) instead of attempting to resolve it. Counted
    /// separately from `failed` (no `textDocument/definition` request was
    /// ever issued — there is no server answer to call negative) and from
    /// `skipped` (that means "no answer came", not "an answer was never
    /// obtainable"); the four counters partition `total` by construction
    /// (`into_result`).
    pub(super) fn mark_outside_targets(&mut self, sites: &[&UnresolvedCallSite]) {
        self.outside_targets += sites.len() as u64;
        self.outside_target_ids
            .extend(sites.iter().map(|s| s.id.clone()));
    }

    /// Folds one `textDocument/definition` outcome into the tally, inserting
    /// the edge when the definition maps onto a graph node.
    pub(super) fn record(
        &mut self,
        store: &GraphStore,
        site: &UnresolvedCallSite,
        definition: Result<Option<lsp_client::DefinitionResult>, String>,
        ctx: &SiteContext<'_>,
    ) {
        let expired = matches!(&definition, Err(e) if lsp_client::is_lsp_timeout(e));
        self.last_two = Requests {
            last_expired: expired,
            one_before_expired: self.last_two.last_expired,
        };
        match definition {
            Ok(Some(def)) => match lsp_edge(store, site, &def, ctx) {
                LspEdge::Added => {
                    self.resolved += 1;
                    self.newly_resolved.push(site.id.clone());
                }
                LspEdge::CompiledOutTwin => {
                    self.fail("compiled_out_twin");
                    self.compiled_out_twin_ids.push(site.id.clone());
                }
                LspEdge::NotAdded(why) => {
                    self.fail(why.as_str());
                    if why == NotAdded::External {
                        self.external_ids.push(site.id.clone());
                    }
                }
            },
            Ok(None) => self.fail("no_definition"),
            // A timed-out request produced no answer, so it is neither
            // resolved nor failed and falls into `skipped` by the identity.
            // Matched on the sentinel `lsp_client` raises, never on the word
            // "timeout" appearing somewhere in the text: a server error that
            // merely mentions it is a real failure, and counting it as skipped
            // hid it from `failed_count`.
            Err(_) if expired => self.unanswered += 1,
            Err(_) => self.fail("error"),
        }
    }

    pub(super) fn mark_resolved(&self, store: &GraphStore) -> Result<(), String> {
        let ids: Vec<&str> = self.newly_resolved.iter().map(|s| s.as_str()).collect();
        store.mark_nodes_resolved("CallSite", &ids)?;
        // Issue #393: a resolved site carries no reason.
        store.clear_callsite_reasons(&ids)?;
        if !self.outside_target_ids.is_empty() {
            let outside_ids: Vec<&str> =
                self.outside_target_ids.iter().map(|s| s.as_str()).collect();
            store.set_callsite_unresolved_reason(
                &outside_ids,
                crate::graph_store::CALLSITE_UNRESOLVED_REASON_OUTSIDE_TARGETS,
            )?;
        }
        if !self.compiled_out_twin_ids.is_empty() {
            let twin_ids: Vec<&str> = self
                .compiled_out_twin_ids
                .iter()
                .map(|s| s.as_str())
                .collect();
            store.set_callsite_unresolved_reason(
                &twin_ids,
                crate::graph_store::CALLSITE_UNRESOLVED_REASON_CFG_TWINS,
            )?;
        }
        let external: Vec<&str> = self.external_ids.iter().map(String::as_str).collect();
        store.promote_callsite_reason_to_external(&external, "lsp_definition")?;
        Ok(())
    }

    pub(super) fn into_result(
        mut self,
        elapsed_ms: u64,
        server_health: ServerHealth,
    ) -> LspResolutionResult {
        // Files arrive in `group_by_file`'s HashMap order; sort for a stable report.
        self.unlinked
            .unlinked
            .sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
        self.unlinked.linked_despite_outside_targets.sort();
        let skipped = self.total - self.resolved - self.failed - self.outside_targets;
        LspResolutionResult {
            resolved_count: self.resolved,
            failed_count: self.failed,
            skipped_count: skipped,
            skipped_by_reason: self.skipped_by_reason(skipped),
            outside_targets_count: self.outside_targets,
            macro_sites_count: 0,
            elapsed_ms,
            server_health,
            unlinked_check: self.unlinked,
            failed_by_reason: self.failed_by_reason,
            open_by_reason: Default::default(),
        }
    }
}

#[cfg(test)]
#[path = "pass_tests.rs"]
mod tests;
