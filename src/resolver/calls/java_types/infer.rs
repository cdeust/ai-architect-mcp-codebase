//! The bounds of inference variables and their resolution (JLS §18.1.3, §18.4).
use super::fuel;
use super::relate::{Fit, Relation};
use super::types::{ClassId, Ty, VarId};
use super::walk::Mixed;
use super::world::World;
use std::sync::Arc;

/// A type that an argument or the target sets against a variable.
#[derive(Debug, Clone, PartialEq)]
struct Bound {
    ty: Ty,
    /// It comes from a generic call, whose own target may still change it (JLS §15.12.2.6).
    is_poly: bool,
}

#[derive(Debug, Default, Clone)]
pub(super) struct Bounds {
    equal: Vec<Bound>,
    lower: Vec<Bound>,
    upper: Vec<Bound>,
    /// The wildcards whose capture the variable is: each is a type of its own (JLS §5.1.10).
    captured: Vec<Bound>,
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
        let of = self.var(var).clone();
        self.var(var).captured.push(bound.clone());
        let mut fit = match &bound.ty {
            Ty::Extends(upper) => self.within_declared(var, upper),
            // The parameter that the wildcard stands for may have a bound of its own.
            _ => {
                let object = self.world.object.clone();
                self.within_declared(var, &object).max(Fit::Maybe)
            }
        };
        for it in of.equal.iter().chain(&of.lower).chain(&of.captured) {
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
        let fit = holds(self, &a.ty, &b.ty);
        let fit = self.softened(fit);
        self.is_poly = before;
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

impl Relation<'_, '_> {
    /// Whether the bounds of the variables leave no question that is not asked here (JLS §18.3, §18.4). Then a method whose
    /// arguments were found to fit has type arguments indeed.
    pub(super) fn is_settled(&self) -> bool {
        (0..self.vars.len() as u32).all(|it| self.is_settled_var(it))
    }

    /// Whether the declared bound of a variable names one (`T extends Comparable<T>`).
    pub(super) fn is_tied(&self) -> bool {
        let mut declared = self.vars.iter().flat_map(|it| &it.declared);
        declared.any(Ty::has_infer)
    }

    /// Whether `ty` names a variable that stands for the least upper bound of several types: each of these has to fit the
    /// parameter that takes the value (JLS §18.5.2.1).
    fn is_joined(&self, ty: &Ty) -> bool {
        ty.any(&|it| match it {
            Ty::Infer(var) => self.vars.get(*var as usize).is_some_and(|it| {
                let lower = it.lower.iter().filter(|it| !is_open(&it.ty));
                it.equal.is_empty() && lower.count() > 1
            }),
            _ => false,
        })
    }

    /// What the variables that `ty` names leave to ask of it as an argument.
    pub(super) fn leaves(&self, ty: &Ty) -> (Mixed, bool) {
        let joined = self.is_joined(ty).then_some(Mixed::Joined);
        (joined.unwrap_or(Mixed::No), self.leaves_tied(ty))
    }

    /// Whether `ty` names a variable without a solution that is not free to be what a target asks: it declares a bound, or
    /// `ty` names it twice (JLS §18.5.2.1).
    fn leaves_tied(&self, ty: &Ty) -> bool {
        (0..self.vars.len() as u32).any(|var| {
            let count = std::cell::Cell::new(0_u32);
            ty.any(&|it| {
                count.set(count.get() + u32::from(*it == Ty::Infer(var)));
                count.get() > 1
            });
            let is_tied = count.get() > 1 || count.get() == 1 && self.has_bound(var);
            is_tied && self.solution(var).is_none()
        })
    }

    fn has_bound(&self, var: u32) -> bool {
        let mut declared = self.vars[var as usize].declared.iter();
        declared.any(|it| *it != self.world.object)
    }

    /// Whether `to` asks nothing of the type arguments of a value.
    pub(super) fn is_any_of_its_class(&self, to: &Ty) -> bool {
        match to {
            Ty::Infer(var) => !self.has_bound(*var),
            _ => to.parts().is_empty(),
        }
    }

    /// Whether `ty` is within each of the bounds that the variable declares, when it stands for it.
    fn keeps(&self, var: u32, ty: &Ty) -> bool {
        let named = |it: &Ty| (*it == Ty::Infer(var)).then(|| ty.clone());
        let mut declared = self.vars[var as usize].declared.iter();
        declared.all(|it| {
            let bound = it.map(&named);
            !bound.has_infer() && Relation::new(self.world).sub(ty, &bound) == Fit::Yes
        })
    }

    fn is_settled_var(&self, var: u32) -> bool {
        let of = &self.vars[var as usize];
        let mut others = of.equal.iter().chain(&of.lower).chain(&of.upper);
        let refers = of.declared.iter().any(Ty::has_infer);
        // The capture of a wildcard is like no other type: `T extends Comparable<T>` and it never agree.
        if !of.captured.is_empty() {
            return !refers
                && of.captured.len() == 1
                && !others.any(|it| it.ty != self.world.object);
        }
        if refers {
            // What a generic call in the argument leaves open meets a bound that names the variable itself.
            if others.clone().any(|it| it.is_poly) {
                return false;
            }
            // Only a type above it is known: that one has to keep the bounds itself, or what is below is not looked for.
            let is_below = of.equal.is_empty() && !of.upper.is_empty();
            if is_below && !of.upper.iter().any(|it| self.keeps(var, &it.ty)) {
                return false;
            }
            let is_fixed = others.clone().next().is_none() || self.solution(var).is_some();
            let lower = of.lower.iter().filter(|it| !is_open(&it.ty));
            return is_fixed && (lower.count() < 2 || !of.equal.is_empty());
        }
        // No class is below two that are not below one another (JLS §5.1.10). An open type is below each, and says nothing.
        let declared = of.declared.iter().filter(|it| **it != self.world.object);
        let upper = of.upper.iter().map(|it| &it.ty);
        let mut above: Vec<&Ty> = upper.filter(|it| !is_open(it)).collect();
        let is_free = above.is_empty();
        above.extend(declared);
        let fits = |a: &Ty, b: &Ty| Relation::new(self.world).sub(a, b) == Fit::Yes;
        is_free
            || above
                .iter()
                .any(|low| above.iter().all(|it| it == low || fits(low, it)))
    }
}

/// Whether a type is below each other one, and so says nothing as a bound.
fn is_open(ty: &Ty) -> bool {
    matches!(ty, Ty::Null | Ty::Free)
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
