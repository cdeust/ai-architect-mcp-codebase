//! The method that a call names, from the value it is made on (ADR-0069).

use super::hierarchy::{applied, Level};
use super::library;
use super::names::holders;
use super::overloads::{Argument, Call, Choice};
use super::world::{MethodId, PlaceId, Type, TypeId, UsingKind, World};

/// Where a call stands.
#[derive(Debug, Clone)]
pub(super) struct Here {
    pub(super) place: PlaceId,
    /// The ids of the local functions and the method around, the innermost first.
    pub(super) functions: Vec<String>,
    /// The method around.
    pub(super) method: Option<MethodId>,
}

/// What a name written before a dot is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Value {
    /// An object of that type.
    Of(Type),
    /// The type itself: `Path.Combine`.
    Type(Type),
    Namespace(String),
    Unknown,
}

/// A method, with what its type parameters and those of its type stand for in one call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Bound {
    pub(super) id: MethodId,
    pub(super) level: Level,
    pub(super) given: Vec<Type>,
    /// Called on a value that is its first parameter.
    pub(super) is_extension: bool,
}

/// The outcome of one lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Found {
    One(Bound),
    /// A local function, by its node.
    Function(String),
    Several(Vec<Bound>),
    /// A field, a property or a parameter that holds a delegate, with its type.
    Delegate(Type),
    /// The value is of a type that the repository does not declare.
    Outside,
    /// The value it is made on is not known.
    NoReceiver,
    Nothing,
}

/// What `new T(…)` runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Created {
    Constructor(Bound),
    /// The type writes no constructor for it.
    Type(TypeId),
    Several(Vec<Bound>),
    Outside,
    Unknown,
}

impl World {
    /// A function that a member around `here` declares inside its body.
    fn local_function(&self, here: &Here, name: &str) -> Option<Found> {
        let ids = here
            .functions
            .iter()
            .map(|around| format!("{around}::{name}"));
        let mut known = ids.filter(|id| self.functions.contains_key(id));
        known.next().map(Found::Function)
    }

    /// `F(…)`: a local function, a method of a type around, or one that a `using static` brings.
    // source: ECMA-334 §12.8.4 (simple names).
    pub(super) fn direct_call(&self, here: &Here, name: &str, call: &Call) -> Found {
        if let Some(found) = self.local_function(here, name) {
            return found;
        }
        let place = &self.places[here.place];
        let mut may_be_elsewhere = false;
        for around in &place.types {
            let levels = self.levels(self.itself(*around), false);
            match self.in_levels(here, &levels.known, name, call) {
                Found::Nothing => {}
                found => return found,
            }
            if let Some(of) = self.value_in(&levels, name) {
                return Found::Delegate(of);
            }
            may_be_elsewhere |= levels.may_hold_more();
        }
        if may_be_elsewhere {
            return Found::NoReceiver;
        }
        self.through_static_usings(here, name, call)
    }

    fn through_static_usings(&self, here: &Here, name: &str, call: &Call) -> Found {
        let place = &self.places[here.place];
        for within in holders(&place.namespace) {
            for using in self
                .usings_in(place, within)
                .filter(|it| it.kind == UsingKind::Static)
            {
                if let Type::Known(id, given) = self.target_of(here.place, using) {
                    match self.in_levels(here, &self.levels((id, given), false).known, name, call) {
                        Found::Nothing => {}
                        found => return found,
                    }
                }
            }
        }
        Found::Nothing
    }

