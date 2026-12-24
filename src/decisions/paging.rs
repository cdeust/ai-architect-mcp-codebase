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
    /// Where a page of a costly result comes from, or why there is none: the prepared input, or the clusters of a graph.
    pub(crate) answers Source {
        /// The result is made, and kept whole for the pages after this one.
        Prepare = "prepare",
        /// The result that the first page kept.
        Kept = "kept",
        Missing = "missing",
        /// It was made for another request: from another graph, or at another resolution.
        OtherRequest = "other_request",
    }
}

decision! {
    /// A request for a page of such a result.
    pub(crate) cells Request in "paging.tsv" "source" {
        /// It asks for the first page.
        begins,
        /// An earlier call kept a result here, and it can be read.
        some_kept,
        of_this_request,
    }
    gives Source
}
