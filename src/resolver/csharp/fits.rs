//! Whether a value can be given where a type is asked, for what is known of both (ADR-0069).

use super::conversions::{relation, Relation};
use super::hierarchy::{applied, Level};
use super::library;
use super::names::is_keyword;
use super::overloads::Argument;
use super::world::{Type, TypeId, World};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Fit {
    No,
    Unknown,
    Converted,
    Same,
}

/// The word that a type parameter bound to structures has among its bounds.
const STRUCTURE: &str = "struct";

pub(super) type Generics = [(String, Vec<Type>)];

impl World {
    pub(super) fn fit(&self, argument: &Argument, to: &Type, own: &Generics) -> Fit {
        let own_bounds = |name: &String| {
            own.iter()
                .find(|(it, _)| it == name)
                .map(|(_, bounds)| bounds)
        };
        if let Type::Parameter(name) = to {
            return match (own_bounds(name), argument) {
                (Some(bounds), Argument::Of(of)) => self.fit_own(of, bounds, own),
                (Some(_), Argument::Bounded(..)) => Fit::Same,
                (None, Argument::Bounded(of, _)) if of == name => Fit::Same,
                // Nothing else is known to be of a type parameter of the code around.
                (None, Argument::Of(of)) if *of != Type::Open => Fit::No,
                (None, Argument::Lambda(..)) => Fit::No,
                _ => Fit::Unknown,
            };
        }
        match argument {
            Argument::Unknown => Fit::Unknown,
            Argument::Lambda(count, gives) => self.fit_lambda((*count, *gives), to),
            Argument::Null => self.fit_null(to),
            Argument::Of(from) => self.fit_of(from, to, own),
            Argument::Bounded(_, bounds) => {
                let best = bounds
                    .iter()
                    .map(|it| self.fit_of(it, to, own))
                    .max()
                    .unwrap_or(Fit::No);
                match to {
                    Type::Foreign(name, _) if name == "object" => Fit::Converted,
                    Type::Open => Fit::Unknown,
                    _ => best.min(Fit::Converted),
                }
            }
        }
    }

    /// The type parameter of a method becomes the type of the argument.
    fn fit_own(&self, of: &Type, bounds: &[Type], own: &Generics) -> Fit {
        match of {
            Type::Open => Fit::Unknown,
            // source: ECMA-334 §8.8.1: a `ref struct` is no type argument.
            Type::Foreign(name, _) if name == "Span" || name == "ReadOnlySpan" => Fit::No,
            _ if bounds.iter().any(|it| self.breaks(of, it, own)) => Fit::No,
            _ => Fit::Same,
        }
    }

    /// Whether `of` is certainly not what `where T : …` asks.
    fn breaks(&self, of: &Type, bound: &Type, own: &Generics) -> bool {
        match (bound, of) {
            (Type::Foreign(word, _), Type::Foreign(name, _)) if word == STRUCTURE => {
                matches!(name.as_str(), "string" | "object" | "[]" | "Nullable")
                    || library::element_of(of).is_some()
            }
            (Type::Foreign(word, _), Type::Known(id, _)) if word == STRUCTURE => {
                !self.is_value(*id)
            }
            _ => self.fit_of(of, bound, own) == Fit::No,
        }
    }

    fn fit_null(&self, to: &Type) -> Fit {
        match to {
            Type::Foreign(name, _) if name != "()" && library::is_structure(name) => Fit::No,
            Type::Known(id, _) if self.is_value(*id) => Fit::No,
            Type::Open => Fit::Unknown,
            _ => Fit::Converted,
        }
    }

    /// Whether a value of that type is no reference.
    fn is_copied(&self, of: &Type) -> bool {
        match of {
            Type::Known(id, _) => self.is_value(*id),
            Type::Foreign(name, _) => name == "Nullable" || library::is_structure(name),
            Type::Parameter(_) | Type::Open => false,
        }
    }

    /// Whether the type is copied and never null: an enumeration or a structure.
    pub(super) fn is_value(&self, id: TypeId) -> bool {
        self.types[id].is_structure || self.types[id].label == "Enum"
    }

