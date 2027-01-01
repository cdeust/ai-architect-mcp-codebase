//! The members of a type (JLS §8.2, §9.2, §10.7) as a place in the program can use them (§6.6).
use super::access::Through;
use super::ages::Release;
use super::fuel;
use super::names::{At, Locals};
use super::relate::Fit;
use super::types::{ClassId, MethodId, Ty};
use super::world::{Signature, World};
use crate::java_unit::{Mods, CONSTRUCTOR};
use std::sync::Arc;

/// A policy value: how many classes an unread member is tried with.
const NEAREST: usize = 6;
/// A policy value: how many types a chain of library calls suggests by its names, the first ones kept.
const HINTS: usize = 2;

/// Keeps a type that a name alone suggests.
pub(super) fn hint(ty: &Ty, into: &mut Vec<Ty>) {
    let hints = into.iter().filter(|it| matches!(it, Ty::Outside(..)));
    if hints.count() < HINTS && !into.contains(ty) {
        into.push(ty.clone());
    }
}

/// One method that a call may mean, its types seen through the receiver.
#[derive(Debug, Clone)]
pub(super) struct Candidate {
    pub(super) id: MethodId,
    pub(super) params: Vec<Ty>,
    /// For each of them, whether nothing but `null` or an open type is known to fit it.
    pub(super) captured: Vec<bool>,
    pub(super) result: Ty,
    pub(super) bounds: Vec<Vec<Ty>>,
    pub(super) varargs: bool,
    /// A nearer class, which was not read in full, may override or hide it (JLS §8.4.8), or the access to it hangs on one.
    pub(super) may_be_hidden: bool,
    /// The release of Java that it came with, when the one that compiles the call may be older; else zero.
    pub(super) late: Release,
}

impl Candidate {
    pub(super) fn is_captured(&self, arg: usize) -> bool {
        let last = self.captured.len().saturating_sub(1);
        self.captured.get(arg.min(last)).is_some_and(|it| *it)
    }
}

#[derive(Debug, Default)]
pub(super) struct Candidates {
    pub(super) list: Vec<Candidate>,
    /// A supertype that no source shows may declare another one.
    pub(super) open: bool,
}

/// What a name selects, asked from `from`.
#[derive(Debug, Clone, Copy)]
pub(super) struct Asked<'n> {
    pub(super) name: &'n str,
    pub(super) from: ClassId,
    pub(super) through: Through,
}

impl<'n> Asked<'n> {
    pub(super) fn of_itself(name: &'n str, from: ClassId) -> Self {
        let through = Through::Itself;
        Asked {
            name,
            from,
            through,
        }
    }

    pub(super) fn of_value(name: &'n str, from: ClassId) -> Self {
        let through = Through::Value;
        Asked {
            name,
            from,
            through,
        }
    }
}

/// The type of a field; whether a supertype that no source shows may declare one of that name nearer.
pub(super) struct FieldFound {
    pub(super) ty: Ty,
    pub(super) sure: bool,
    pub(super) is_static: bool,
}

