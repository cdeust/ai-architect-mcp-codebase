//! What a name of a type stands for where it is written (ADR-0069).
// source: ECMA-334 §7.8 (namespace and type names).

use super::library;
use super::world::{scope_of, Place, PlaceId, Type, TypeId, Using, UsingKind, World};
use super::written::Written;

/// What a simple name can be, before any member is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Named {
    Type(TypeId),
    /// Through `using A = …`.
    Alias(Type),
    /// Two types of that name are in reach.
    Several,
    None,
}

/// The keywords that name a type of the base class library, with its name there.
// source: ECMA-334 §8.3.5 and §8.2.4.
const KEYWORDS: [(&str, &str); 17] = [
    ("bool", "Boolean"),
    ("byte", "Byte"),
    ("sbyte", "SByte"),
    ("char", "Char"),
    ("decimal", "Decimal"),
    ("double", "Double"),
    ("float", "Single"),
    ("int", "Int32"),
    ("uint", "UInt32"),
    ("long", "Int64"),
    ("ulong", "UInt64"),
    ("short", "Int16"),
    ("ushort", "UInt16"),
    ("object", "Object"),
    ("string", "String"),
    ("void", "Void"),
    ("dynamic", "dynamic"),
];

/// The keyword for a type of the base class library that has one: `String` and `string` are one type.
pub(super) fn keyword(name: &str) -> &str {
    let found = KEYWORDS
        .iter()
        .find(|(word, library)| *word == name || *library == name);
    found.map_or(name, |(word, _)| word)
}

pub(super) fn is_keyword(name: &str) -> bool {
    KEYWORDS.iter().any(|(word, _)| *word == name)
}

/// The most types that a walk along bases reads: a cycle ends there.
// source: ADR-0069, a bound on the walk.
const MOST_BASES: usize = 64;

impl World {
    /// The type that `written` names at `place`, where the type parameters `own` are in scope too.
    pub(super) fn meaning(&self, place: PlaceId, own: &[String], written: &Written) -> Type {
        let inner = |it: &Written| self.meaning(place, own, it);
        let parts = match written {
            Written::Unknown => return Type::Open,
            Written::Nullable(of) => return self.nullable((place, own), inner(of)),
            Written::Array(of) => return Type::Foreign("[]".to_string(), vec![inner(of)]),
            Written::Tuple(of) => {
                return Type::Foreign("()".to_string(), of.iter().map(inner).collect())
            }
            Written::Named(parts) => parts,
        };
        let arguments = |of: &[Written]| of.iter().map(inner).collect::<Vec<_>>();
        if let [(name, of)] = parts.as_slice() {
            let is_parameter =
                of.is_empty() && (own.contains(name) || self.is_type_parameter(place, name));
            if is_parameter {
                return Type::Parameter(name.clone());
            }
            if is_keyword(name) {
                return Type::Foreign(name.clone(), Vec::new());
            }
            return match self.named(place, name, of.len()) {
                Named::Type(id) => Type::Known(id, arguments(of)),
                Named::Alias(of) => of,
                Named::Several => Type::Open,
                Named::None => self.outside(name, arguments(of)),
            };
        }
        self.qualified(place, parts, &arguments)
    }

    fn nullable(&self, (place, own): (PlaceId, &[String]), of: Type) -> Type {
        let is_value = match &of {
            Type::Foreign(name, _) => library::is_structure(name),
            Type::Known(id, _) => self.is_value(*id),
            Type::Parameter(name) => {
                let around = self.places[place]
                    .types
                    .iter()
                    .flat_map(|it| scope_of(&self.types[*it].generics));
                own.iter()
                    .cloned()
                    .chain(around)
                    .any(|it| it.strip_suffix('?') == Some(name))
            }
            Type::Open => false,
        };
        match is_value {
            true => library::named("Nullable", vec![of]),
            false => of,
        }
    }

    /// A name that nothing in reach declares: a type of a library, unless the repository has one of that name, in
    /// which case what brings it there was not read.
    fn outside(&self, name: &str, arguments: Vec<Type>) -> Type {
        if self.names.contains(&(name.to_string(), arguments.len())) {
            return Type::Open;
        }
        Type::Foreign(keyword(name).to_string(), arguments)
    }

    fn is_type_parameter(&self, place: PlaceId, name: &str) -> bool {
        let around = &self.places[place].types;
        around
            .iter()
            .any(|it| self.types[*it].generics.iter().any(|(own, _)| own == name))
    }

    /// `A.B.C<D>`: a type of a namespace, or a type inside another.
    fn qualified(
        &self,
        place: PlaceId,
        parts: &[(String, Vec<Written>)],
        arguments: &dyn Fn(&[Written]) -> Vec<Type>,
    ) -> Type {
        let (first, of) = &parts[0];
        let last = &parts[parts.len() - 1];
        let mut found = match self.named(place, first, of.len()) {
            Named::Type(id) => Some((id, 1)),
            _ => None,
        };
        // The longest namespace that the first parts name.
        let mut end = parts.len() - 1;
        while found.is_none() && end > 0 {
            let written: Vec<&str> = parts[..end].iter().map(|(name, _)| name.as_str()).collect();
            let (name, of) = &parts[end];
            let within = self.namespace(place, &written.join("."));
            let id = within.and_then(|it| self.in_namespace(place, &it, name, of.len()));
            found = id.map(|id| (id, end + 1));
            end -= 1;
        }
        let Some((mut id, read)) = found else {
            return self.outside(&last.0, arguments(&last.1));
        };
        for (name, of) in &parts[read..] {
            match self.nested(id, name, of.len()) {
                Some(inner) => id = inner,
                None => return Type::Open,
            }
        }
        Type::Known(id, arguments(&last.1))
    }