    /// The nearest level that has a method for the call. source: ECMA-334 §12.8.10.2 (method invocations).
    fn in_levels(&self, here: &Here, levels: &[Level], name: &str, call: &Call) -> Found {
        for (depth, level) in levels.iter().enumerate() {
            let Some(all) = self.types[level.0].methods.get(name) else {
                continue;
            };
            // An override is no candidate: the method it replaces is, further along the bases.
            let is_candidate = |id: &MethodId| {
                self.is_reached(here, *id)
                    && (!self.methods[*id].is_override || !self.is_replacing(*id, levels, depth))
            };
            let all: Vec<MethodId> = all.iter().copied().filter(is_candidate).collect();
            let bound = |id: MethodId| {
                let (id, level) = self.replaced_by(id, &levels[..=depth]);
                self.bound(id, level, call)
            };
            match self.choose(&all, level, call) {
                Choice::One(id) => return Found::One(bound(id)),
                Choice::Several(all) => {
                    return Found::Several(all.into_iter().map(bound).collect())
                }
                Choice::None => {}
            }
        }
        Found::Nothing
    }

    /// Whether the code of `here` can name the method: a private one belongs to the code of its type.
    // source: ECMA-334 §7.5.2 (declared accessibility).
    fn is_reached(&self, here: &Here, id: MethodId) -> bool {
        let method = &self.methods[id];
        !method.is_private || self.places[here.place].types.contains(&method.owner)
    }

    /// The types that the parameters of a method take in `level`.
    fn parameters_in(&self, id: MethodId, level: &Level) -> Vec<Type> {
        let generics = &self.types[level.0].generics;
        self.methods[id]
            .parameters
            .iter()
            .map(|it| applied(&it.of, generics, &level.1))
            .collect()
    }

    /// Whether a base read here declares the method that the override `id` of `levels[depth]` replaces.
    fn is_replacing(&self, id: MethodId, levels: &[Level], depth: usize) -> bool {
        let own = self.parameters_in(id, &levels[depth]);
        let name = &self.methods[id].name;
        levels[depth + 1..].iter().any(|level| {
            let all = self.types[level.0].methods.get(name).into_iter().flatten();
            all.copied()
                .any(|it| !self.methods[it].is_override && self.parameters_in(it, level) == own)
        })
    }