impl World<'_> {
    pub(super) fn signatures(&self, class: ClassId) -> &[Signature] {
        let slot = &self.facts[class.0 as usize].signatures;
        if let Some(found) = slot.get() {
            return found;
        }
        let methods = &self.decl(class).methods;
        let all = methods.iter().enumerate().map(|(index, method)| {
            let at = At {
                file: self.file(class),
                class: Some(class),
                method: Some(index as u32),
                header_of: None,
                locals: Locals::At(None),
            };
            let params = method.params.iter().map(|it| self.resolve(&it.1, &at));
            let of = |it: &crate::java_unit::TypeParam| -> Vec<Ty> {
                it.bounds.iter().map(|it| self.resolve(it, &at)).collect()
            };
            Signature {
                params: params.collect(),
                result: self.resolve(&method.result, &at),
                bounds: walkable(
                    method.type_params.iter().map(of).collect(),
                    (class, Some(index as u32)),
                ),
            }
        });
        let _ = slot.set(all.collect());
        slot.get().map_or(&[], Vec::as_slice)
    }

    fn inside(&self, class: ClassId) -> At<'_> {
        At {
            file: self.file(class),
            class: Some(class),
            method: None,
            header_of: None,
            locals: Locals::At(None),
        }
    }

    pub(super) fn class_bounds(&self, class: ClassId) -> &[Vec<Ty>] {
        let slot = &self.facts[class.0 as usize].bounds;
        if let Some(found) = slot.get() {
            return found;
        }
        let at = self.inside(class);
        let of = |it: &crate::java_unit::TypeParam| -> Vec<Ty> {
            it.bounds.iter().map(|it| self.resolve(it, &at)).collect()
        };
        let all = self.decl(class).params.iter().map(of).collect();
        let _ = slot.set(walkable(all, (class, None)));
        slot.get().map_or(&[], Vec::as_slice)
    }

    fn field_types(&self, class: ClassId) -> &[Ty] {
        let slot = &self.facts[class.0 as usize].fields;
        if let Some(found) = slot.get() {
            return found;
        }
        let at = self.inside(class);
        let fields = self.decl(class).fields.iter();
        let _ = slot.set(fields.map(|it| self.resolve(&it.ty, &at)).collect());
        slot.get().map_or(&[], Vec::as_slice)
    }

    /// The arguments through which the members of a type are seen: those written, or for a raw type the erasure of its
    /// parameters (JLS §4.8).
    fn seen_through(&self, class: ClassId, args: &Arc<[Ty]>) -> Arc<[Ty]> {
        let params = self.decl(class).params.len();
        if params == 0 {
            return args.clone();
        }
        let bounds = self.class_bounds(class).iter();
        let bound = |it: &Vec<Ty>| it.first().unwrap_or(&self.object).clone();
        if args.is_empty() {
            return bounds.map(|it| self.erased(&bound(it))).collect();
        }
        if !args.contains(&Ty::Any) {
            return args.clone();
        }
        // The capture of `?` has the bound that the class declares (JLS §5.1.10); one that names a parameter names a `?`.
        let own = vec![Ty::Any; params];
        let captured = |it: &Vec<Ty>| Ty::Extends(Arc::new(bound(it).with_args(class, &own)));
        let pairs = args.iter().zip(bounds);
        pairs
            .map(|(arg, it)| match arg {
                Ty::Any => captured(it),
                _ => arg.clone(),
            })
            .collect()
    }

    /// Whether the members of `Ty::Class(class, args)` lose every type argument (JLS §4.8).
    pub(super) fn is_raw(&self, class: ClassId, args: &[Ty]) -> bool {
        args.is_empty() && !self.decl(class).params.is_empty()
    }

    /// The field of the class that the asking place can reach (JLS §8.3), its own first, then those it inherits.
    pub(super) fn field(
        &self,
        class: ClassId,
        args: &Arc<[Ty]>,
        asked: Asked,
    ) -> Option<FieldFound> {
        let ancestry = self.ancestry(class);
        let is_raw = self.is_raw(class, args);
        // A field hides those of the supertypes of its class, also where the call cannot reach it (JLS §8.3).
        let mut hiding: Vec<ClassId> = Vec::new();
        for (id, its) in &ancestry.all {
            let Some(index) = self.own(*id, asked.name).field else {
                continue;
            };
            if hiding.iter().any(|it| self.ancestor(*it, *id).is_some()) {
                continue;
            }
            let index = index as usize;
            let mods = self.decl(*id).fields[index].mods;
            let access = self.reaches((*id, mods), class, asked);
            if access == Fit::No {
                hiding.push(*id);
                continue;
            }
            let ty = self.field_types(*id).get(index)?;
            let is_own = *id == class && asked.through == Through::Itself;
            let ty = if is_own {
                ty.clone()
            } else {
                ty.without_outer(*id)
            };
            let seen = self.seen_through(class, args);
            let ty = ty.with_args(*id, its).with_args(class, &seen);
            let is_raw = is_raw && !self.decl(*id).params.is_empty() || self.is_raw(*id, its);
            let is_erased = is_raw && !is_own && !mods.has(Mods::STATIC);
            let ty = if is_erased { self.erased(&ty) } else { ty };
            return Some(FieldFound {
                ty,
                sure: access == Fit::Yes
                    && (*id == class || ancestry.outside.is_empty())
                    && !self.is_late_field((*id, index), asked.name),
                is_static: mods.has(Mods::STATIC),
            });
        }
        None
    }

    /// The type of a value whose declared type is a wildcard: capture, then its upper bound (JLS §5.1.10, §4.10.5).
    pub(super) fn opened(&self, ty: Ty) -> Ty {
        match ty {
            Ty::Extends(it) => self.opened((*it).clone()),
            Ty::Super(_) | Ty::Any => self.object.clone(),
            it => it,
        }
    }

    /// The classes of the project among the types and their arguments, as what an unread member of them may give. None: a
    /// library cannot name a class of the project.
    pub(super) fn near(&self, types: &[Ty]) -> Ty {
        let mut found = Vec::new();
        for it in types {
            self.gather(it, &mut found);
        }
        Ty::Near(found.into()).bounded()
    }

    fn gather(&self, ty: &Ty, into: &mut Vec<Ty>) {
        match ty {
            Ty::Class(id, _) if self.is_project(*id) => {
                // `class A extends Base<A>` comes back to itself.
                if into.len() >= NEAREST + HINTS || into.contains(ty) {
                    return;
                }
                into.push(ty.clone());
                for it in &self.ancestry(*id).outside {
                    self.gather(it, into);
                }
            }
            Ty::Near(list) => {
                for it in list.iter() {
                    match it {
                        Ty::Outside(..) => hint(it, into),
                        _ => self.gather(it, into),
                    }
                }
            }
            _ => ty.parts().iter().for_each(|it| self.gather(it, into)),
        }
    }

    /// Every method `name` of a type, without those that another one overrides.
    pub(super) fn methods(&self, on: &Ty, asked: Asked) -> Candidates {
        match on {
            Ty::Class(id, args) => self.class_methods(*id, args, asked),
            Ty::Var(var) => self.of_all(self.var_bounds(*var), asked),
            Ty::All(list) => self.of_all(list, asked),
            Ty::Extends(it) => self.methods(it, asked),
            Ty::Array(_) => {
                // JLS §10.7: `clone` of an array is public, and returns its own type.
                let through = Through::Itself;
                let mut found = self.methods(&self.object, Asked { through, ..asked });
                if asked.name == "clone" {
                    for it in &mut found.list {
                        it.result = on.clone();
                    }
                }
                found
            }
            _ => Candidates {
                list: Vec::new(),
                open: true,
            },
        }
    }

    fn of_all(&self, list: &[Ty], asked: Asked) -> Candidates {
        let mut found = Candidates::default();
        for it in list {
            let more = self.methods(it, asked);
            let may_be_hidden = found.open;
            found.open |= more.open;
            for mut it in more.list {
                it.may_be_hidden |= may_be_hidden;
                let mut before = found.list.iter_mut();
                match before.find(|other| self.overrides(other, &it)) {
                    // `<T extends Parent & Child>`: of two bounds, the one below the other overrides (JLS §8.4.8).
                    Some(other) if self.ancestor(it.id.class, other.id.class).is_some() => {
                        *other = it;
                    }
                    Some(other) if self.is_later(other, &it) => found.list.push(it),
                    Some(other) => other.may_be_hidden |= self.may_prefer(other, &it),
                    None => found.list.push(it),
                }
            }
        }
        found
    }

    /// Whether a class may have a method of this name that no source shows. Lombok writes none beside one of the same name.
    fn may_hide(&self, class: ClassId, name: &str) -> bool {
        let decl = self.decl(class);
        let is_written = |it: &u32| !decl.methods[*it as usize].mods.has(Mods::GENERATED);
        decl.mods.has(Mods::BROKEN)
            || decl.mods.has(Mods::RENAMED) && !self.own(class, name).methods.iter().any(is_written)
    }

    /// Whether the class or a supertype may have one that no source shows. Of a constructor, the class alone says it.
    fn may_lack(&self, class: ClassId, name: &str) -> bool {
        if name == CONSTRUCTOR {
            return self.decl(class).mods.has(Mods::BROKEN);
        }
        let ancestry = self.ancestry(class);
        let mut all = ancestry.all.iter();
        !ancestry.outside.is_empty() || all.any(|it| self.may_hide(it.0, name))
    }

    fn class_methods(&self, class: ClassId, args: &Arc<[Ty]>, asked: Asked) -> Candidates {
        let ancestry = self.ancestry(class);
        let of_class_alone = asked.name == CONSTRUCTOR;
        let mut found = Candidates {
            list: Vec::new(),
            open: self.may_lack(class, asked.name),
        };
        let mut seen: Option<Arc<[Ty]>> = None;
        let is_raw = self.is_raw(class, args);
        // The supertypes of a raw type are raw too, and what one without parameters declares keeps its own (JLS §4.8).
        let raw: Arc<[Ty]> = Arc::from([]);
        let mut is_hidden = false;
        for (id, its) in &ancestry.all {
            if of_class_alone && *id != class {
                break;
            }
            let its = if is_raw && *id != class { &raw } else { its };
            for index in &self.own(*id, asked.name).methods {
                let index = *index as usize;
                let method = &self.decl(*id).methods[index];
                if self.is_kept_by(*id, class, method.mods) || !fuel::spend(1 + found.list.len()) {
                    continue;
                }
                let access = self.reaches((*id, method.mods), class, asked);
                if access == Fit::No {
                    continue;
                }
                let seen = seen.get_or_insert_with(|| self.seen_through(class, args));
                let is_own = *id == class && asked.through == Through::Itself;
                let Some(mut it) = self.candidate((*id, index), is_own, (its, class, seen)) else {
                    continue;
                };
                let is_erased = is_raw && *id == class || self.is_raw(*id, its);
                if is_erased && !method.mods.has(Mods::STATIC) {
                    it = self.without_arguments(it);
                }
                it.may_be_hidden =
                    is_hidden || access == Fit::Maybe || ancestry.is_cut && self.is_interface(*id);
                it.may_be_hidden |= found.list.iter().any(|other| self.is_split(other, &it));
                let mut before = found.list.iter_mut();
                match before.find(|other| self.overrides(other, &it)) {
                    Some(other) if self.is_later(other, &it) || self.is_compared(other, &it) => {
                        found.list.push(it);
                    }
                    Some(other) => other.may_be_hidden |= self.may_prefer(other, &it),
                    None => found.list.push(it),
                }
            }
            is_hidden |= self.may_hide(*id, asked.name);
        }
        self.doubt_gone(class, asked.name, &mut found);
        found
    }

    /// The method as a member of a raw type (JLS §4.8).
    fn without_arguments(&self, it: Candidate) -> Candidate {
        Candidate {
            params: it.params.iter().map(|it| self.erased(it)).collect(),
            captured: Vec::new(),
            result: self.erased(&it.result),
            bounds: Vec::new(),
            ..it
        }
    }

    /// `is_own`: nothing stands between the call and the class that declares the method.
    fn candidate(
        &self,
        (id, index): (ClassId, usize),
        is_own: bool,
        (its, class, seen): (&Arc<[Ty]>, ClassId, &Arc<[Ty]>),
    ) -> Option<Candidate> {
        let signature = self.signatures(id).get(index)?;
        let its = self.seen_through(id, its);
        let through = |it: &Ty| {
            let it = if is_own {
                it.clone()
            } else {
                it.without_outer(id)
            };
            it.with_args(id, &its).with_args(class, seen)
        };
        let captures = |it: &Ty| it.with_args(id, &its).names_a_capture(class, seen);
        let bounds = signature.bounds.iter();
        let at = MethodId {
            class: id,
            index: index as u32,
        };
        Some(Candidate {
            id: at,
            params: signature.params.iter().map(through).collect(),
            captured: signature.params.iter().map(captures).collect(),
            result: through(&signature.result),
            bounds: bounds.map(|it| it.iter().map(through).collect()).collect(),
            varargs: self.decl(id).methods[index].mods.has(Mods::VARARGS),
            may_be_hidden: false,
            late: self.late_method(at, class),
        })
    }

    /// Whether `class` does not inherit the method for being a static one of an interface (JLS §8.4.8).
    fn is_kept_by(&self, id: ClassId, class: ClassId, mods: Mods) -> bool {
        id != class && mods.has(Mods::STATIC) && self.is_interface(id)
    }

    /// Whether two parameter types have one erasure (JLS §4.6).
    pub(super) fn erases_to(&self, a: &Ty, b: &Ty) -> bool {
        match (self.erased(a), self.erased(b)) {
            (Ty::Class(a, _), Ty::Class(b, _)) => self.is_same(a, b),
            (Ty::Array(a), Ty::Array(b)) => self.erases_to(&a, &b),
            (a, b) => a.is_known() && a == b,
        }
    }

    /// The erasure of a type (JLS §4.6).
    pub(super) fn erased(&self, ty: &Ty) -> Ty {
        match ty {
            Ty::Class(id, _) => Ty::plain(*id),
            Ty::Var(var) => self
                .var_bounds(*var)
                .first()
                .map_or_else(|| self.object.clone(), |it| self.erased(it)),
            Ty::All(list) => list.first().map_or(Ty::Unknown, |it| self.erased(it)),
            Ty::Extends(it) => self.erased(it),
            Ty::Any | Ty::Super(_) => self.object.clone(),
            Ty::Array(it) => Ty::array_of(self.erased(it)),
            _ => ty.clone(),
        }
    }
}

