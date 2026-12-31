//! Which method a call names, among those of one name (ADR-0069).
//!
//! An argument fits a parameter as it is, through a conversion, or not at all; a fourth answer says that the types known
//! do not tell. A method that one argument cannot fit is out. Among the others the call names the one that is better for
//! an argument and worse for none (ECMA-334 §12.6.4.3); when that is not certain, there is no answer.

use super::conversions::is_better_number;
use super::fits::Fit;
use super::hierarchy::{applied, Level};
use super::library;
use super::world::{Given, Method, MethodId, Type, World};

/// What is known of one argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Argument {
    Of(Type),
    /// A value of a type parameter in scope, with what that type must be.
    Bounded(String, Vec<Type>),
    /// A function written in place: how many parameters it has, and whether it gives a value.
    Lambda(Option<usize>, Option<bool>),
    Null,
    Unknown,
}

/// The arguments of a call, and the type arguments it writes.
#[derive(Debug, Clone, Default)]
pub(super) struct Call {
    pub(super) arguments: Vec<(Option<String>, Argument)>,
    pub(super) generics: Vec<Type>,
}

/// The outcome among the methods of one name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Choice {
    One(MethodId),
    /// Several, with nothing to tell them apart.
    Several(Vec<MethodId>),
    /// None takes such arguments.
    None,
}

fn better_number(one: &Type, other: &Type) -> bool {
    match (one, other) {
        (Type::Foreign(one, _), Type::Foreign(other, _)) => is_better_number(one, other),
        _ => false,
    }
}

/// A method that can take the arguments: how each one fits, and the type of the parameter that takes it.
struct Candidate {
    id: MethodId,
    fits: Vec<(Fit, Type)>,
    /// `params` in its expanded form.
    is_expanded: bool,
    /// A parameter is left to its default value.
    leaves_out: bool,
}

impl World {
    /// The method that `call` names among `all`, which `level` holds.
    pub(super) fn choose(&self, all: &[MethodId], level: &Level, call: &Call) -> Choice {
        let candidates: Vec<Candidate> = all
            .iter()
            .filter_map(|it| self.candidate(*it, level, call))
            .collect();
        if let [one] = candidates.as_slice() {
            return Choice::One(one.id);
        }
        let best = candidates.iter().find(|one| {
            let mut others = candidates.iter().filter(|it| it.id != one.id);
            others.all(|other| self.is_better(one, other))
        });
        match best {
            Some(best) => Choice::One(best.id),
            None if candidates.is_empty() => Choice::None,
            None => Choice::Several(candidates.iter().map(|it| it.id).collect()),
        }
    }

    fn candidate(&self, id: MethodId, level: &Level, call: &Call) -> Option<Candidate> {
        let method = &self.methods[id];
        if !call.generics.is_empty() && call.generics.len() != method.generics.len() {
            return None;
        }
        let mut found = Candidate {
            id,
            fits: Vec::with_capacity(call.arguments.len()),
            is_expanded: false,
            leaves_out: false,
        };
        let mut filled = vec![false; method.parameters.len()];
        for (at, (name, argument)) in call.arguments.iter().enumerate() {
            let at = match name {
                Some(name) => method.parameters.iter().position(|it| it.name == *name)?,
                None => at,
            };
            // Past the last parameter, `params` takes the rest.
            let last = method.parameters.len().checked_sub(1)?;
            let parameter = &method.parameters[at.min(last)];
            if at > last && !parameter.is_rest {
                return None;
            }
            filled[at.min(last)] = true;
            let of = applied(&parameter.of, &self.types[level.0].generics, &level.1);
            let of = applied(&of, &method.generics, &call.generics);
            let is_many = call.arguments.len() > method.parameters.len();
            let (fit, of) = self.fit_parameter(
                argument,
                (parameter, of),
                method,
                (is_many, &mut found.is_expanded),
            );
            if fit == Fit::No {
                return None;
            }
            found.fits.push((fit, of));
        }
        for (parameter, filled) in method.parameters.iter().zip(filled) {
            if !filled && !parameter.is_optional && !parameter.is_rest {
                return None;
            }
            found.leaves_out |= !filled && parameter.is_optional;
            found.is_expanded |= !filled && parameter.is_rest;
        }
        Some(found)
    }

    /// How `argument` fits a parameter. `params T[]` takes one array as it is, or each argument as an element.
    fn fit_parameter(
        &self,
        argument: &Argument,
        (parameter, of): (&Given, Type),
        method: &Method,
        (is_many, is_expanded): (bool, &mut bool),
    ) -> (Fit, Type) {
        let whole = self.fit(argument, &of, &method.generics);
        if !parameter.is_rest || (!is_many && whole >= Fit::Converted) {
            return (whole, of);
        }
        let element = library::element_of(&of).unwrap_or(Type::Open);
        let one = self.fit(argument, &element, &method.generics);
        if !is_many && whole == Fit::Unknown && one < Fit::Converted {
            return (Fit::Unknown, of);
        }
        *is_expanded = true;
        (one, element)
    }

    /// Whether `one` is better for an argument, or by its form when both take the same types, and worse for none.
    fn is_better(&self, one: &Candidate, other: &Candidate) -> bool {
        let (mut is_ahead, mut is_even) = (false, true);
        for ((fit, taken), (other_fit, other_taken)) in one.fits.iter().zip(&other.fits) {
            if taken == other_taken {
                continue;
            }
            let is_open = |it: &Type| matches!(it, Type::Parameter(_));
            match (fit, other_fit) {
                (Fit::Same, Fit::Converted | Fit::Unknown) => is_ahead = true,
                // Both take the very type of the argument, one of them through a type parameter.
                (Fit::Same, Fit::Same) if is_open(taken) || is_open(other_taken) => {}
                (Fit::Same, Fit::Same) => is_even = false,
                (Fit::Converted, Fit::Converted | Fit::Unknown)
                    if better_number(taken, other_taken) =>
                {
                    is_ahead = true
                }
                (Fit::Converted, Fit::Converted) => {
                    match (
                        self.fit_of(taken, other_taken, &[]),
                        self.fit_of(other_taken, taken, &[]),
                    ) {
                        (Fit::Converted, Fit::No | Fit::Unknown) => is_ahead = true,
                        (Fit::No, Fit::No) => is_even = false,
                        _ => return false,
                    }
                }
                _ => return false,
            }
        }
        // source: ECMA-334 §12.6.4.3, the rules for equivalent parameter types.
        let form = |it: &Candidate| {
            (
                !self.methods[it.id].generics.is_empty(),
                it.is_expanded,
                it.leaves_out,
            )
        };
        is_ahead || (is_even && form(one) < form(other))
    }
}
