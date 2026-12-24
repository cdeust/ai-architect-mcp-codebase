//! The cells and the answers of `absent_element.tsv`, which `rattle/absent_element` proves.

use super::decision;

decision! {
    /// What the refusal of a read is.
    pub(crate) answers Absence {
        /// The graph is older than the element: it holds nothing of it.
        OlderGraph = "older_graph",
        /// The graph was not read, and the caller must know it.
        Failed = "error",
    }
}

decision! {
    /// What is known of one refusal.
    pub(crate) cells Refusal in "absent_element.tsv" {
        /// The engine says that the graph lacks a table or a column, and which one.
        names_element,
        /// This release gives the element to a graph.
        declared,
        /// So did the first release, and each one since: no age explains that a graph lacks it.
        in_first_release,
        /// The read can be made without the element.
        readable_without,
    }
    gives Absence
}
