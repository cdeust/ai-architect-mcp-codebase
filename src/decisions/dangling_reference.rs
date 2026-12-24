//! The cells and the answers of `dangling_reference.tsv`, which `rattle/dangling_reference` proves.

use super::decision;

decision! {
    /// What the edge is to the comparison of two graphs.
    pub(crate) answers Reference {
        /// The comparison doesn't read it.
        Ignored = "ignored",
        Whole = "whole",
        /// Its target is named, and no node has that name.
        Dangling = "dangling",
    }
}

decision! {
    /// What the graph says of one edge.
    pub(crate) cells Edge in "dangling_reference.tsv" {
        /// Both ends are of kinds that the comparison follows from one graph to the next.
        compared_kinds,
        source_named,
        target_named,
        /// A node of the graph has the target's name.
        target_present,
    }
    gives Reference
}
