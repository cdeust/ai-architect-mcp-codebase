//! Access to the members of a class (JLS §6.6), and their inheritance (§8.2).
use super::members::Asked;
use super::relate::{sure, Fit};
use super::types::ClassId;
use super::world::World;
use crate::java_unit::{Mods, CONSTRUCTOR};

/// What stands before the name of a member, as far as the access to a protected one reads it (JLS §6.6.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Through {
    /// Nothing, or `super`. For a constructor: `super(..)`, or an instance creation with a body.
    Itself,
    /// A value, or the type of a method reference. For a constructor: an instance creation without a body.
    Value,
}

impl World<'_> {
    /// Whether the member of `owner` with these modifiers is one of `class` that the asking place can reach. Maybe: a
    /// superclass that no source shows decides.
    pub(super) fn reaches(
        &self,
        (owner, mods): (ClassId, Mods),
        class: ClassId,
        asked: Asked,
    ) -> Fit {
        if mods.has(Mods::PRIVATE) {
            // A private member is not inherited, and the whole top level class can reach it.
            return sure(owner == class && self.outermost(owner) == self.outermost(asked.from));
        }
        if mods.has(Mods::PUBLIC) {
            return Fit::Yes;
        }
        if self.package(owner) == self.package(asked.from) {
            return sure(mods.has(Mods::PROTECTED) || self.hands_down(owner, class));
        }
        if !mods.has(Mods::PROTECTED) {
            return Fit::No;
        }
        if asked.name == CONSTRUCTOR {
            return sure(asked.through == Through::Itself);
        }
        // JLS §6.6.2.1: the body of a subclass reaches it, through a value of that subclass alone unless it is static.
        let needs_value = asked.through == Through::Value && !mods.has(Mods::STATIC);
        let mut best = Fit::No;
        let mut around = Some(asked.from);
        while let Some(it) = around {
            let mut fit = self.inherits_from(it, owner);
            if needs_value {
                fit = fit.min(self.inherits_from(class, it));
            }
            best = best.max(fit);
            around = self.parent(it);
        }
        best
    }

    /// Whether `class` is `above`, or one of its subclasses.
    fn inherits_from(&self, class: ClassId, above: ClassId) -> Fit {
        if self.ancestor(class, above).is_some() {
            return Fit::Yes;
        }
        sure(self.ancestry(class).is_cut).min(Fit::Maybe)
    }

    /// JLS §8.2: a member with package access goes down to a class through superclasses of its own package alone.
    fn hands_down(&self, owner: ClassId, class: ClassId) -> bool {
        let above = self.ancestry(class).all.iter().map(|it| it.0);
        let mut between = above.take_while(|it| *it != owner && !self.is_interface(*it));
        between.all(|it| self.package(it) == self.package(owner))
    }

    /// Whether a type declared in `owner` is a member of its subclass `class` (JLS §8.5).
    pub(super) fn inherits_type(&self, (owner, mods): (ClassId, Mods), class: ClassId) -> bool {
        if self.is_interface(owner) || mods.has(Mods::PUBLIC.with(Mods::PROTECTED)) {
            return true;
        }
        !mods.has(Mods::PRIVATE) && self.hands_down(owner, class)
    }
}