    /// The parameters of a delegate and whether it gives a value; `None` for a type that is no delegate.
    #[allow(
        clippy::type_complexity,
        reason = "the two facts of a delegate, each of which can be unknown"
    )]
    pub(super) fn delegate(&self, of: &Type) -> Option<(Option<Vec<Type>>, Option<bool>)> {
        let Type::Known(id, given) = of else {
            return library::delegate(of);
        };
        let declared = &self.types[*id];
        let taken = declared.takes.as_ref()?;
        let taken = taken
            .iter()
            .map(|it| applied(it, &declared.generics, given))
            .collect();
        let is_void = matches!(&declared.returns, Some(Type::Foreign(name, _)) if name == "void");
        Some((Some(taken), Some(!is_void)))
    }

    fn fit_lambda(&self, (count, gives): (Option<usize>, Option<bool>), to: &Type) -> Fit {
        if let Some((taken, returns)) = self.delegate(to) {
            let is_other = |a: Option<bool>, b: Option<bool>| a.is_some() && b.is_some() && a != b;
            let other_count =
                matches!((count, &taken), (Some(count), Some(taken)) if count != taken.len());
            return match other_count || is_other(gives, returns) {
                true => Fit::No,
                // Which delegate is better depends on what the function gives.
                false => Fit::Unknown,
            };
        }
        match to {
            Type::Known(..) => Fit::No,
            // `object` takes a function since C# 10, through a type of its own.
            Type::Foreign(name, _) if name == "object" || name == "dynamic" => Fit::Unknown,
            Type::Foreign(name, _) if is_keyword(name) => Fit::No,
            Type::Foreign(name, _) if relation(name, "Delegate") == Relation::Never => Fit::No,
            _ => Fit::Unknown,
        }
    }

    /// Whether a value of the type `of` can be used where `to` is asked, for what is known of both.
    pub(super) fn is_a(&self, of: &Type, to: &Type, own: &Generics) -> bool {
        self.fit_of(of, to, own) != Fit::No
    }

    /// `own`: the type parameters of the method called, which take any type.
    pub(super) fn fit_of(&self, from: &Type, to: &Type, own: &Generics) -> Fit {
        let is_own = |it: &Type| matches!(it, Type::Parameter(name) if own.iter().any(|(own, _)| own == name));
        match (from, to) {
            (Type::Open, _) | (_, Type::Open) => Fit::Unknown,
            _ if from == to || is_own(to) => Fit::Same,
            (_, Type::Foreign(name, _)) if name == "object" || name == "dynamic" => Fit::Converted,
            (Type::Foreign(name, _), _) if name == "dynamic" => Fit::Unknown,
            (_, Type::Foreign(name, inner)) if name == "Nullable" && inner.len() == 1 => {
                let from = match from {
                    Type::Foreign(name, of) if name == "Nullable" && of.len() == 1 => &of[0],
                    from => from,
                };
                self.fit_of(from, &inner[0], own).min(Fit::Converted)
            }
            (_, Type::Parameter(_)) => Fit::No,
            (Type::Parameter(_), _) => Fit::Unknown,
            // source: ECMA-334 §19.4: the classes and interfaces of any enumeration.
            (Type::Known(id, _), Type::Foreign(name, _)) if self.types[*id].label == "Enum" => {
                match name.as_str() {
                    "Enum" | "ValueType" | "IComparable" | "IFormattable" | "IConvertible" => {
                        Fit::Converted
                    }
                    _ => Fit::No,
                }
            }
            // source: ECMA-334 §8.3.2 (every structure derives from it).
            (Type::Known(id, _), Type::Foreign(name, _))
                if name == "ValueType" && self.types[*id].is_structure =>
            {
                Fit::Converted
            }
            (Type::Known(id, given), _) => self.fit_known((*id, given.clone()), to, own),
            (Type::Foreign(..), Type::Known(id, _)) => {
                let is_constant =
                    matches!(from, Type::Foreign(name, _) if name == "int" || name == "number");
                match is_constant && self.types[*id].label == "Enum" {
                    // `0` is of any enumeration. source: ECMA-334 §10.2.4.
                    true => Fit::Unknown,
                    // No library derives from a type of this repository.
                    false => self.fit_written(from, to, own),
                }
            }
            (Type::Foreign(from, given), Type::Foreign(to, taken)) => {
                self.fit_foreign((from, given), (to, taken), own)
            }
        }
    }

    fn fit_known(&self, from: Level, to: &Type, own: &Generics) -> Fit {
        let of = Type::Known(from.0, from.1.clone());
        if let Type::Known(id, taken) = to {
            if *id == from.0 {
                return self.fit_all(&from.1, taken, own);
            }
        }
        let levels = self.levels(from, true);
        let reached = match to {
            Type::Known(to, taken) => {
                let level = levels.known.iter().find(|(id, _)| id == to);
                level.map(|(_, given)| self.fit_all(given, taken, own))
            }
            Type::Foreign(to, taken) => {
                let mut fits = levels.foreign.iter().filter_map(|it| match it {
                    Type::Foreign(name, given) if name == to && given.len() == taken.len() => {
                        Some(self.fit_all(given, taken, own))
                    }
                    Type::Foreign(name, given) if relation(name, to) != Relation::Never => {
                        Some(self.fit_foreign((name, given), (to, taken), own))
                    }
                    _ => None,
                });
                fits.next()
            }
            _ => None,
        };
        match reached {
            Some(fit) => fit.min(Fit::Converted),
            None if levels.is_open => Fit::Unknown,
            None => self.fit_written(&of, to, own),
        }
    }

    /// Through a conversion that one of the two types writes. source: ECMA-334 §10.5.4.
    fn fit_written(&self, from: &Type, to: &Type, own: &Generics) -> Fit {
        let sides = [from, to].into_iter().filter_map(|it| match it {
            Type::Known(id, given) => Some((*id, given)),
            _ => None,
        });
        let mut best = Fit::No;
        for (id, given) in sides {
            let generics = &self.types[id].generics;
            for (takes, gives) in self.conversions.get(&id).into_iter().flatten() {
                let (takes, gives) = (
                    applied(takes, generics, given),
                    applied(gives, generics, given),
                );
                let ends = self
                    .fit_plain(from, &takes, own)
                    .min(self.fit_plain(&gives, to, own));
                best = best.max(ends.min(Fit::Converted));
            }
        }
        best
    }

    /// `fit_of` for the two ends of a written conversion, which reads no other written one.
    fn fit_plain(&self, from: &Type, to: &Type, own: &Generics) -> Fit {
        let Type::Known(id, given) = from else {
            return match (from, to) {
                (Type::Foreign(..), Type::Known(..)) => Fit::No,
                _ => self.fit_of(from, to, own),
            };
        };
        let levels = self.levels((*id, given.clone()), true);
        let is_enumeration = self.types[*id].label == "Enum";
        let is_there = match to {
            _ if from == to => return Fit::Same,
            Type::Known(to, _) => levels.known.iter().any(|(id, _)| id == to),
            Type::Foreign(name, _) if name == "object" => true,
            Type::Foreign(name, inner) if name == "Nullable" && inner.first() == Some(from) => true,
            Type::Foreign(to, _) => levels
                .foreign
                .iter()
                .any(|it| matches!(it, Type::Foreign(name, _) if name == to)),
            _ => return Fit::Unknown,
        };
        match is_there {
            true => Fit::Converted,
            false if levels.is_open && !is_enumeration => Fit::Unknown,
            false => Fit::No,
        }
    }

    /// The arguments of one generic type against those of the same type elsewhere.
    fn fit_all(&self, given: &[Type], taken: &[Type], own: &Generics) -> Fit {
        if given.len() != taken.len() {
            return Fit::No;
        }
        let fits = given
            .iter()
            .zip(taken)
            .map(|(from, to)| match self.fit_of(from, to, own) {
                Fit::Same => Fit::Same,
                // `IEnumerable<Cat>` can be an `IEnumerable<Animal>`, and `IEnumerable<int>` no `IEnumerable<long>`.
                // source: ECMA-334 §18.2.3.3 (variance conversion: identity or reference).
                Fit::Converted if self.is_copied(from) || self.is_copied(to) => Fit::No,
                Fit::Converted | Fit::Unknown => Fit::Unknown,
                Fit::No if self.fit_of(to, from, own) == Fit::No => Fit::No,
                Fit::No => Fit::Unknown,
            });
        fits.min().unwrap_or(Fit::Same)
    }

    /// Two types of the library that are not the same.
    fn fit_foreign(
        &self,
        (from, given): (&str, &[Type]),
        (to, taken): (&str, &[Type]),
        own: &Generics,
    ) -> Fit {
        if from == to {
            return self.fit_all(given, taken, own);
        }
        if let Some(pairs) = library::as_pairs(from, given, taken.len()) {
            return self
                .fit_foreign(("ICollection", &pairs), (to, taken), own)
                .min(Fit::Converted);
        }
        match relation(from, to) {
            _ if from == "Nullable" => Fit::No,
            Relation::Never => Fit::No,
            Relation::Unknown => Fit::Unknown,
            Relation::Always => Fit::Converted,
            // `List<T>` is an `IList` too, which takes no argument.
            Relation::SameArguments if taken.is_empty() => Fit::Converted,
            Relation::SameArguments => self.fit_all(given, taken, own).min(Fit::Converted),
        }
    }
}
