//! Whether the bounds of inference variables leave a question open (JLS §18.3, §18.4).
use super::relate::{Fit, Relation};
use super::types::Ty;
use super::walk::Mixed;

impl Relation<'_, '_> {
    /// Whether the bounds of the variables leave no question that is not asked here (JLS §18.3, §18.4). Then a method whose
    /// arguments were found to fit has type arguments indeed.
    pub(super) fn is_settled(&self) -> bool {
        (0..self.vars.len() as u32).all(|it| self.is_settled_var(it))
    }

    /// Whether the declared bound of a variable names one (`T extends Comparable<T>`).
    pub(super) fn is_tied(&self) -> bool {
        let mut declared = self.vars.iter().filter(|it| it.declared.names_one());
        declared.any(|it| it.declared.iter().any(Ty::has_infer))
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
        let mixed = if !self.is_joined(ty) {
            Mixed::No
        } else if self.is_joined_with_an_open_one(ty) {
            Mixed::Yes
        } else {
            Mixed::Joined
        };
        (mixed, self.leaves_tied(ty))
    }

    /// `two(new G<>(""), new G<>())` where nothing takes the value: the second one is a `G<Object>`, and the least upper
    /// bound of the two is not the first.
    fn is_joined_with_an_open_one(&self, ty: &Ty) -> bool {
        let is_partly_open = |it: &Ty| !is_open(it) && it.any(&is_open);
        ty.any(&|it| match it {
            Ty::Infer(var) => self.vars.get(*var as usize).is_some_and(|it| {
                let mut lower = it.lower.iter();
                lower.any(|it| is_partly_open(&it.ty))
            }),
            _ => false,
        })
    }

    /// Whether `ty` is a variable of which nothing but types below it is known.
    pub(super) fn is_only_above(&self, ty: &Ty) -> bool {
        let Ty::Infer(var) = ty else {
            return false;
        };
        self.vars.get(*var as usize).is_some_and(|it| {
            let says_nothing = it.upper.iter().all(|it| is_open(&it.ty));
            it.equal.is_empty() && says_nothing && it.captured.is_empty()
        })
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
                && !of.is_captured_again
                && !others.any(|it| it.ty != self.world.object);
        }
        if refers {
            // What a generic call in the argument leaves open meets a bound that names the variable itself.
            if others.clone().any(|it| it.is_poly) {
                return false;
            }
            // Only a type above it is known: that one has to keep the bounds itself, or what is below is not looked for.
            let upper: Vec<&Ty> = of.upper.iter().map(|it| &it.ty).collect();
            if !self.have_a_lowest(&upper) {
                return false;
            }
            let is_below = of.equal.is_empty() && !of.upper.is_empty();
            if is_below && !of.upper.iter().any(|it| self.keeps(var, &it.ty)) {
                return false;
            }
            let is_fixed = others.clone().next().is_none() || self.solution(var).is_some();
            let lower = of.lower.iter().filter(|it| !is_open(&it.ty));
            return is_fixed && (lower.count() < 2 || !of.equal.is_empty());
        }
        // An open type is below each, and says nothing.
        let upper = of.upper.iter().map(|it| &it.ty);
        let mut above: Vec<&Ty> = upper.filter(|it| !is_open(it)).collect();
        if !above.is_empty() {
            above.extend(of.declared.iter().filter(|it| **it != self.world.object));
        }
        self.have_a_lowest(&above)
    }

    /// Whether one of the types is below each other one: no class is below two that are not below one another (JLS §5.1.10).
    fn have_a_lowest(&self, above: &[&Ty]) -> bool {
        let fits = |a: &Ty, b: &Ty| a == b || Relation::new(self.world).sub(a, b) == Fit::Yes;
        let is_lowest = |low: &&Ty| above.iter().all(|it| fits(low, it));
        above.is_empty() || above.iter().any(is_lowest)
    }
}

/// Whether a type is below each other one, and so says nothing as a bound.
fn is_open(ty: &Ty) -> bool {
    matches!(ty, Ty::Null | Ty::Free)
}
