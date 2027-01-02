//! What the name of a type means where it is written (JLS §6.3, §6.4.1, §6.5.5).
use super::imports::Imported;
use super::paths::{Path, ROOT};
use super::types::{ClassId, Ty, VarId};
use super::walk::Slot;
use super::world::World;
use crate::java_unit::{Name, TypeParam, TypeRef};
use std::sync::Arc;

/// A place in the source, for the scope of a name.
#[derive(Clone, Copy)]
pub(super) struct At<'s> {
    /// None in the Java API, whose table names every type in full.
    pub(super) file: Option<u32>,
    pub(super) class: Option<ClassId>,
    pub(super) method: Option<u32>,
    /// In the header of this class: its parameters are in scope, its members are not.
    pub(super) header_of: Option<ClassId>,
    pub(super) locals: Locals<'s>,
}

/// What tells the local classes that are in scope at a place (JLS §6.3).
#[derive(Clone, Copy)]
pub(super) enum Locals<'s> {
    /// The declaration of a class that stands there. None: the place is in no body.
    At(Option<u32>),
    /// The scope around a place in a body.
    Around(&'s [Slot<'s>]),
}

/// How many types of one name the body of a class may hold. Past them the name is left open.
/// source: a policy value: a body needs one for each of its methods, and a file of 1 MiB can hold 80,000.
const MOST_OF_A_NAME: usize = 256;

/// One name of a qualified type, with its type arguments.
type Part = (Name, Vec<TypeRef>);