    /// The full name of the namespace that `written` names at `place`.
    pub(super) fn namespace(&self, place: PlaceId, written: &str) -> Option<String> {
        self.namespace_from(&self.places[place].namespace, written)
    }

    /// The one type of that namespace that the code at `place` can name.
    fn in_namespace(
        &self,
        place: PlaceId,
        namespace: &str,
        name: &str,
        arity: usize,
    ) -> Option<TypeId> {
        let seen = self.seen_in(place, namespace, name, arity);
        match seen.as_slice() {
            [one] => Some(*one),
            _ => None,
        }
    }

    fn seen_in(&self, place: PlaceId, namespace: &str, name: &str, arity: usize) -> Vec<TypeId> {
        let from = self.projects.of(&self.places[place].file);
        let all = self
            .top
            .get(&(namespace.to_string(), name.to_string(), arity));
        let all = all.into_iter().flatten().copied();
        let seen: Vec<TypeId> = all
            .filter(|it| self.projects.sees(from, self.types[*it].project))
            .collect();
        // A project that declares the name itself does not look at the others.
        let own: Vec<TypeId> = seen
            .iter()
            .copied()
            .filter(|it| self.types[*it].project == from)
            .collect();
        if own.len() == 1 {
            return own;
        }
        seen
    }

    /// The type `name` inside `within`, or inside one of its bases.
    pub(super) fn nested(&self, within: TypeId, name: &str, arity: usize) -> Option<TypeId> {
        let key = (name.to_string(), arity);
        let (mut next, mut read) = (vec![within], 0);
        while let Some(id) = next.pop() {
            if let Some(found) = self.types[id].nested.get(&key) {
                return Some(*found);
            }
            read += 1;
            if read > MOST_BASES {
                return None;
            }
            next.extend(self.types[id].bases.iter().filter_map(|it| match it {
                Type::Known(base, _) => Some(*base),
                _ => None,
            }));
        }
        None
    }

    /// What the simple name `name`, with `arity` type arguments, stands for at `place`.
    pub(super) fn named(&self, place: PlaceId, name: &str, arity: usize) -> Named {
        let at = &self.places[place];
        for around in &at.types {
            let declared = &self.types[*around];
            if declared.name == name && declared.generics.len() == arity {
                return Named::Type(*around);
            }
            if let Some(found) = self.nested(*around, name, arity) {
                return Named::Type(found);
            }
        }
        for within in holders(&at.namespace) {
            match self.seen_in(place, within, name, arity).as_slice() {
                [] => {}
                [one] => return Named::Type(*one),
                _ => return Named::Several,
            }
            match self.through_usings(place, within, name, arity) {
                Named::None => {}
                found => return found,
            }
        }
        Named::None
    }

    /// The usings that hold for the code at `place` and are written in `within`: in a file, those of its project too.
    pub(super) fn usings_in<'w>(
        &'w self,
        at: &'w Place,
        within: &'w str,
    ) -> impl Iterator<Item = &'w Using> {
        let own = self.usings.get(&at.file).into_iter().flatten();
        let own = own.filter(move |it| it.within == within);
        let project = self.projects.of(&at.file);
        let shared = self.everywhere.get(&project).filter(|_| within.is_empty());
        own.chain(shared.into_iter().flatten())
    }

    fn through_usings(&self, place: PlaceId, within: &str, name: &str, arity: usize) -> Named {
        let at = &self.places[place];
        for using in self.usings_in(at, within) {
            if arity == 0 && using.kind == UsingKind::Alias(name.to_string()) {
                return Named::Alias(self.target_of(place, using));
            }
        }
        let mut found: Vec<TypeId> = Vec::new();
        for using in self
            .usings_in(at, within)
            .filter(|it| it.kind == UsingKind::Namespace)
        {
            let namespace = self
                .namespace(place, &using.path)
                .unwrap_or_else(|| using.path.clone());
            for id in self.seen_in(place, &namespace, name, arity) {
                if !found.contains(&id) {
                    found.push(id);
                }
            }
        }
        match found.as_slice() {
            [] => Named::None,
            [one] => Named::Type(*one),
            _ => Named::Several,
        }
    }

    /// The type that an alias or a `using static` names. Its path is read from the top: no alias can name another one.
    pub(super) fn target_of(&self, place: PlaceId, using: &Using) -> Type {
        let written = Written::parse(&using.path);
        let Written::Named(parts) = &written else {
            return self.meaning(place, &[], &written);
        };
        if let [(name, of)] = parts.as_slice() {
            let at = &self.places[place];
            let all = holders(&at.namespace).into_iter();
            let mut all = all.filter_map(|it| self.in_namespace(place, it, name, of.len()));
            let arguments = of.iter().map(|it| self.meaning(place, &[], it)).collect();
            return match all.next() {
                Some(id) => Type::Known(id, arguments),
                None => self.outside(name, arguments),
            };
        }
        self.meaning(place, &[], &written)
    }
}

/// `A.B`, `A` and the top, for the namespace `A.B`.
pub(super) fn holders(namespace: &str) -> Vec<&str> {
    let mut all = Vec::new();
    let mut within = namespace;
    while !within.is_empty() {
        all.push(within);
        within = within.rsplit_once('.').map_or("", |(outer, _)| outer);
    }
    all.push("");
    all
}
