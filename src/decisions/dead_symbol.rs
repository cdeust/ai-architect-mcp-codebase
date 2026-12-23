//! The cells and the answers of `dead_symbol.tsv`, which `rattle/dead_symbol` proves.

use super::decision;

decision! {
    /// Who can name what a declaration declares.
    pub(crate) answers Access {
        /// Code that the graph doesn't hold: a caller outside, a test runner, a trait.
        Reachable = "reachable",
        /// Only code of its own module.
        Private = "private",
    }
}

decision! {
    /// What is known of a symbol's use.
    pub(crate) answers Life {
        /// It isn't a function or a method, or the graph has no declaration of it.
        Ignored = "ignored",
        /// Something uses it, or something outside the graph can.
        Alive = "alive",
        /// Nothing is known to use it, but a call that nobody resolved has its name.
        Suppressed = "suppressed",
        /// Nothing uses it, and nothing can that the graph wouldn't show.
        Dead = "dead",
    }
}

decision! {
    /// What the graph says of one declaration.
    pub(crate) cells Declaration in "dead_symbol.tsv" "declaration" {
        /// The system or a framework calls it.
        entry_point,
        /// It is in a test, a benchmark, an example or a proof.
        test_code,
        /// Its visibility is one of the words that open it to other modules.
        public_word,
        visibility_recorded,
        /// Its language writes nothing on a private declaration.
        silence_is_private,
        /// It answers calls to a trait.
        trait_method,
        /// A runner finds it by its name.
        runner_name,
    }
    gives Access
}

decision! {
    /// What the graph says of one symbol that the change adds.
    pub(crate) cells Symbol in "dead_symbol.tsv" "symbol" {
        /// It is a function or a method.
        callable,
        /// The graph has a declaration of it.
        declared,
        /// One of its declarations is reachable.
        reachable,
        /// An edge of the graph calls or imports it.
        referenced,
        /// A call that nobody resolved has its name.
        name_unresolved,
    }
    gives Life
}
