//! The cells of `verify_verdict.tsv`, which `rattle/verify_verdict` proves: a
//! blocking finding always blocks, one more finding never makes the verdict
//! milder, and only the absence of any finding passes.

use super::{decision, Answer};
use crate::simplification::VerifyVerdict;

impl Answer for VerifyVerdict {
    const NAMES: &'static [(&'static str, Self)] = &[
        (Self::Pass.as_str(), Self::Pass),
        (
            Self::SimplifyRecommended.as_str(),
            Self::SimplifyRecommended,
        ),
        (Self::Block.as_str(), Self::Block),
    ];

    fn name(self) -> &'static str {
        self.as_str()
    }
}

decision! {
    /// What the checks of `codebase_verify` found. The first five findings
    /// block, and the last four ask for simplification.
    pub(crate) cells Findings in "verify_verdict.tsv" {
        dangling_reference,
        new_cycle,
        security_failed,
        doc_contradicted,
        scope_incomplete,
        over_threshold,
        cloned,
        dead_symbol,
        god_node,
    }
    gives VerifyVerdict
}
