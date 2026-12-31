//! What the type parameters of a method stand for in one call, and the types that follow from it (ADR-0069).

use super::hierarchy::{applied, Level};
use super::library;
use super::members::{Bound, Found};
use super::overloads::{Argument, Call};
use super::world::{MethodId, Type, World};

impl World {
    /// The method `id` of `level`, with the type arguments that `call` writes or that its arguments tell.
    // source: ECMA-334 §12.6.3 (type inference): its first phase, on the arguments whose type is known.
    pub(super) fn bound(&self, id: MethodId, level: &Level, call: &Call) -> Bound {
        let method = &self.methods[id];
        let mut given = vec![Type::Open; method.generics.len()];
        if call.generics.len() == given.len() {
            given.clone_from(&call.generics);
        } else {
            for (at, (name, argument)) in call.arguments.iter().enumerate() {
                let by_name = |name: &String| method.parameters.iter().find(|it| it.name == *name);
                let parameter = name
                    .as_ref()
                    .map_or_else(|| method.parameters.get(at), by_name);
                let Some(parameter) = parameter else {
                    continue;
                };
                let of = match argument {
                    Argument::Of(of) => of.clone(),
                    Argument::Bounded(name, _) => Type::Parameter(name.clone()),
                    _ => continue,
                };
                let is_one = parameter.is_rest && library::element_of(&of).is_none();
                let element = library::element_of(&parameter.of).filter(|_| is_one);
                self.infer(
                    element.as_ref().unwrap_or(&parameter.of),
                    &of,
                    &method.generics,
                    &mut given,
                );
            }
        }
        Bound {
            id,
            level: level.clone(),
            given,
            is_extension: false,
        }
    }

    /// Reads the type arguments that make `written` the type `of`.
    fn infer(
        &self,
        written: &Type,
        of: &Type,
        generics: &[(String, Vec<Type>)],
        given: &mut [Type],
    ) {
        let (written, of) = match (written, of) {
            (Type::Parameter(name), of) => {
                let at = generics.iter().position(|(own, _)| own == name);
                if let Some(slot) = at
                    .and_then(|at| given.get_mut(at))
                    .filter(|it| **it == Type::Open)
                {
                    *slot = of.clone();
                }
                return;
            }
            (Type::Foreign(a, written), Type::Foreign(b, of)) if a == b => (written, of.clone()),
            // `IEnumerable<T>` takes a list or an array of its elements.
            (Type::Foreign(name, written), Type::Foreign(..))
                if written.len() == 1 && name == "IEnumerable" =>
            {
                (written, library::element_of(of).into_iter().collect())
            }
            (Type::Known(_, inner) | Type::Foreign(_, inner), Type::Known(id, arguments)) => {
                (inner, self.seen_as((*id, arguments.clone()), written))
            }
            _ => return,
        };
        for (written, of) in written.iter().zip(&of) {
            self.infer(written, of, generics, given);
        }
    }

    /// The arguments of the base or interface `wanted` of a type; none when it is no base of it.
    fn seen_as(&self, of: Level, wanted: &Type) -> Vec<Type> {
        let levels = self.levels(of, true);
        let found = match wanted {
            Type::Known(id, _) => levels
                .known
                .into_iter()
                .find(|it| it.0 == *id)
                .map(|it| it.1),
            Type::Foreign(name, _) => levels.foreign.into_iter().find_map(|it| match it {
                Type::Foreign(own, of) if own == *name => Some(of),
                _ => None,
            }),
            _ => None,
        };
        found.unwrap_or_default()
    }

    /// The type `of` of a member of the method, as the call sees it.
    fn as_called(&self, of: &Type, bound: &Bound) -> Type {
        let of = applied(of, &self.types[bound.level.0].generics, &bound.level.1);
        applied(&of, &self.methods[bound.id].generics, &bound.given)
    }

    /// The type of the result, when all the methods found agree on it.
    pub(super) fn result(&self, found: &Found) -> Option<Type> {
        match found {
            Found::One(bound) => Some(self.as_called(&self.methods[bound.id].returns, bound)),
            Found::Function(id) => self.functions.get(id).cloned(),
            Found::Several(all) => agreed(
                all.iter()
                    .map(|it| self.as_called(&self.methods[it.id].returns, it)),
            ),
            _ => None,
        }
    }

    /// The type of the parameter that takes the argument `at` (its place, or its name), when they agree on it.
    pub(super) fn taken(&self, all: &[Bound], at: &str) -> Option<Type> {
        agreed(all.iter().map(|bound| {
            let parameters = &self.methods[bound.id].parameters;
            let place = at
                .parse::<usize>()
                .map(|at| at + usize::from(bound.is_extension));
            let parameter = match place {
                Ok(at) => parameters
                    .get(at)
                    .or_else(|| parameters.last().filter(|it| it.is_rest)),
                Err(_) => parameters.iter().find(|it| it.name == at),
            };
            let Some(parameter) = parameter else {
                return Type::Open;
            };
            match library::element_of(&parameter.of).filter(|_| parameter.is_rest) {
                Some(element) => self.as_called(&element, bound),
                None => self.as_called(&parameter.of, bound),
            }
        }))
    }
}

/// The one type of `all`, when there is one.
fn agreed(mut all: impl Iterator<Item = Type>) -> Option<Type> {
    let first = all.next()?;
    all.all(|it| it == first).then_some(first)
}
