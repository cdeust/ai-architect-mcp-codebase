//! The bounds of inference variables and their resolution (JLS §18.1.3, §18.4).
use super::relate::{Fit, Relation};
use super::types::{ClassId, Ty, VarId};
use super::world::World;
use std::sync::Arc;

#[derive(Debug, Default, Clone)]
pub(super) struct Bounds {
    equal: Vec<Ty>,
    lower: Vec<Ty>,
    upper: Vec<Ty>,
    /// The bounds that the declaration writes.
    pub(super) declared: Vec<Ty>,
}

impl Relation<'_, '_> {
    /// Adds one variable for each of `declared`, whose bounds already name the new variables.
    pub(super) fn add_vars(&mut self, declared: Vec<Vec<Ty>>) {
        let bounds = declared.into_iter().map(|declared| Bounds {
            declared,
            ..Bounds::default()
        });
        self.vars.extend(bounds);
    }

    /// The bounds of a variable. One that no declaration added has none.
    fn var(&mut self, var: u32) -> &mut Bounds {
        let index = var as usize;
        if self.vars.len() <= index {
            self.vars.resize_with(index + 1, Bounds::default);
        }
        &mut self.vars[index]
    }

    pub(super) fn bound_below(&mut self, var: u32, ty: &Ty) -> Fit {
        if matches!(ty, Ty::Prim(_)) {
            return Fit::No;
        }
        let fit = self.within_declared(var, ty);
        push(&mut self.var(var).lower, ty);
        fit
    }

    pub(super) fn bound_above(&mut self, var: u32, ty: &Ty) {
        push(&mut self.var(var).upper, ty);
    }

    pub(super) fn bound_equal(&mut self, var: u32, ty: &Ty) -> Fit {
        if matches!(ty, Ty::Prim(_)) {
            return Fit::No;
        }
        // `List<? extends T>` against `List<X>` captures: the bound is what later calls read.
        match ty {
            Ty::Extends(it) => {
                push(&mut self.var(var).lower, it);
                return Fit::Yes;
            }
            Ty::Any | Ty::Super(_) => return Fit::Yes,
            _ => {}
        }
        let fit = self.within_declared(var, ty);
        push(&mut self.var(var).equal, ty);
        fit
    }

    /// Whether `ty` is within the declared bounds of the variable; what they say of other variables is noted.
    fn within_declared(&mut self, var: u32, ty: &Ty) -> Fit {
        if matches!(ty, Ty::Null | Ty::Free) || !ty.is_known() || ty.has_infer() {
            return Fit::Yes;
        }
        let declared = self.var(var).declared.clone();
        let mut worst = Fit::Yes;
        for bound in declared {
            if matches!(bound, Ty::Infer(_)) {
                self.sub(ty, &bound);
                continue;
            }
            let fit = self.sub(ty, &bound);
            // The arguments of a bound may name variables that later arguments fix.
            let fit = if fit == Fit::No && bound.has_infer() {
                self.erased_sub(ty, &bound)
            } else {
                fit
            };
            worst = worst.min(fit);
        }
        worst
    }

    fn erased_sub(&mut self, ty: &Ty, bound: &Ty) -> Fit {
        match bound {
            Ty::Class(id, _) => self.sub(ty, &Ty::plain(*id)),
            _ => Fit::Maybe,
        }
    }

    /// The type of the variable, when a bound gives one.
    pub(super) fn solution(&self, var: u32) -> Option<Ty> {
        self.solve(var, &mut Vec::new())
    }

    fn solve(&self, var: u32, open: &mut Vec<u32>) -> Option<Ty> {
        if open.contains(&var) {
            return None;
        }
        open.push(var);
        let bounds = self.vars.get(var as usize)?;
        let mut proper = |list: &[Ty]| -> Vec<Ty> {
            let found = list.iter().filter_map(|it| self.closed(it, open));
            found
                .filter(|it| !matches!(it, Ty::Null | Ty::Free))
                .collect()
        };
        let mut found = proper(&bounds.equal).into_iter().next();
        if found.is_none() {
            let lower = proper(&bounds.lower);
            if !lower.is_empty() {
                found = Some(self.world.least_upper(&lower));
            }
        }
        if found.is_none() {
            let upper = proper(&bounds.upper);
            found = upper.into_iter().find(|it| *it != self.world.object);
        }
        open.pop();
        found
    }

    /// `ty` with every variable solved, or nothing when one is open.
    fn closed(&self, ty: &Ty, open: &mut Vec<u32>) -> Option<Ty> {
        if !ty.has_infer() {
            return Some(ty.clone());
        }
        if let Ty::Infer(var) = ty {
            return self.solve(*var, open);
        }
        let open = std::cell::RefCell::new((open, true));
        let found = ty.map(&|it| match it {
            Ty::Infer(var) => {
                let mut open = open.borrow_mut();
                let found = self.solve(*var, open.0);
                open.1 &= found.is_some();
                Some(found.unwrap_or(Ty::Free))
            }
            _ => None,
        });
        let is_closed = open.borrow().1;
        is_closed.then_some(found)
    }

