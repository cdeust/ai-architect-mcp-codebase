//! The types that the members of a class are declared with, read once for all the calls (JLS §8.3, §8.4).
use super::names::{At, Locals};
use super::types::{ClassId, Ty};
use super::world::{Signature, World};
use std::sync::Arc;

/// The bounds that a type parameter writes, one list for all that ask for them.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Declared {
    list: Arc<[Ty]>,
    /// One of them names a type variable, so that a call may see them in types of its own.
    names_one: bool,
}

impl Declared {
    fn new(list: Arc<[Ty]>) -> Self {
        let is_one = |it: &Ty| matches!(it, Ty::Var(_) | Ty::Infer(_));
        let names_one = list.iter().any(|it| it.any(&is_one));
        Declared { list, names_one }
    }

    /// The same with other types for the variables.
    pub(super) fn map(&self, through: impl FnMut(&Ty) -> Ty) -> Self {
        if !self.names_one {
            return self.clone();
        }
        Declared::new(self.list.iter().map(through).collect())
    }

    pub(super) fn names_one(&self) -> bool {
        self.names_one
    }

    /// How many types [`Self::map`] reads.
    pub(super) fn to_map(&self) -> usize {
        1 + if self.names_one { self.list.len() } else { 0 }
    }
}

impl std::ops::Deref for Declared {
    type Target = Arc<[Ty]>;

    fn deref(&self) -> &Arc<[Ty]> {
        &self.list
    }
}

/// How many type parameters of one declaration may stand between one and the class that bounds it.
const LONGEST: usize = 16;

impl Signature {
    fn of(params: Arc<[Ty]>, result: Ty, bounds: Arc<[Declared]>) -> Self {
        let mapped = || bounds.iter().filter(|it| it.names_one);
        let all = || {
            params
                .iter()
                .chain([&result])
                .chain(mapped().flat_map(|it| it.iter()))
        };
        let is_of_class = |it: &Ty| matches!(it, Ty::Var(var) if var.method.is_none());
        let is_closed = !all().any(|it| it.any(&is_of_class));
        let size = bounds.len() + all().map(Ty::size).sum::<usize>();
        Signature {
            is_closed,
            size,
            params,
            result,
            bounds,
        }
    }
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
            let bounds = method.type_params.iter().map(of).collect();
            let bounds = walkable(bounds, (class, Some(index as u32)));
            Signature::of(
                params.collect(),
                self.resolve(&method.result, &at),
                bounds.into(),
            )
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

    pub(super) fn class_bounds(&self, class: ClassId) -> &[Declared] {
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

    pub(super) fn field_types(&self, class: ClassId) -> &[Ty] {
        let slot = &self.facts[class.0 as usize].fields;
        if let Some(found) = slot.get() {
            return found;
        }
        let at = self.inside(class);
        let fields = self.decl(class).fields.iter();
        let _ = slot.set(fields.map(|it| self.resolve(&it.ty, &at)).collect());
        slot.get().map_or(&[], Vec::as_slice)
    }
}

/// The bounds of the type parameters of `owner`, where each walk ends. Java forbids a parameter that leads back to itself,
/// one that an array bounds, and a variable beside another bound (JLS §4.4); of such a one, no bound is known.
fn walkable(mut all: Vec<Vec<Ty>>, owner: (ClassId, Option<u32>)) -> Vec<Declared> {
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
    all.into_iter().map(|it| Declared::new(it.into())).collect()
}
