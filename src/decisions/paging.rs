//! The cells and the answers of `paging.tsv`, which `rattle/paging` proves.

use super::decision;

decision! {
    /// Where an entry goes.
    pub(crate) answers Room {
        /// On this page.
        Placed = "placed",
        /// It begins the next page.
        Later = "later",
    }
}

decision! {
    /// The next entry of the list.
    pub(crate) cells Entry in "paging.tsv" "entry" {
        /// The page is empty so far.
        is_first,
        /// The page has room for it.
        fits,
    }
    gives Room
}

decision! {
    pub(crate) answers End {
        /// Another page follows.
        More = "more",
        Last = "last",
    }
}

decision! {
    /// What is left after a page.
    pub(crate) cells Rest in "paging.tsv" "end" {
        /// The list has an entry that no page so far holds.
        some_left,
        /// The engine was asked for a number of rows, and has more.
        engine_stopped,
    }
    gives End
}

decision! {
    /// Where a page of the prepared input comes from, or why there is none.
    pub(crate) answers Source {
        /// The graph is read, and the whole input is kept for the pages after this one.
        Prepare = "prepare",
        /// The input that the first page kept.
        Kept = "kept",
        Missing = "missing",
        /// It comes from another graph.
        OtherGraph = "other_graph",
    }
}

decision! {
    /// A request for a page of the prepared input.
    pub(crate) cells Request in "paging.tsv" "source" {
        /// It asks for the first page.
        begins,
        /// An earlier call kept an input here, and it can be read.
        some_kept,
        of_this_graph,
    }
    gives Source
}
