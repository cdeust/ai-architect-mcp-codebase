//! The cells and the answers of `java_binding.tsv`, which `rattle/java_binding` proves.

use super::decision;

decision! {
    /// What the graph says of a call and of what it is bound to.
    pub(crate) answers Admission {
        /// The compiler can make no other choice.
        Certain = "certain",
        /// The call may mean something else.
        Likely = "likely",
    }
}

decision! {
    /// What the resolver knows of one call, and of the declaration that it found.
    pub(crate) cells Binding in "java_binding.tsv" {
        /// The parser left out nothing of the source around the call.
        source_whole,
        /// The type that the call is made on was read, or the class whose body it is in.
        receiver_known,
        /// Every declaration that the call may mean, read or not, is of no source of the project.
        elsewhere,
        /// No declaration that was not read could be chosen.
        candidates_whole,
        /// The declaration is accessible from the call, and nothing hides it.
        visible,
        /// The arguments fit its parameters, or do whenever they fit those of another one: the source compiles.
        applicable,
        /// No other declaration that the arguments may fit is as specific.
        most_specific,
        /// The project holds no other copy of its class that the call may mean.
        only_copy,
    }
    gives Admission
}

impl Binding {
    /// Whether the table admits the call as certain. Without its row, which a test finds, nothing is.
    pub(crate) fn is_certain(self) -> bool {
        self.decide() == Ok(Admission::Certain)
    }
}
