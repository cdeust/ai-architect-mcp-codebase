//! What the name of a type means where it is written (JLS §6.3, §6.4.1, §6.5.5).
use super::types::{ClassId, Ty, VarId};
use super::walk::Slot;
use super::world::{join, World};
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

/// One name of a qualified type, with its type arguments.
type Part = (Name, Vec<TypeRef>);

impl World<'_> {
    pub(super) fn resolve(&self, ty: &TypeRef, at: &At) -> Ty {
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
        let mut name = String::new();
        let mut found: Option<Ty> = None;
        for part in parts {
            found = match found {
                Some(Ty::Class(id, _)) => match self.member_type(id, &part.0) {
                    Some(id) => Some(Ty::Class(id, args(part))),
                    None => return Ty::Unknown,
                },
                _ => {
                    name = join(&name, &part.0);
                    let id = self.find(&name, at.file.unwrap_or(0));
                    id.map(|id| Ty::Class(id, args(part)))
                }
            };
        }
        found
            .unwrap_or_else(|| Ty::Outside(name.into(), parts.last().map(args).unwrap_or_default()))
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
            if let Some(found) = self.local_type(it, name, locals) {
                return Some(Ty::plain(found));
            }
            let found = self.class_var(it, name);
            let found = found.or_else(|| self.member_type(it, name).map(Ty::plain));
            if found.is_some() {
                return found;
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

    /// The local class of that name in a body of `parent`, where it is in scope: the innermost, which hides the others
    /// (JLS §6.4.1).
    fn local_type(&self, parent: ClassId, name: &str, locals: Locals) -> Option<ClassId> {
        let is_named = |id: &ClassId| self.decl(*id).name.as_ref() == name;
        let place = match locals {
            Locals::At(place) => place?,
            Locals::Around(scope) => {
                let mut all = scope.iter().rev().filter_map(|it| match it {
                    Slot::Local(id) => Some(*id),
                    _ => None,
                });
                return all.find(|it| self.parent(*it) == Some(parent) && is_named(it));
            }
        };
        let start = self.starts[self.file(parent)? as usize];
        let types = self.unit(parent).types.iter().enumerate();
        let in_scope = types.filter(|(_, it)| {
            it.parent == Some(parent.0 - start) && it.at <= place && place < it.until
        });
        let found = in_scope.map(|(index, it)| (it.at, ClassId(start + index as u32)));
        let innermost = found.filter(|it| is_named(&it.1)).max_by_key(|it| it.0)?;
        Some(innermost.1)
    }

    /// The member type of that name, declared or inherited (JLS §8.5).
    pub(super) fn member_type(&self, class: ClassId, name: &str) -> Option<ClassId> {
        let declared = |id: ClassId| match self.file(id) {
            Some(file) => {
                let start = self.starts[file as usize];
                let parent = Some(id.0 - start);
                let types = self.files[file as usize].unit.types.iter();
                let is_member = |it: &crate::java_unit::TypeDecl| {
                    it.parent == parent && !it.is_local && it.name.as_ref() == name
                };
                let found = types.enumerate().find(|it| is_member(it.1));
                found.map(|it| ClassId(start + it.0 as u32))
            }
            None => {
                let outer = self.library.name(id.0 - self.file_of.len() as u32);
                self.find(&join(outer, name), 0)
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
        let unit = &self.files[file as usize].unit;
        let ends = |path: &str| path.rsplit('.').next() == Some(name);
        let single = unit.imports.iter().filter(|it| !it.on_demand);
        for it in single.filter(|it| ends(&it.path)) {
            if let Some(found) = self.find_path(&it.path, file) {
                return Some(Ty::plain(found));
            }
            if !it.is_static {
                return Some(Ty::outside(&it.path));
            }
        }
        if let Some(found) = self.find(&join(&unit.package, name), file) {
            return Some(Ty::plain(found));
        }
        for it in unit.imports.iter().filter(|it| it.on_demand) {
            let found = self.find(&join(&it.path, name), file);
            let member = || self.member_type(self.find_path(&it.path, file)?, name);
            if let Some(found) = found.or_else(member) {
                return Some(Ty::plain(found));
            }
        }
        self.find(&join("java.lang", name), file).map(Ty::plain)
    }

    /// `a.b.Outer.Inner`, where `Inner` may be inherited by `Outer`.
    pub(super) fn find_path(&self, path: &str, file: u32) -> Option<ClassId> {
        if let Some(found) = self.find(path, file) {
            return Some(found);
        }
        let (outer, name) = path.rsplit_once('.')?;
        self.member_type(self.find(outer, file)?, name)
    }

    /// A name that no source declares: a class of a library, or one that a build generates.
    fn missing(&self, name: &str, at: &At) -> Ty {
        let Some(file) = at.file else {
            return Ty::Unknown;
        };
        let unit = &self.files[file as usize].unit;
        let unread = |it: &crate::java_unit::Import| {
            it.on_demand && !it.path.starts_with("java.") && self.find(&it.path, file).is_none()
        };
        let inherits = std::iter::successors(at.class, |it| self.parent(*it))
            .any(|it| !self.ancestry(it).outside.is_empty());
        if inherits || unit.imports.iter().any(unread) {
            return Ty::outside(&format!("?{name}"));
        }
        Ty::outside(&join(&unit.package, name))
    }
}

fn position(params: &[TypeParam], name: &str) -> Option<u16> {
    let found = params.iter().position(|it| it.name.as_ref() == name)?;
    Some(found as u16)
}