    /// `ty` with every variable that has a solution replaced by it, and the others by [`Ty::Free`].
    pub(super) fn applied(&self, ty: &Ty) -> Ty {
        if !ty.has_infer() {
            return ty.clone();
        }
        ty.map(&|it| match it {
            Ty::Infer(var) => Some(self.solution(*var).unwrap_or(Ty::Free)),
            _ => None,
        })
    }

    /// The same for the value of a call that nothing targets: an open variable is its first bound (JLS §18.4).
    pub(super) fn concluded(&self, ty: &Ty) -> Ty {
        let Ty::Infer(var) = ty else {
            return self.applied(ty);
        };
        if let Some(found) = self.solution(*var) {
            return found;
        }
        let bounds = self.vars.get(*var as usize);
        let first = bounds.and_then(|it| it.declared.iter().find(|it| !it.has_infer()));
        match first {
            Some(it) if *it != self.world.object => it.clone(),
            _ => Ty::Free,
        }
    }
}

fn push(list: &mut Vec<Ty>, ty: &Ty) {
    if !list.contains(ty) {
        list.push(ty.clone());
    }
}

impl World<'_> {
    /// The declared bounds of a type variable; `Object` when it writes none.
    pub(super) fn var_bounds(&self, var: VarId) -> &[Ty] {
        let list = match var.method {
            Some(index) => {
                let all = self.signatures(var.class);
                all.get(index as usize).map(|it| it.bounds.as_slice())
            }
            None => Some(self.class_bounds(var.class)),
        };
        let found = list.and_then(|it| it.get(var.index as usize));
        found.map_or(std::slice::from_ref(&self.object), Vec::as_slice)
    }

    /// The least upper bound of reference types (JLS §4.10.4), with the arguments that all of them share.
    pub(super) fn least_upper(&self, list: &[Ty]) -> Ty {
        let Some((first, rest)) = list.split_first() else {
            return Ty::Unknown;
        };
        if rest.iter().all(|it| it == first) {
            return first.clone();
        }
        if list
            .iter()
            .any(|it| !it.is_known() || matches!(it, Ty::Outside(..)))
        {
            return self.near(list);
        }
        // `completedFuture(null)` leaves open what another value says.
        let is_open = |it: &&Ty| it.any(&|it| *it == Ty::Free);
        let closed = list.iter().filter(|it| !is_open(it));
        for it in closed.chain(list.iter().filter(is_open)) {
            let mut relation = Relation::new(self);
            if list.iter().all(|other| relation.sub(other, it) == Fit::Yes) {
                return it.clone();
            }
        }
        self.common(list)
    }

    fn common(&self, list: &[Ty]) -> Ty {
        let classes: Vec<(ClassId, &Arc<[Ty]>)> = list
            .iter()
            .filter_map(|it| match it {
                Ty::Class(id, args) => Some((*id, args)),
                _ => None,
            })
            .collect();
        if classes.len() != list.len() {
            return self.object.clone();
        }
        let shared = |target: ClassId| {
            classes
                .iter()
                .all(|it| self.ancestor(it.0, target).is_some())
        };
        let above = self.ancestry(classes[0].0).all.iter().map(|it| it.0);
        let shared: Vec<ClassId> = above
            .filter(|it| Ty::plain(*it) != self.object && shared(*it))
            .collect();
        let least = shared.iter().filter(|it| {
            let below = |other: &&ClassId| other != it && self.ancestor(**other, **it).is_some();
            !shared.iter().any(|other| below(&other))
        });
        let found: Vec<Ty> = least.map(|it| self.shared_type(&classes, *it)).collect();
        match found.len() {
            0 => self.object.clone(),
            1 => found.into_iter().next().unwrap_or(Ty::Unknown),
            _ => Ty::All(found.into()),
        }
    }

    fn shared_type(&self, classes: &[(ClassId, &Arc<[Ty]>)], target: ClassId) -> Ty {
        let mut each = classes.iter().map(|(id, args)| {
            let with = self.ancestor(*id, target);
            with.map_or_else(Vec::new, |it| {
                it.iter().map(|it| it.with_args(*id, args)).collect()
            })
        });
        let mut found = each.next().unwrap_or_default();
        for other in each {
            for (i, arg) in found.iter_mut().enumerate() {
                if other.get(i) != Some(arg) {
                    *arg = Ty::Unknown;
                }
            }
        }
        Ty::Class(target, found.into())
    }
}
