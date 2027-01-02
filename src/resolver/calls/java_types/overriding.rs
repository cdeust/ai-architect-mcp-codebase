//! Which of two methods of one name stands for the other (JLS §8.4.8).
use super::fuel;
use super::members::Candidate;
use super::relate::{Fit, Relation};
use super::types::{MethodId, Ty};
use super::world::World;
use crate::java_unit::Mods;

impl World<'_> {
    /// Whether `a`, found first, overrides or hides `b` (JLS §8.4.2, §8.4.8.1).
    pub(super) fn overrides(&self, a: &Candidate, b: &Candidate) -> bool {
        if a.params.len() != b.params.len() || a.id.class == b.id.class {
            return false;
        }
        if !fuel::spend(a.params.len()) {
            return false;
        }
        let named = |list: &[Ty]| -> Vec<Ty> {
            let each = list.iter().map(|it| it.map(&|it| renamed(it, b.id, a.id)));
            each.collect()
        };
        // JLS §8.4.4: the type parameters are the same only with the same bounds.
        let mut bounds = a.bounds.iter().zip(b.bounds.iter());
        let is_like = a.bounds.len() == b.bounds.len()
            && bounds.all(|(x, y)| {
                x.len() == y.len()
                    && fuel::spend(x.len())
                    && *x == y.map(|it| it.map(&|it| renamed(it, b.id, a.id)))
            });
        let same = |(x, y): (&Ty, &Ty)| is_like && x.is_known() && x == y;
        if !is_like && !a.bounds.is_empty() {
            return false;
        }
        let mut pairs = a.params.iter().zip(named(&b.params)).zip(b.params.iter());
        // JLS §8.4.2: or the signature of `a` is the erasure of that of `b`, and then it writes no type argument itself.
        let is_erased =
            |x: &Ty, y: &Ty| a.bounds.is_empty() && x.is_known() && *x == self.erased(y);
        pairs.all(|((x, named), y)| same((x, &named)) || is_erased(x, y))
    }

    /// Whether `javac` still compares `a` with `b`, which it hides: two static methods whose parameters are written in two
    /// ways. It then calls the more specific one, and `st(List<String>)` of a parent is more so than `st(List)`.
    /// source: `javac` 21 calls `Object a(List<X>)` of the parent in tests/cases/hidden_static.java
    pub(super) fn is_compared(&self, a: &Candidate, b: &Candidate) -> bool {
        let is_static = |it: &Candidate| {
            let methods = &self.decl(it.id.class).methods;
            methods[it.id.index as usize].mods.has(Mods::STATIC)
        };
        let named = |it: &Ty| it.map(&|it| renamed(it, b.id, a.id));
        is_static(a)
            && is_static(b)
            && a.params
                .iter()
                .zip(b.params.iter())
                .any(|(x, y)| *x != named(y))
    }

    /// Whether a compiler may prefer `b` to `a`, found first, of which neither overrides the other: two interfaces without
    /// a link declare one method, and the result of `b` is not proved to be as wide as that of `a` (JLS §15.12.2.5).
    pub(super) fn may_prefer(&self, a: &Candidate, b: &Candidate) -> bool {
        self.ancestor(a.id.class, b.id.class).is_none()
            && a.result != b.result
            && Relation::new(self).sub(&a.result, &b.result) != Fit::Yes
    }

    /// Whether `javac` may take `a`, that a class declares, for `b`, that an interface declares, where the JLS keeps both:
    /// it compares the two as they are written, and `k(Object)` is `k(T)` there, also when `T` is `String`.
    /// source: `Resolve.findMethod` of JDK 21, "most specific ambiguity [...] split by the type system"
    pub(super) fn is_split(&self, a: &Candidate, b: &Candidate) -> bool {
        let written = |it: &Candidate| {
            let signatures = self.signatures(it.id.class);
            signatures.get(it.id.index as usize).map(|it| &it.params)
        };
        let (Some(x), Some(y)) = (written(a), written(b)) else {
            return true;
        };
        !self.is_interface(a.id.class)
            && self.is_interface(b.id.class)
            && x.len() == y.len()
            && x.iter().zip(y.iter()).all(|(x, y)| self.erases_to(x, y))
            && !self.overrides(a, b)
    }
}

/// The variables of one method read as those of the other, at the same positions.
fn renamed(ty: &Ty, from: MethodId, to: MethodId) -> Option<Ty> {
    match ty {
        Ty::Var(var) if var.class == from.class && var.method == Some(from.index) => {
            let mut var = *var;
            (var.class, var.method) = (to.class, Some(to.index));
            Some(Ty::Var(var))
        }
        _ => None,
    }
}
