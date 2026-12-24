//! The verdict of the findings, and the reason that each gives for it.

use crate::decisions::verify_verdict::Findings;

use super::schema::{
    SimplificationThresholds, VerifyDocClaimsSummary, VerifySecuritySummary, VerifySemanticSummary,
    VerifySimplificationFindings, VerifyVerdict,
};

/// What each analysis found, with what it reports.
#[derive(Clone, Copy)]
pub(super) struct Evidence<'a> {
    pub found: Findings,
    pub semantic: &'a VerifySemanticSummary,
    /// The cycles through several nodes that the change brings.
    pub new_cycles: usize,
    pub security: &'a VerifySecuritySummary,
    pub docs: Option<&'a VerifyDocClaimsSummary>,
    pub simplification: &'a VerifySimplificationFindings,
    pub thresholds: &'a SimplificationThresholds,
}

impl Evidence<'_> {
    /// The verdict, with the reasons of the findings that lead to it.
    pub(super) fn judge(&self) -> Result<(VerifyVerdict, Vec<String>), String> {
        let verdict = self.found.decide()?;
        let reasons = match verdict {
            VerifyVerdict::Block => keep_found(self.block_reasons()),
            VerifyVerdict::SimplifyRecommended => keep_found(self.simplification_reasons()),
            VerifyVerdict::Pass => Vec::new(),
        };
        Ok((verdict, reasons))
    }

    fn block_reasons(&self) -> [(bool, String); 5] {
        let found = self.found;
        let contradicted = self.docs.map_or(0, |docs| docs.contradicted.len());
        [
            (found.dangling_reference, format!(
                "semantic_diff detected {} dangling reference(s)",
                self.semantic.dangling_references
            )),
            (found.new_cycle, format!(
                "semantic_diff detected {} new multi-node dependency cycle(s)",
                self.new_cycles
            )),
            (found.security_failed, format!(
                "security_gates failed with {} critical flag(s)",
                self.security.critical_count
            )),
            (found.doc_contradicted, format!(
                "doc_claims found {contradicted} contradicted documentation claim(s)"
            )),
            (found.scope_incomplete,
                "no 'diff' or 'base_ref'+'head_ref' selector provided: cannot verify existing symbols whose line spans and graph properties did not change".to_string(),
            ),
        ]
    }

    fn simplification_reasons(&self) -> [(bool, String); 4] {
        let Self {
            found,
            simplification,
            thresholds,
            ..
        } = *self;
        [
            (
                found.over_threshold,
                format!(
                    "{} function(s) exceed complexity/size thresholds",
                    simplification.complexity_findings.len()
                ),
            ),
            (
                found.cloned,
                format!(
                    "{} structural AST clone group(s) detected in touched files",
                    simplification.clone_groups.len()
                ),
            ),
            (
                found.dead_symbol,
                format!(
                    "{} newly added unreferenced private symbol(s) (limit {})",
                    simplification.dead_symbols.len(),
                    thresholds.max_dead_symbols_added
                ),
            ),
            (
                found.god_node,
                format!(
                    "{} new god node(s) introduced (limit {})",
                    simplification.god_node_delta.added.len(),
                    thresholds.max_god_nodes_added
                ),
            ),
        ]
    }
}

fn keep_found<const N: usize>(reasons: [(bool, String); N]) -> Vec<String> {
    reasons
        .into_iter()
        .filter_map(|(is_found, reason)| is_found.then_some(reason))
        .collect()
}
