//! The bounds of inference variables and their resolution (JLS §18.1.3, §18.4).
use super::fuel;
use super::relate::{Fit, Relation};
use super::signatures::Declared;
use super::types::{ClassId, Ty, VarId};
use super::world::World;
use std::sync::Arc;

/// A type that an argument or the target sets against a variable.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Bound {
    pub(super) ty: Ty,
    /// It comes from a generic call, whose own target may still change it (JLS §15.12.2.6).
    pub(super) is_poly: bool,
}

#[derive(Debug, Default, Clone)]
pub(super) struct Bounds {
    pub(super) equal: Vec<Bound>,
    pub(super) lower: Vec<Bound>,
    pub(super) upper: Vec<Bound>,
    /// The wildcards whose capture the variable is: each is a type of its own (JLS §5.1.10).
    pub(super) captured: Vec<Bound>,
    /// One of them was met again, which makes another type of it.
    pub(super) is_captured_again: bool,
    /// The bounds that the declaration writes.
    pub(super) declared: Declared,
}

impl Relation<'_, '_> {
    /// Adds one variable for each of `declared`, whose bounds already name the new variables.
    pub(super) fn add_vars(&mut self, declared: Vec<Declared>) {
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
        let bound = self.noted(ty);
        if !push(&mut self.var(var).lower, &bound) {
            return Fit::Yes;
        }
        let mut fit = self.within_declared(var, ty);
        let of = self.var(var).clone();
        for it in of.equal.iter().chain(&of.upper) {
            fit = fit.min(self.agree(&bound, it, Self::sub));
        }
        for it in &of.captured {
            // Nothing but the lower bound of a capture is below it (JLS §4.10.2).
            fit = fit.min(
                self.agree(&bound, it, |relation, ty, captured| match captured {
                    Ty::Super(lower) => relation.sub(ty, lower),
                    _ => relation.unlike(ty),
                }),
            );
        }
        fit
    }

    pub(super) fn bound_above(&mut self, var: u32, ty: &Ty) -> Fit {
        let bound = self.noted(ty);
        if !push(&mut self.var(var).upper, &bound) {
            return Fit::Yes;
        }
        let of = self.var(var).clone();
        let below = of.equal.iter().chain(&of.lower).chain(&of.captured);
        below.fold(Fit::Yes, |fit, it| {
            fit.min(self.agree(it, &bound, Self::sub))
        })
    }

    pub(super) fn bound_equal(&mut self, var: u32, ty: &Ty) -> Fit {
        if matches!(ty, Ty::Prim(_)) {
            return Fit::No;
        }
        let bound = self.noted(ty);
        if matches!(ty, Ty::Extends(_) | Ty::Any | Ty::Super(_)) {
            return self.bound_by_capture(var, bound);
        }
        if !push(&mut self.var(var).equal, &bound) {
            return Fit::Yes;
        }
        let mut fit = self.within_declared(var, ty);
        // JLS §18.3.1: what equals a variable equals, contains and is below what its other bounds say.
        let of = self.var(var).clone();
        for it in of.equal.iter().filter(|it| **it != bound) {
            fit = fit.min(self.agree(it, &bound, Self::same));
        }
        for it in &of.lower {
            fit = fit.min(self.agree(it, &bound, Self::sub));
        }
        for it in &of.upper {
            fit = fit.min(self.agree(&bound, it, Self::sub));
        }
        for it in &of.captured {
            fit = fit.min(self.agree(&bound, it, |it, ty, _| it.unlike(ty)));
        }
        fit
    }

    /// `List<? extends Number>` against `List<T>`: the variable is the capture, and no other type is.
    fn bound_by_capture(&mut self, var: u32, bound: Bound) -> Fit {
        if !push(&mut self.var(var).captured, &bound) {
            // What the others say of it was noted when it was met first.
            self.var(var).is_captured_again = true;
            return self.agree(&bound, &bound, |it, ty, _| it.unlike(ty));
        }
        let of = self.var(var).clone();
        let mut fit = match &bound.ty {
            Ty::Extends(upper) => self.within_declared(var, upper),
            // The parameter that the wildcard stands for may have a bound of its own.
            _ => {
                let object = self.world.object.clone();
                self.within_declared(var, &object).max(Fit::Maybe)
            }
        };
        let others = of.captured.iter().filter(|it| **it != bound);
        for it in of.equal.iter().chain(&of.lower).chain(others) {
            fit = fit.min(self.agree(it, &bound, |it, ty, _| it.unlike(ty)));
        }
        for it in &of.upper {
            fit = fit.min(self.agree(&bound, it, Self::sub));
        }
        fit
    }

    /// Whether a type may stand for the capture of a wildcard, which is no type that a program can write.
    fn unlike(&self, ty: &Ty) -> Fit {
        match ty {
            Ty::Null | Ty::Free | Ty::Infer(_) => Fit::Yes,
            it if !it.is_known() || self.is_shared => Fit::Maybe,
            _ => Fit::No,
        }
    }