/// How many type parameters of one declaration may stand between one and the class that bounds it.
const LONGEST: usize = 16;

/// The bounds of the type parameters of `owner`, where each walk ends. Java forbids a parameter that leads back to itself,
/// one that an array bounds, and a variable beside another bound (JLS §4.4); of such a one, no bound is known.
fn walkable(mut all: Vec<Vec<Ty>>, owner: (ClassId, Option<u32>)) -> Vec<Vec<Ty>> {
    for list in &mut all {
        let is_alone = list.len() == 1;
        let is_error =
            |it: &Ty| matches!(it, Ty::Array(_)) || !is_alone && matches!(it, Ty::Var(_));
        if list.iter().any(is_error) {
            *list = vec![Ty::Unknown];
        }
    }
    let next = |list: &[Ty]| match list {
        [Ty::Var(var)] if (var.class, var.method) == owner => Some(var.index as usize),
        _ => None,
    };
    let ends = |list: &Vec<Ty>| {
        let mut at = next(list);
        for _ in 0..LONGEST {
            let Some(index) = at else { return true };
            at = all.get(index).and_then(|it| next(it));
        }
        false
    };
    let ends: Vec<bool> = all.iter().map(ends).collect();
    for (list, _) in all.iter_mut().zip(ends).filter(|it| !it.1) {
        *list = vec![Ty::Unknown];
    }
    all
}
