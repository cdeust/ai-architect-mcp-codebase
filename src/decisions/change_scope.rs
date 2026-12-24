//! The cells and the answers of `change_scope.tsv`, which `rattle/change_scope` proves.

use super::decision;

decision! {
    /// How the change is delimited.
    pub(crate) answers Scope {
        /// By the text of a diff.
        ByDiff = "by_diff",
        /// By two commits.
        ByRefs = "by_refs",
        /// By nothing: only what the graphs show is known to have changed.
        Incomplete = "incomplete",
        /// Refused: one commit delimits nothing.
        OneRefMissing = "one_ref_missing",
        /// Refused: a diff and commits could say two different things.
        TwoSelectors = "two_selectors",
    }
}

decision! {
    /// Which selectors the caller gave.
    pub(crate) cells Selectors in "change_scope.tsv" {
        /// The text of a diff, not blank.
        diff_given,
        base_given,
        head_given,
    }
    gives Scope
}