    /// The nearest override of the method `id`, which the last of `levels` declares.
    fn replaced_by<'l>(&self, id: MethodId, levels: &'l [Level]) -> (MethodId, &'l Level) {
        let last = &levels[levels.len() - 1];
        let own = self.parameters_in(id, last);
        let mut overrides = levels.iter().flat_map(|level| {
            let all = self.types[level.0]
                .methods
                .get(&self.methods[id].name)
                .into_iter()
                .flatten();
            all.copied()
                .filter(|it| self.methods[*it].is_override)
                .map(move |it| (it, level))
        });
        overrides
            .find(|(it, level)| self.parameters_in(*it, level) == own)
            .unwrap_or((id, last))
    }

    /// A method given by its name: the one of that name around.
    pub(super) fn method_group(&self, here: &Here, name: &str) -> Found {
        if let Some(found) = self.local_function(here, name) {
            return found;
        }
        for around in &self.places[here.place].types {
            let levels = self.levels(self.itself(*around), false);
            let mut all = levels.known.iter().filter_map(|level| {
                let all = self.types[level.0].methods.get(name)?;
                Some(
                    all.iter()
                        .map(|id| self.bound(*id, level, &Call::default()))
                        .collect::<Vec<_>>(),
                )
            });
            match all.next() {
                Some(mut all) if all.len() == 1 => {
                    return all.pop().map_or(Found::Nothing, Found::One)
                }
                Some(all) => return Found::Several(all),
                None => {}
            }
        }
        Found::Nothing
    }

    /// `value.F(…)`.
    pub(super) fn member_call(&self, here: &Here, value: &Value, name: &str, call: &Call) -> Found {
        let of = match value {
            Value::Unknown | Value::Of(Type::Open) | Value::Type(Type::Open) => {
                return Found::NoReceiver
            }
            Value::Namespace(_) => return Found::Nothing,
            Value::Of(of) | Value::Type(of) => of,
        };
        let mut is_whole = true;
        for level in self.starts(here, of) {
            // A type parameter has the members of all it must be, interfaces included.
            let levels = self.levels(level, matches!(of, Type::Parameter(_)));
            match self.in_levels(here, &levels.known, name, call) {
                Found::Nothing => {}
                found => return found,
            }
            if let Some(of) = self.value_in(&levels, name) {
                return Found::Delegate(of);
            }
            is_whole &= !levels.may_hold_more();
        }
        if let (Value::Of(of), false) = (value, self.is_of_the_library(of, name)) {
            match self.extension_call(here, of, name, call) {
                Found::Nothing => {}
                // A method of the class that was not read comes before any extension.
                Found::One(_) | Found::Several(_) if !is_whole => return Found::NoReceiver,
                found => return found,
            }
        }
        match of {
            Type::Foreign(name, inner) if name == "Nullable" => match inner.first() {
                // `size?.F()`: the parser leaves the question mark of the call out.
                Some(inner) => self.member_call(here, &Value::Of(inner.clone()), name, call),
                None => Found::Outside,
            },
            Type::Foreign(..) => Found::Outside,
            _ if !is_whole => Found::NoReceiver,
            _ => Found::Nothing,
        }
    }

    /// Whether the library itself gives values of the type `of` a method of that name.
    fn is_of_the_library(&self, of: &Type, name: &str) -> bool {
        matches!(of, Type::Foreign(own, _) if library::has_method(own, name))
    }

    /// The types of the repository in which to look for the members of `of`: itself, or what a type parameter must be.
    fn starts(&self, here: &Here, of: &Type) -> Vec<Level> {
        match of {
            Type::Known(id, given) => vec![(*id, given.clone())],
            Type::Parameter(name) => {
                let bounds = self.bounds(here, name).into_iter();
                let known = bounds.filter_map(|it| match it {
                    Type::Known(id, given) => Some((id, given)),
                    _ => None,
                });
                known.collect()
            }
            _ => Vec::new(),
        }
    }

    /// What the type parameter `name` must be, where `here` stands.
    pub(super) fn bounds(&self, here: &Here, name: &str) -> Vec<Type> {
        let own = here
            .method
            .map(|it| self.methods[it].generics.as_slice())
            .unwrap_or_default();
        let around = &self.places[here.place].types;
        let around = around.iter().flat_map(|it| self.types[*it].generics.iter());
        let mut all = own.iter().chain(around);
        all.find(|(own, _)| own == name)
            .map(|(_, bounds)| bounds.clone())
            .unwrap_or_default()
    }

    // source: ECMA-334 §12.8.10.3 (extension method invocations): the nearest namespace that has one wins.
    fn extension_call(&self, here: &Here, of: &Type, name: &str, call: &Call) -> Found {
        let Some(all) = self.extensions.get(name) else {
            return Found::Nothing;
        };
        let place = &self.places[here.place];
        let from = self.projects.of(&place.file);
        let seen = |id: &MethodId| {
            let owner = &self.types[self.methods[*id].owner];
            self.projects.sees(from, owner.project)
                && self.is_reached(here, *id)
                && self.extends(here, *id, of)
        };
        let all: Vec<MethodId> = all.iter().copied().filter(seen).collect();
        let call = self.on_value(here, of, call);
        let mut is_out_of_reach = !all.is_empty();
        for within in holders(&place.namespace) {
            let used = self.used_in(here, within);
            let of_namespace = |id: &MethodId| {
                let owner = self.methods[*id].owner;
                let namespace = &self.types[owner].namespace;
                namespace == within || used.0.contains(namespace) || used.1.contains(&owner)
            };
            let near: Vec<MethodId> = all.iter().copied().filter(of_namespace).collect();
            if near.is_empty() {
                continue;
            }
            is_out_of_reach = false;
            // An extension lies in a class without type parameters, so that any of these classes stands for all.
            let level = self.itself(self.methods[near[0]].owner);
            let bound = |id| Bound {
                is_extension: true,
                ..self.bound(id, &level, &call)
            };
            match self.choose(&near, &level, &call) {
                Choice::One(id) => return Found::One(bound(id)),
                Choice::Several(all) => {
                    return Found::Several(all.into_iter().map(bound).collect())
                }
                Choice::None => {}
            }
        }
        match is_out_of_reach {
            // What brings it in reach was not read.
            true => Found::NoReceiver,
            false => Found::Nothing,
        }
    }

    /// The call with the value it is made on as its first argument.
    fn on_value(&self, here: &Here, of: &Type, call: &Call) -> Call {
        let mut call = call.clone();
        call.arguments
            .insert(0, (None, self.argument_of(here, of.clone())));
        call
    }

    pub(super) fn argument_of(&self, here: &Here, of: Type) -> Argument {
        match of {
            Type::Open => Argument::Unknown,
            Type::Parameter(name) => {
                let bounds = self.bounds(here, &name);
                Argument::Bounded(name, bounds)
            }
            of => Argument::Of(of),
        }
    }

    /// The namespaces and the types that the usings of `within` bring.
    fn used_in(&self, here: &Here, within: &str) -> (Vec<String>, Vec<TypeId>) {
        let place = &self.places[here.place];
        let (mut namespaces, mut types) = (Vec::new(), Vec::new());
        for using in self.usings_in(place, within) {
            match using.kind {
                UsingKind::Namespace => {
                    let full = self.namespace(here.place, &using.path);
                    namespaces.push(full.unwrap_or_else(|| using.path.clone()));
                }
                UsingKind::Static => {
                    if let Type::Known(id, _) = self.target_of(here.place, using) {
                        types.push(id);
                    }
                }
                UsingKind::Alias(_) => {}
            }
        }
        (namespaces, types)
    }

    /// Whether the extension `id` can take a value of the type `of`.
    fn extends(&self, here: &Here, id: MethodId, of: &Type) -> bool {
        let method = &self.methods[id];
        let Some(extended) = &method.extends else {
            return false;
        };
        match (extended, of) {
            (Type::Parameter(name), of) => {
                let own = method.generics.iter().find(|(own, _)| own == name);
                own.is_none_or(|(_, bounds)| {
                    bounds.iter().all(|it| self.is_a(of, it, &method.generics))
                })
            }
            (extended, Type::Parameter(name)) => {
                let bounds = self.bounds(here, name);
                bounds
                    .iter()
                    .any(|it| self.is_a(it, extended, &method.generics))
                    || matches!(extended, Type::Foreign(name, _) if name == "object")
            }
            (extended, of) => self.is_a(of, extended, &method.generics),
        }
    }

    /// The constructor that `new T(…)` names, or the type when it writes none that fits.
    pub(super) fn creation(&self, here: &Here, of: &Type, call: &Call) -> Created {
        let Type::Known(id, given) = of else {
            return match of {
                Type::Foreign(..) => Created::Outside,
                _ => Created::Unknown,
            };
        };
        let declared = &self.types[*id];
        if declared.label != "Struct" {
            return Created::Unknown;
        }
        let level = (*id, given.clone());
        let Some(all) = declared.methods.get(".new") else {
            return Created::Type(*id);
        };
        let all: Vec<MethodId> = all
            .iter()
            .copied()
            .filter(|it| self.is_reached(here, *it))
            .collect();
        match self.choose(&all, &level, call) {
            Choice::One(id) => Created::Constructor(self.bound(id, &level, call)),
            Choice::Several(all) => Created::Several(
                all.into_iter()
                    .map(|it| self.bound(it, &level, call))
                    .collect(),
            ),
            // The one without parameters that each structure has. source: ECMA-334 §16.4.9.
            Choice::None if declared.is_structure && call.arguments.is_empty() => {
                Created::Type(*id)
            }
            Choice::None => Created::Unknown,
        }
    }
}
