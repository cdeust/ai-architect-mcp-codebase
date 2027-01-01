//! The members of a type without its type arguments, and through which arguments those of a type are seen (JLS §4.8).
use super::members::Candidate;
use super::select::Opened;
use super::types::{ClassId, Ty};
use super::walk::Walk;
use super::world::World;
use std::sync::Arc;

impl World<'_> {
    /// Whether the members of `Ty::Class(class, args)` lose every type argument (JLS §4.8).
    pub(super) fn is_raw(&self, class: ClassId, args: &[Ty]) -> bool {
        args.is_empty() && !self.decl(class).params.is_empty()
    }

    /// The arguments through which the members of a type are seen: those written, or for a raw type the erasure of its
    /// parameters (JLS §4.8).
    pub(super) fn seen_through(&self, class: ClassId, args: &Arc<[Ty]>) -> Arc<[Ty]> {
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

    /// What a value of `class` gives where its class declares `ty`: as `with_args`, and the capture of `? super Integer` is
    /// also below the bound that the class declares, as in `Num<T extends Number>` (JLS §5.1.10). Inside another type
    /// nothing here holds both bounds.
    pub(super) fn given(&self, ty: &Ty, class: ClassId, seen: &[Ty]) -> Ty {
        let bounds = self.class_bounds(class).iter();
        let bound = |it: &Vec<Ty>| it.first().filter(|it| **it != self.object).cloned();
        let bounds: Vec<Option<Ty>> = bounds
            .zip(seen)
            .map(|(it, arg)| bound(it).filter(|_| matches!(arg, Ty::Super(_))))
            .collect();
        if bounds.iter().all(Option::is_none) {
            return ty.with_args(class, seen);
        }
        let above = match ty {
            Ty::Var(var) if var.class == class && var.method.is_none() => {
                bounds.get(var.index as usize).cloned().flatten()
            }
            _ => None,
        };
        if let Some(above) = above {
            let own = vec![Ty::Any; seen.len()];
            return Ty::Extends(Arc::new(above.with_args(class, &own)));
        }
        let args = seen.iter().zip(&bounds);
        let args: Vec<Ty> = args
            .map(|(arg, bound)| match bound {
                Some(_) => Ty::Unknown,
                None => arg.clone(),
            })
            .collect();
        ty.with_args(class, &args)
    }

    /// The method as a member of a raw type (JLS §4.8).
    pub(super) fn without_arguments(&self, it: Candidate) -> Candidate {
        Candidate {
            params: it.params.iter().map(|it| self.erased(it)).collect(),
            captured: Vec::new(),
            result: self.erased(&it.result),
            bounds: Vec::new(),
            ..it
        }
    }
}

impl Walk<'_, '_> {
    /// The result of a method that took a raw type for a parameterized one (JLS §15.12.2.6). `javac` infers it from the
    /// arguments alone, and then erases it: `T two(List<T> x, T t)` gives a `String` for `two(raw, "")`.
    pub(super) fn unchecked(&self, open: &Opened, one: &Candidate) -> Ty {
        match open.relation.concluded(&open.result) {
            Ty::Free => self.world.erased(&one.result),
            it => self.world.erased(&it),
        }
    }
}
