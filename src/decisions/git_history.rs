//! The cells and the answers of `git_history.tsv`, which `rattle/git_history` proves.

use super::decision;

decision! {
    /// Which commits are read.
    pub(crate) answers Run {
        /// Those since the last run.
        Incremental = "incremental",
        /// All those of the year.
        Full = "full",
    }
}

decision! {
    /// What the last run left.
    pub(crate) cells Before in "git_history.tsv" "run" {
        /// The caller did not ask for the whole history.
        may_continue,
        /// Its record can be read, and has the present format.
        is_there,
        /// Its last commit is in the history of this one.
        is_an_ancestor,
    }
    gives Run
}

decision! {
    /// What a commit is for the coupling of its files.
    pub(crate) answers Part {
        /// It touches no file that the graph can hold.
        Outside = "outside",
        Coupling = "coupling",
        /// It touches too many files to couple them.
        Sweep = "sweep",
    }
}

decision! {
    /// The files of a commit, in what is indexed.
    pub(crate) cells Commit in "git_history.tsv" "commit" {
        has_a_file,
        has_too_many,
    }
    gives Part
}

decision! {
    pub(crate) answers Tie {
        Tied = "tied",
        Untied = "untied",
    }
}

decision! {
    /// Two files that some commits changed together.
    pub(crate) cells Pair in "git_history.tsv" "pair" {
        is_frequent,
        /// They change together often enough for how often they change.
        is_strong,
        /// The graph has both.
        both_are_held,
    }
    gives Tie
}

decision! {
    /// A commit and its first parent.
    pub(crate) cells Parent in "git_history.tsv" "parent" {
        /// This run adds the commit.
        child_is_new,
        parent_is_new,
        /// The graph had it before.
        child_was_held,
        parent_was_held,
    }
    gives Tie
}

decision! {
    /// What became of a file.
    pub(crate) answers Kind {
        Added = "added",
        Deleted = "deleted",
        Modified = "modified",
    }
}

decision! {
    /// What git says of a file of the commit.
    pub(crate) cells Entry in "git_history.tsv" "file" {
        is_new,
        is_deleted,
    }
    gives Kind
}

decision! {
    /// How much of a symbol a commit changed.
    pub(crate) answers Extent {
        Whole = "whole",
        Lines = "lines",
        Untouched = "untouched",
    }
}

decision! {
    /// A symbol of that file.
    pub(crate) cells Range in "git_history.tsv" "symbol" {
        of_a_modified_file,
        has_a_changed_line,
    }
    gives Extent
}