impl World<'_> {
    pub(super) fn resolve(&self, ty: &TypeRef, at: &At) -> Ty {
        self.read(ty, at).bounded()
    }

    fn read(&self, ty: &TypeRef, at: &At) -> Ty {
        match ty {
            TypeRef::Prim(it) => Ty::Prim(*it),
            TypeRef::Array(it) => match self.resolve(it, at) {
                it if !it.is_known() => it,
                it => Ty::array_of(it),
            },
            TypeRef::Extends(None) => Ty::Any,
            TypeRef::Extends(Some(it)) => Ty::Extends(Arc::new(self.resolve(it, at))),
            TypeRef::Super(it) => Ty::Super(Arc::new(self.resolve(it, at))),
            TypeRef::All(list) => Ty::All(list.iter().map(|it| self.resolve(it, at)).collect()),
            TypeRef::OneOf(list) => {
                let list: Vec<Ty> = list.iter().map(|it| self.resolve(it, at)).collect();
                self.least_upper(&list)
            }
            TypeRef::Inferred => Ty::Unknown,
            TypeRef::Named(parts) => self.resolve_named(parts, at),
        }
    }

    fn resolve_named(&self, parts: &[Part], at: &At) -> Ty {
        let Some((first, rest)) = parts.split_first() else {
            return Ty::Unknown;
        };
        let head = if at.file.is_some() || rest.is_empty() {
            self.simple(&first.0, at)
        } else {
            None
        };
        let args =
            |it: &Part| -> Arc<[Ty]> { it.1.iter().map(|it| self.resolve(it, at)).collect() };
        let mut found = match head {
            Some(Ty::Class(id, _)) => Ty::Class(id, args(first)),
            Some(Ty::Outside(name, _)) if rest.is_empty() => return Ty::Outside(name, args(first)),
            Some(other) if rest.is_empty() => return other,
            Some(_) => return Ty::Unknown,
            None if rest.is_empty() => {
                return match self.missing(&first.0, at) {
                    Ty::Outside(name, _) => Ty::Outside(name, args(first)),
                    it => it,
                };
            }
            None => return self.qualified(parts, at, &args),
        };
        for part in rest {
            let Ty::Class(id, _) = found else {
                return Ty::Unknown;
            };
            found = match self.member_type(id, &part.0) {
                Some(id) => Ty::Class(id, args(part)),
                None => return Ty::Unknown,
            };
        }
        found
    }

    /// `a.b.C.D`: the shortest prefix that names a class, then its member types (JLS §6.5.5.2).
    fn qualified(&self, parts: &[Part], at: &At, args: &dyn Fn(&Part) -> Arc<[Ty]>) -> Ty {
        let mut name = ROOT;
        let mut found: Option<Ty> = None;
        for part in parts {
            found = match found {
                Some(Ty::Class(id, _)) => match self.member_type(id, &part.0) {
                    Some(id) => Some(Ty::Class(id, args(part))),
                    None => return Ty::Unknown,
                },
                _ => {
                    name = self.paths.under(name, &part.0);
                    let id = self.find_at(name, at.file.unwrap_or(0));
                    id.map(|id| Ty::Class(id, args(part)))
                }
            };
        }
        found.unwrap_or_else(|| Ty::Outside(name, parts.last().map(args).unwrap_or_default()))
    }

    /// A simple name: a type variable, a type declared around, one that the file imports, one of its package.
    pub(super) fn simple(&self, name: &str, at: &At) -> Option<Ty> {
        if let Some(class) = at.header_of {
            if let Some(found) = self.class_var(class, name) {
                return Some(found);
            }
        }
        let (mut method, mut class, mut locals) = (at.method, at.class, at.locals);
        while let Some(it) = class {
            if let Some(index) = method {
                let params = &self.decl(it).methods.get(index as usize)?.type_params;
                if let Some(index) = position(params, name) {
                    return Some(Ty::Var(VarId {
                        class: it,
                        method,
                        index,
                    }));
                }
            }
            if self.has_too_many(it, name) {
                return Some(Ty::Unknown);
            }
            if let Some(found) = self.local_type(it, name, locals) {
                return Some(Ty::plain(found));
            }
            if let Some(found) = self.class_var(it, name) {
                return Some(found);
            }
            if let Some(found) = self.member_type(it, name) {
                // A release without this member finds the type that it hides in Java 21.
                let file = at.file.filter(|file| self.is_late_type(found, *file));
                let hides = file.is_some_and(|file| self.is_hiding(it, name, file));
                return Some(if hides { Ty::Unknown } else { Ty::plain(found) });
            }
            method = self.decl(it).within;
            if let Locals::At(place) = &mut locals {
                *place = Some(self.decl(it).at);
            }
            class = self.parent(it);
        }
        let file = at.file?;
        self.in_file(name, file)
    }

    fn class_var(&self, class: ClassId, name: &str) -> Option<Ty> {
        let index = position(&self.decl(class).params, name)?;
        Some(Ty::Var(VarId {
            class,
            method: None,
            index,
        }))
    }

    /// Whether the body of `class` declares more types of that name than a name of the source may ask.
    fn has_too_many(&self, class: ClassId, name: &str) -> bool {
        let named = self.inside.get(&(class, name));
        named.is_some_and(|it| it.len() > MOST_OF_A_NAME)
    }

    /// The local class of that name in a body of `parent`, where it is in scope: the innermost, which hides the others
    /// (JLS §6.4.1).
    fn local_type(&self, parent: ClassId, name: &str, locals: Locals) -> Option<ClassId> {
        let named = self.inside.get(&(parent, name))?;
        let place = match locals {
            Locals::At(place) => place?,
            Locals::Around(scope) => {
                let mut all = scope.iter().rev().filter_map(|it| match it {
                    Slot::Local(id) => Some(*id),
                    _ => None,
                });
                return all.find(|it| named.contains(it));
            }
        };
        let in_scope = named.iter().filter(|it| {
            let it = self.decl(**it);
            it.at <= place && place < it.until
        });
        in_scope.max_by_key(|it| self.decl(**it).at).copied()
    }

    /// The member type of that name, declared or inherited (JLS §8.5).
    pub(super) fn member_type(&self, class: ClassId, name: &str) -> Option<ClassId> {
        let declared = |id: ClassId| match self.file(id) {
            Some(_) => self.members.get(&(id, name)).copied(),
            None => {
                let outer = self.api_paths[id.0 as usize - self.file_of.len()];
                self.find_at(self.paths.known(outer, name)?, 0)
            }
        };
        if let Some(found) = declared(class) {
            return Some(found);
        }
        let above = self.ancestry(class).all.iter().skip(1);
        let mut above = above.filter_map(|it| {
            let found = declared(it.0)?;
            let mods = self.decl(found).mods;
            self.inherits_type((it.0, mods), class).then_some(found)
        });
        above.next()
    }

    /// The types that a file sees without declaring them (JLS §7.5, §6.4.1): a single import first, then its own package,
    /// then the imports on demand.
    fn in_file(&self, name: &str, file: u32) -> Option<Ty> {
        let imports = &self.imports[file as usize];
        let Some(single) = imports.single(name) else {
            return Some(Ty::Unknown);
        };
        for it in single {
            if let Some(found) = self.find_path(it.path, file) {
                return Some(Ty::plain(found));
            }
            if !it.is_static {
                return Some(Ty::outside(it.path));
            }
        }
        if let Some(found) = self.find_in(self.packages[file as usize], name, file) {
            return Some(Ty::plain(found));
        }
        let Some(on_demand) = imports.on_demand() else {
            return Some(Ty::Unknown);
        };
        self.on_demand(name, file, on_demand).map(Ty::plain)
    }

    /// The type that an import on demand gives, that of `java.lang` among them. A name that two of them give is an error
    /// (JLS §6.4.1): then the program has an API without the younger one, and one of the project is as old as the program.
    fn on_demand(&self, name: &str, file: u32, imports: &[Imported]) -> Option<ClassId> {
        let imported = imports.iter().filter_map(|it| {
            let found = self.find_in(it.path, name, file);
            found.or_else(|| self.member_type(self.find_path(it.path, file)?, name))
        });
        let of_language = self.paths.known_all("java.lang");
        let of_language = of_language.and_then(|it| self.find_in(it, name, file));
        let all = imported.chain(of_language);
        let found = all.min_by_key(|it| (!self.is_project(*it), self.born(*it)))?;
        let is_late = self.is_late_type(found, file);
        let is_open = is_late && self.any_unread(file);
        (!is_open).then_some(found)
    }

    /// Whether the name that `class` inherits means another type around it, or where the file looks next.
    fn is_hiding(&self, class: ClassId, name: &str, file: u32) -> bool {
        let around = At {
            file: Some(file),
            class: self.parent(class),
            method: self.decl(class).within,
            header_of: None,
            locals: Locals::At(Some(self.decl(class).at)),
        };
        self.simple(name, &around).is_some()
    }

    /// Whether an import on demand is that of a package, or of a type, that no source shows.
    fn any_unread(&self, file: u32) -> bool {
        let imports = &self.imports[file as usize];
        let is_unread = |it: &Imported| !it.is_of_java && self.find_at(it.path, file).is_none();
        let found = || imports.all_on_demand().iter().any(is_unread);
        *imports.any_unread.get_or_init(found)
    }

    /// `a.b.Outer.Inner`, where `Inner` may be inherited by `Outer`.
    pub(super) fn find_path(&self, path: Path, file: u32) -> Option<ClassId> {
        if let Some(found) = self.find_at(path, file) {
            return Some(found);
        }
        let outer = self.find_at(self.paths.outer(path), file)?;
        self.paths.named(path, |it| self.member_type(outer, it))
    }

    /// A name that no source declares: a class of a library, or one that a build generates.
    fn missing(&self, name: &str, at: &At) -> Ty {
        let Some(file) = at.file else {
            return Ty::Unknown;
        };
        let inherits = std::iter::successors(at.class, |it| self.parent(*it))
            .any(|it| !self.ancestry(it).outside.is_empty());
        if inherits || self.any_unread(file) {
            return self.paths.guessed(name);
        }
        Ty::outside(self.paths.under(self.packages[file as usize], name))
    }
}

fn position(params: &[TypeParam], name: &str) -> Option<u16> {
    let found = params.iter().position(|it| it.name.as_ref() == name)?;
    Some(found as u16)
}
