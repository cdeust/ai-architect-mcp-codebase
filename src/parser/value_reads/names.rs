//! A name that a file reads as a value, and how the graph spells it.

use super::Scope;

/// A name that is read, by how it is written.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Name {
    /// Alone: a function, or what the scope binds.
    Bare(String),
    /// Alone, where a method can be named without its object.
    BareOrMember(String),
    /// Behind the dot of a value or of a module.
    Member(String),
    /// After the segment of a path.
    Path(String, String),
    /// By a selector of Objective-C: the first word of it, which only names a method of Swift.
    SwiftMember(String),
}

/// What a name starts with when only a method of Swift can be meant.
pub(crate) const SWIFT_ONLY: &str = "@swift.";

impl Name {
    pub(super) fn spelled(self) -> Vec<String> {
        match self {
            Name::Bare(name) => vec![name],
            Name::BareOrMember(name) => vec![format!(".{name}"), name],
            Name::Member(name) => vec![format!(".{name}")],
            Name::Path(owner, name) => vec![format!("{owner}::{name}")],
            Name::SwiftMember(name) => vec![format!("{SWIFT_ONLY}{name}")],
        }
    }

    pub(super) fn is_bound_in(&self, scope: &Scope) -> bool {
        let is_its_own = |name| scope.bound.contains(name) && !scope.around.contains(name);
        self.alone().is_some_and(is_its_own)
    }

    pub(super) fn is_free_in(&self, scope: &Scope) -> bool {
        self.alone().is_some_and(|name| scope.free.contains(name))
    }

    /// The name when it stands alone, as that of a variable does.
    fn alone(&self) -> Option<&str> {
        match self {
            Name::Bare(name) | Name::BareOrMember(name) => Some(name),
            Name::Member(_) | Name::Path(..) | Name::SwiftMember(_) => None,
        }
    }
}
