//! The cells and the answers of `graph_boundary.tsv`, which `rattle/graph_boundary` proves.

use super::decision;

decision! {
    /// How far a set of dependents goes. For `detect_changes`, a part of the diff that reaches no indexed symbol, that
    /// could not be read or that is binary makes a lower bound too (issue #446).
    pub answers Boundary {
        /// Nothing that was read can hide a dependent. What was not read can (ADR-0072).
        NoKnownGap = "no-known-gap",
        /// There may be more.
        LowerBound = "lower-bound",
    }
}

decision! {
    /// What the graph has for a symbol.
    pub(crate) cells Symbol in "graph_boundary.tsv" "symbol" {
        /// It is called through a trait, and the graph cannot list these calls.
        is_dispatched,
        /// A dependent was found by a rule that can be wrong.
        has_a_guessed_edge,
        /// A call that was not resolved names it, or names nothing and may reach it (ADR-0068).
        is_called_openly,
        /// It is a file, and the graph was built without the links between files.
        is_an_unread_file,
        /// Another item has its name under another `cfg`.
        has_a_twin,
    }
    gives Boundary
}

decision! {
    /// What was read of a diff.
    pub(crate) cells Change in "graph_boundary.tsv" "change" {
        /// A changed symbol may have more dependents.
        some_symbol_is_lower,
        /// A part of the diff reaches no symbol of the graph.
        some_part_is_unread,
        /// So it is for the graph of the version before.
        base_is_lower,
    }
    gives Boundary
}

decision! {
    /// The answer for one symbol, before it is given.
    pub(crate) cells Impact in "graph_boundary.tsv" "impact" {
        /// The graph says so of the symbol.
        is_lower,
        /// Another repository calls something of this name, or its graph did not answer.
        has_foreign_callers,
        /// The coverage record is there, and has no gap.
        is_covered,
    }
    gives Boundary
}

decision! {
    /// What a list of callers is worth.
    pub(crate) answers Completeness {
        NoKnownGap = "no_known_gap",
        /// None was found, and there may be some.
        NoneFound = "none_found",
        SomeFound = "found_more_may_exist",
    }
}

decision! {
    /// The callers of the answer.
    pub(crate) cells Callers in "graph_boundary.tsv" "callers" {
        has_no_known_gap,
        some_caller,
    }
    gives Completeness
}
