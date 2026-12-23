//! The cells and the answers of `cloned.tsv`, which `rattle/cloned` proves.

use super::decision;

decision! {
    /// Whether a node is compared with others.
    pub(crate) answers Candidacy {
        Compared = "compared",
        Ignored = "ignored",
    }
}

decision! {
    /// How two spans of code lie.
    pub(crate) answers Meeting {
        /// Some code is in both.
        Shared = "shared",
        Apart = "apart",
    }
}

decision! {
    /// Whether a span lies in another.
    pub(crate) answers Nesting {
        Inside = "inside",
        /// Some of its code isn't in the other.
        Outside = "outside",
    }
}

decision! {
    /// What becomes of a group of copies.
    pub(crate) answers Report {
        Reported = "reported",
        /// Larger copies that are reported have each of its copies in them.
        Covered = "covered",
        /// There is one copy: no group.
        Single = "single",
    }
}

decision! {
    /// What a node of the syntax tree is.
    pub(crate) cells Node in "cloned.tsv" "candidate" {
        /// It has as many nodes as the threshold asks for.
        large_enough,
        /// It is a function, a block, a condition or a loop.
        whole_kind,
    }
    gives Candidacy
}

decision! {
    /// How the ends of two spans compare.
    pub(crate) cells Ends in "cloned.tsv" "overlap" {
        same_file,
        /// The first begins before the second ends.
        first_begins_before_end,
        /// The second begins before the first ends.
        second_begins_before_end,
    }
    gives Meeting
}

decision! {
    /// How the ends of a span compare with those of another.
    pub(crate) cells Limits in "cloned.tsv" "inside" {
        same_file,
        /// It begins before the other.
        begins_too_early,
        /// It ends after the other.
        ends_too_late,
    }
    gives Nesting
}

decision! {
    /// What is known of the copies of one shape of code.
    pub(crate) cells Copies in "cloned.tsv" "group" {
        /// There is more than one, with no code in common.
        several,
        /// One of them is in no copy that is reported already.
        some_outside,
    }
    gives Report
}
