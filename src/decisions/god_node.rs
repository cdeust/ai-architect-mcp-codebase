//! The cells and the answers of `god_node.tsv`, which `rattle/god_node` proves.

use super::decision;

decision! {
    /// What the symbol gets among the god nodes.
    pub(crate) answers Page {
        /// It is not one.
        Ordinary = "ordinary",
        /// It is one, and gets no page: the graph gives it no place in the source.
        Unanchored = "unanchored",
        /// It has a page, as in the graph before the change.
        Known = "known",
        /// It has a page, and had none.
        New = "new",
    }
}

decision! {
    /// What is measured of one symbol.
    pub(crate) cells Symbol in "god_node.tsv" {
        /// It has more edges than the fence of its graph.
        beyond_fence,
        /// The graph gives its file and line.
        located,
        /// It had a page in the graph before the change.
        had_page,
    }
    gives Page
}
