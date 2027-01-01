//! The members of a type without its type arguments, and through which arguments those of a type are seen (JLS §4.8).
use super::members::Candidate;
use super::types::{ClassId, Ty};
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
