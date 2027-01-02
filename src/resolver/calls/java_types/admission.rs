//! What is known of a choice, and whether that makes it certain: the facts of `rattle/java_binding`, which decides.
use super::members::Candidate;
use super::relate::Phase;
use super::walk::{Bound, Target};
use super::world::World;
use crate::decisions::java_binding::Binding;

/// The method that a call means, and what is known of the choice.
pub(super) struct Choice {
    pub(super) index: usize,
    pub(super) phase: Phase,
    /// Each candidate was read, or the types of the arguments are those of the parameters: none could be better.
    pub(super) whole: bool,
    /// The arguments are proved to fit, or to do so whenever they fit another candidate.
    pub(super) applies: bool,
    /// None of the others that the arguments may fit is as specific (JLS §15.12.2.5).
    pub(super) alone: bool,
}

impl Choice {
    /// A choice whose arguments are only likely to fit.
    pub(super) fn likely(self) -> Self {
        let applies = false;
        Choice { applies, ..self }
    }

    /// Whether a compiler can make no other.
    pub(super) fn is_sure(&self) -> bool {
        self.whole && self.applies && self.alone
    }

    /// What is known of `one`, which this choice means. The walk adds whether the source around the call is whole, and the
    /// world whether the class has a copy.
    pub(super) fn of(&self, one: &Candidate, receiver_known: bool) -> Binding {
        Binding {
            receiver_known,
            candidates_whole: self.whole,
            visible: !one.may_be_hidden,
            applicable: self.applies,
            most_specific: self.alone,
            source_whole: true,
            elsewhere: false,
            only_copy: true,
        }
    }
}

/// What is known of the default constructor of a class that declares none (JLS §8.8.9): there is one, it takes nothing, and
/// it is as accessible as its class. `whole`: the source shows that the class declares none.
pub(super) fn of_default_constructor(whole: bool) -> Binding {
    Binding {
        source_whole: true,
        receiver_known: true,
        elsewhere: false,
        candidates_whole: whole,
        visible: true,
        applicable: true,
        most_specific: true,
        only_copy: true,
    }
}

/// What is known of a call when no declaration of the project was found for it.
pub(super) fn of_outside(receiver_known: bool, elsewhere: bool) -> Binding {
    Binding {
        source_whole: true,
        receiver_known,
        elsewhere,
        ..Binding::default()
    }
}

impl Bound {
    /// Whether a compiler binds the site to this target and to no other.
    pub(super) fn is_certain(&self, world: &World) -> bool {
        let only_copy = match self.target {
            Target::Method(id) => world.is_the_one(id.class, self.file),
            Target::Class(id) => world.is_the_one(id, self.file),
            // The project holds no class of that name.
            Target::Outside | Target::Unknown => true,
        };
        let facts = Binding {
            only_copy,
            // It proves nothing of a declaration of the project.
            elsewhere: self.facts.elsewhere && self.target == Target::Outside,
            ..self.facts
        };
        facts.is_certain()
    }
}