    fn noted(&self, ty: &Ty) -> Bound {
        Bound {
            ty: ty.clone(),
            is_poly: self.is_poly,
        }
    }

    /// Whether two bounds of one variable can hold at once.
    fn agree(
        &mut self,
        a: &Bound,
        b: &Bound,
        holds: impl FnOnce(&mut Self, &Ty, &Ty) -> Fit,
    ) -> Fit {
        let before = std::mem::replace(&mut self.is_poly, a.is_poly || b.is_poly);
        let fit = self.between_bounds(|it| holds(it, &a.ty, &b.ty));
        let fit = self.softened(fit);
        self.is_poly = before;
        fit
    }

    /// `javac` 21 lets `List` be the `T extends List<String>` of a `List<T>`, for it converts between two bounds.
    fn between_bounds(&mut self, holds: impl FnOnce(&mut Self) -> Fit) -> Fit {
        let within = std::mem::replace(&mut self.is_within, false);
        let fit = holds(self);
        self.is_within = within;
        fit
    }

    /// Whether `ty` is within the declared bounds of the variable; what they say of other variables is noted.
    fn within_declared(&mut self, var: u32, ty: &Ty) -> Fit {
        if matches!(ty, Ty::Null | Ty::Free) || !ty.is_known() || ty.has_infer() {
            return Fit::Yes;
        }
        let declared = self.var(var).declared.clone();
        let mut worst = Fit::Yes;
        for bound in declared.iter() {
            let fit = self.between_bounds(|it| it.sub(ty, bound));
            // The arguments of a bound may name variables that later arguments fix.
            let fit = if fit == Fit::No && bound.has_infer() {
                self.erased_sub(ty, bound)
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
        if open.contains(&var) || fuel::is_out() {
            return None;
        }
        open.push(var);
        let bounds = self.vars.get(var as usize)?;
        let mut proper = |list: &[Bound]| -> Vec<Ty> {
            let found = list.iter().filter_map(|it| self.closed(&it.ty, open));
            found
                .filter(|it| !matches!(it, Ty::Null | Ty::Free))
                .collect()
        };
        let mut found = proper(&bounds.equal).into_iter().next();
        if found.is_none() {
            // The bound of a capture is what later calls read.
            let captured = bounds.captured.iter().filter_map(|it| match &it.ty {
                Ty::Extends(upper) => Some(Bound {
                    ty: (**upper).clone(),
                    ..*it
                }),
                _ => None,
            });
            let lower: Vec<Bound> = bounds.lower.iter().cloned().chain(captured).collect();
            let lower = proper(&lower);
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

/// Adds a bound, unless it is there.
fn push(list: &mut Vec<Bound>, bound: &Bound) -> bool {
    let is_new = fuel::spend(1 + list.len()) && !list.contains(bound);
    if is_new {
        list.push(bound.clone());
    }
    is_new
}

impl World<'_> {
    /// The declared bounds of a type variable; `Object` when it writes none.
    pub(super) fn var_bounds(&self, var: VarId) -> &[Ty] {
        let found = self.declared(var);
        found.map_or(std::slice::from_ref(&self.object), |it| it)
    }

    /// The same as a list of its own.
    pub(super) fn held_bounds(&self, var: VarId) -> Arc<[Ty]> {
        let found = self.declared(var);
        found.map_or_else(|| Arc::from([self.object.clone()]), |it| Arc::clone(it))
    }

    fn declared(&self, var: VarId) -> Option<&Declared> {
        let list = match var.method {
            Some(index) => {
                let all = self.signatures(var.class);
                all.get(index as usize).map(|it| &*it.bounds)
            }
            None => Some(self.class_bounds(var.class)),
        };
        list.and_then(|it| it.get(var.index as usize))
    }

    /// The least upper bound of reference types (JLS §4.10.4), with the arguments that all of them share.
    pub(super) fn least_upper(&self, list: &[Ty]) -> Ty {
        let Some((first, rest)) = list.split_first().filter(|_| !fuel::is_out()) else {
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
        self.common(list).bounded()
    }

    fn common(&self, list: &[Ty]) -> Ty {
        let classes: Vec<(ClassId, &Arc<[Ty]>)> = list
            .iter()
            .filter_map(|it| match it {
                Ty::Class(id, args) => Some((*id, args)),
                _ => None,
            })
            .collect();
        // An array has supertypes too, and so has the variable of a type.
        if classes.len() != list.len() {
            return Ty::Unknown;
        }
        let shared = |target: ClassId| {
            classes
                .iter()
                .all(|it| self.ancestor(it.0, target).is_some())
        };
        let above = self.ancestry(classes[0].0).all.iter().map(|it| it.0);
        if !fuel::spend(classes.len() * above.len()) {
            return Ty::Unknown;
        }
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

    /// What the classes have in common of `target`. Two arguments that differ give a wildcard (JLS §4.10.4), of which the
    /// bound is not read.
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
                    *arg = Ty::Extends(Arc::new(Ty::Unknown));
                }
            }
        }
        Ty::Class(target, found.into())
    }
}
