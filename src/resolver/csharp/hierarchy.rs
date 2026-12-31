//! A type with its bases, and what a member of it is worth (ADR-0069).

use super::world::{Type, TypeId, World};

/// The most types read along the bases of one type: a cycle ends there.
// source: ADR-0069, a bound on the walk.
const MOST_BASES: usize = 64;

/// A type of the repository with the arguments its type parameters take.
pub(super) type Level = (TypeId, Vec<Type>);

/// A type and its bases, the nearest first.
#[derive(Debug, Default)]
pub(super) struct Levels {
    pub(super) known: Vec<Level>,
    /// The bases that the repository does not declare.
    pub(super) foreign: Vec<Type>,
    /// A base that was not decided.
    pub(super) is_open: bool,
}

impl Levels {
    /// Whether a member can come from a class that was not read. A foreign interface brings none.
    pub(super) fn may_hold_more(&self) -> bool {
        self.is_open || self.foreign.iter().any(|it| !is_interface_name(it))
    }
}

/// `IDisposable`: the convention by which .NET names each interface.
// source: learn.microsoft.com/dotnet/standard/design-guidelines/names-of-classes-structs-and-interfaces.
fn is_interface_name(of: &Type) -> bool {
    let Type::Foreign(name, _) = of else {
        return false;
    };
    let mut letters = name.chars();
    letters.next() == Some('I') && letters.next().is_some_and(char::is_uppercase)
}

/// `of` with each type parameter of `generics` replaced by its argument.
pub(super) fn applied(of: &Type, generics: &[(String, Vec<Type>)], arguments: &[Type]) -> Type {
    let inner = |all: &[Type]| {
        all.iter()
            .map(|it| applied(it, generics, arguments))
            .collect()
    };
    match of {
        Type::Parameter(name) => {
            let at = generics.iter().position(|(own, _)| own == name);
            at.and_then(|at| arguments.get(at))
                .cloned()
                .unwrap_or_else(|| of.clone())
        }
        Type::Known(id, all) => Type::Known(*id, inner(all)),
        Type::Foreign(name, all) => Type::Foreign(name.clone(), inner(all)),
        Type::Open => Type::Open,
    }
}

impl World {
    /// The type itself, as its own code sees it: its type parameters stand for themselves.
    pub(super) fn itself(&self, id: TypeId) -> Level {
        let generics = &self.types[id].generics;
        (
            id,
            generics
                .iter()
                .map(|(name, _)| Type::Parameter(name.clone()))
                .collect(),
        )
    }

    /// `level` and its bases. A class does not take the members of the interfaces it implements, so they come only
    /// when `with_interfaces`, or when `level` is an interface.
    pub(super) fn levels(&self, level: Level, with_interfaces: bool) -> Levels {
        let mut found = Levels::default();
        let is_interface = |id: TypeId| self.types[id].label == "Trait";
        let all = with_interfaces || is_interface(level.0);
        let mut next = std::collections::VecDeque::from([level]);
        while let Some((id, arguments)) = next.pop_front() {
            if found.known.len() >= MOST_BASES {
                found.is_open = true;
                break;
            }
            if found.known.iter().any(|(seen, _)| *seen == id) {
                continue;
            }
            for base in &self.types[id].bases {
                match applied(base, &self.types[id].generics, &arguments) {
                    Type::Known(base, given) if all || !is_interface(base) => {
                        next.push_back((base, given))
                    }
                    Type::Known(..) => {}
                    Type::Foreign(name, given) => found.foreign.push(Type::Foreign(name, given)),
                    Type::Parameter(_) | Type::Open => found.is_open = true,
                }
            }
            found.known.push((id, arguments));
        }
        found
    }

    /// The type of the field or property `name` of a type, from the nearest level that has one.
    pub(super) fn value_in(&self, levels: &Levels, name: &str) -> Option<Type> {
        levels.known.iter().find_map(|(id, arguments)| {
            let declared = &self.types[*id];
            let of = declared.values.get(name)?;
            Some(applied(of, &declared.generics, arguments))
        })
    }
}
