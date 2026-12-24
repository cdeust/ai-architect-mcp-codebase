//! The cells and the answers of `complexity.tsv`, which `rattle/complexity` proves.

use super::decision;

pub(crate) mod measures;

decision! {
    /// What a node adds to the counts, and how deep the nodes below it are.
    pub(crate) answers Step {
        /// The function itself adds nothing, and its body is at depth zero.
        Enter = "enter",
        /// One more path, which costs one more for each level it is at. What is below is one level
        /// deeper.
        Nest = "nest",
        /// One more path, which costs one.
        Branch = "branch",
        /// No path, but what is below is one level deeper.
        Deepen = "deepen",
        /// Nothing.
        Pass = "pass",
    }
}

decision! {
    /// Whether a node is counted with the function above it.
    pub(crate) answers Descent {
        Follow = "follow",
        /// It is a function of its own, and counted as one.
        Skip = "skip",
    }
}

decision! {
    /// What the four measures of a function say.
    pub(crate) answers Size {
        /// One of them is greater than its threshold.
        Over = "over",
        Within = "within",
    }
}

decision! {
    /// What a node of the syntax tree is.
    pub(crate) cells Node in "complexity.tsv" "node" {
        /// The node of the function that is measured.
        is_function,
        /// A condition, a loop, or what catches an error.
        nesting_branch,
        /// A case of a choice that another node opened.
        flat_branch,
        /// A binary node that evaluates its second side only sometimes.
        logical_operator,
        /// A closure, or a block passed to a call.
        nested_function,
    }
    gives Step
}

decision! {
    /// Where a node of the syntax tree stands.
    pub(crate) cells Child in "complexity.tsv" "child" {
        /// Its parent is the node of the function that is measured.
        below_function,
        /// It defines a function or a method by itself.
        standalone_function,
    }
    gives Descent
}

decision! {
    /// Which measures of a function are greater than their threshold.
    pub(crate) cells Measures in "complexity.tsv" "function" {
        cyclomatic_over,
        cognitive_over,
        nesting_over,
        lines_over,
    }
    gives Size
}
