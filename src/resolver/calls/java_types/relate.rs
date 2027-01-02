//! Subtyping (JLS §4.10), containment (§4.5.1) and the conversions of an argument (§5.3), with three answers: a type
//! that no source shows neither proves nor refutes. The same walk gives the bounds of inference variables (JLS §18.2).
use super::fuel;
use super::infer::Bounds;
use super::types::{widens, ClassId, Ty};
use super::world::World;
use crate::java_unit::Prim;

/// How well a type fits, worst first, so that the least of several is that of all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Fit {
    No,
    Maybe,
    Yes,
}

/// The three phases of JLS §15.12.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Phase {
    /// By subtyping alone (§15.12.2.2).
    Strict,
    /// With boxing (§15.12.2.3).
    Loose,
    /// With a variable number of arguments (§15.12.2.4).
    Variable,
}

pub(super) const PHASES: [Phase; 3] = [Phase::Strict, Phase::Loose, Phase::Variable];

/// A policy value: the nesting of type arguments past which a relation is left unknown. `T extends Comparable<T>` has no
/// end of its own.
const DEEPEST: u8 = 12;

pub(super) struct Relation<'w, 'a> {
    pub(super) world: &'w World<'a>,
    /// The bounds of each inference variable of the call.
    pub(super) vars: Vec<Bounds>,
    /// The type arguments of a generic call are fixed by its target (JLS §15.12.2.6): a difference in them refutes
    /// nothing.
    pub(super) is_poly: bool,
    /// The question is on subtypes alone: a raw type is none of a parameterized one (JLS §4.10.2), and converts to it.
    pub(super) is_strict: bool,
    /// Two arguments may have one capture: `x` in `Optional.of(o.getClass()).map(x -> m(x, x))` was captured before.
    pub(super) is_shared: bool,
    /// A raw type went to a parameterized one (JLS §5.1.9): the method that takes it gives the erasure of its result
    /// (JLS §15.12.2.6).
    pub(super) is_unchecked: bool,
    depth: u8,
    /// Between type arguments, where nothing is converted (JLS §4.5.1, §4.10.2).
    pub(super) is_within: bool,
}

impl<'w, 'a> Relation<'w, 'a> {
    pub(super) fn new(world: &'w World<'a>) -> Self {
        Self {
            world,
            vars: Vec::new(),
            is_poly: false,
            is_strict: false,
            is_shared: false,
            is_unchecked: false,
            depth: 0,
            is_within: false,
        }
    }

    /// Whether an argument of type `from` can be passed to a parameter of type `to` in this phase.
    pub(super) fn converts(&mut self, from: &Ty, to: &Ty, phase: Phase) -> Fit {
        match (from, to) {
            (Ty::Unknown | Ty::Near(_), _) | (_, Ty::Unknown | Ty::Near(_)) => Fit::Maybe,
            (Ty::Prim(Prim::Void), _) | (_, Ty::Prim(Prim::Void)) => Fit::No,
            (Ty::Prim(a), Ty::Prim(b)) => sure(widens(*a, *b)),
            (_, _) if phase == Phase::Strict && is_prim(from) != is_prim(to) => {
                // A generic call is typed again for a primitive target (JLS §18.5.2.1).
                if *from == Ty::Free {
                    Fit::Maybe
                } else {
                    Fit::No
                }
            }
            (Ty::Prim(a), _) => {
                let boxed = self.boxed(*a);
                self.sub(&boxed, to)
            }
            (_, Ty::Prim(b)) => self.unboxes(from, *b),
            _ => self.sub(from, to),
        }
    }

    pub(super) fn boxed(&self, prim: Prim) -> Ty {
        let mut boxes = self.world.boxes.iter();
        let found = boxes.find(|it| it.0 == prim);
        found.map_or(Ty::Unknown, |it| it.1.clone())
    }

    fn unboxes(&mut self, from: &Ty, to: Prim) -> Fit {
        match self.unboxed(from) {
            Some(prim) => sure(widens(prim, to)),
            None if matches!(from, Ty::Free) || !from.is_known() => Fit::Maybe,
            None => Fit::No,
        }
    }

    /// The primitive type that a value unboxes to (JLS §5.1.8); a primitive type is its own.
    pub(super) fn unboxed(&self, ty: &Ty) -> Option<Prim> {
        match ty {
            Ty::Prim(it) => Some(*it),
            Ty::Class(..) => {
                let found = self.world.boxes.iter().find(|it| it.1 == *ty);
                found.map(|it| it.0)
            }
            Ty::Extends(it) => self.unboxed(it),
            Ty::Var(var) => {
                // Only the first bound may be a class (JLS §4.4).
                let bounds = self.world.var_bounds(*var);
                bounds.first().and_then(|it| self.unboxed(it))
            }
            _ => None,
        }
    }

    /// Whether `a` is a subtype of `b`, two reference types.
    pub(super) fn sub(&mut self, a: &Ty, b: &Ty) -> Fit {
        if self.depth >= DEEPEST || !fuel::spend(1) {
            return Fit::Maybe;
        }
        self.depth += 1;
        let found = self.sub_step(a, b);
        self.depth -= 1;
        found
    }

    fn sub_step(&mut self, a: &Ty, b: &Ty) -> Fit {
        let world = self.world;
        match (a, b) {
            (Ty::Infer(i), Ty::Infer(j)) if i == j => Fit::Yes,
            (_, Ty::Infer(i)) => self.bound_below(*i, a),
            (Ty::Infer(i), _) => self.bound_above(*i, b),
            (Ty::Unknown | Ty::Near(_), _) | (_, Ty::Unknown | Ty::Near(_)) => Fit::Maybe,
            (Ty::Free | Ty::Null, _) => sure(!is_prim(b)),
            (_, Ty::Free) => sure(!is_prim(a)),
            (_, _) if *b == self.world.object => sure(!is_prim(a)),
            // The bound of a wildcard stands for its capture.
            (Ty::Extends(it), _) => self.sub(it, b),
            (Ty::Super(_) | Ty::Any, _) => self.sub(&world.object, b),
            (_, Ty::Super(it)) => self.sub(a, it),
            (_, Ty::Extends(_) | Ty::Any) => Fit::Maybe,
            (_, Ty::All(list)) => self.every(list, |it, one| it.sub(a, one)),
            (Ty::All(list), _) => self.some(list, |it, one| it.sub(one, b)),
            (Ty::Var(x), Ty::Var(y)) if x == y => Fit::Yes,
            (Ty::Var(x), _) => {
                let bounds = self.world.var_bounds(*x).to_vec();
                self.some(&bounds, |it, one| it.sub(one, b))
            }
            (_, Ty::Var(_)) => match a {
                Ty::Outside(..) => Fit::Maybe,
                _ => Fit::No,
            },
            (Ty::Array(x), Ty::Array(y)) => match (&**x, &**y) {
                (Ty::Prim(x), Ty::Prim(y)) => sure(x == y),
                (Ty::Prim(_), Ty::Infer(_)) => Fit::No,
                (x, y) => self.sub(x, y),
            },
            (Ty::Array(_), Ty::Class(id, _)) => {
                let name = self.world.api_name(*id);
                sure(matches!(
                    name,
                    "java.lang.Cloneable" | "java.io.Serializable"
                ))
            }
            (Ty::Array(_), _) | (_, Ty::Array(_)) => Fit::No,
            (Ty::Class(id, args), _) => self.class_sub(*id, args, b),
            (Ty::Outside(..), _) => self.outside_sub(a, b),
            _ => Fit::No,
        }
    }

    fn every(&mut self, list: &[Ty], mut fits: impl FnMut(&mut Self, &Ty) -> Fit) -> Fit {
        let each = list.iter().map(|it| fits(self, it));
        each.min().unwrap_or(Fit::Yes)
    }

    fn some(&mut self, list: &[Ty], mut fits: impl FnMut(&mut Self, &Ty) -> Fit) -> Fit {
        let each = list.iter().map(|it| fits(self, it));
        each.max().unwrap_or(Fit::No)
    }

    /// `UserRepo extends JpaRepository<User, Long>` for a parameter `CrudRepository<T, ID>`: no source says which argument
    /// is `T`, and each is likely.
    fn note_near(&mut self, a: &Ty, b: &Ty) {
        if !b.has_infer() {
            return;
        }
        let near = self.world.near(std::slice::from_ref(a));
        if near.is_near() {
            for it in b.parts() {
                self.sub(&near, it);
            }
        }
    }

    fn class_sub(&mut self, id: ClassId, args: &[Ty], b: &Ty) -> Fit {
        let fit = self.class_sub_of_21(id, args, b);
        match b {
            Ty::Class(above, _) if self.world.is_late_link(id, *above) => fit.min(Fit::Maybe),
            _ => fit,
        }
    }

    /// As the API of Java 21 has it.
    fn class_sub_of_21(&mut self, id: ClassId, args: &[Ty], b: &Ty) -> Fit {
        let world = self.world;
        match b {
            Ty::Class(target, wanted) => {
                let Some(with) = world.ancestor(id, *target) else {
                    return if world.ancestry(id).outside.is_empty() {
                        Fit::No
                    } else {
                        self.when_outside(b)
                    };
                };
                let raw = args.is_empty() && !world.decl(id).params.is_empty();
                if wanted.is_empty() {
                    return Fit::Yes;
                }
                // Unchecked conversion (JLS §5.1.9).
                if raw || with.is_empty() {
                    // To `List<?>` nothing is left unchecked.
                    let is_any = |it: &Ty| matches!(it, Ty::Extends(it) if **it == world.object);
                    self.is_unchecked |=
                        !self.is_within && wanted.iter().any(|it| *it != Ty::Any && !is_any(it));
                    return sure(!self.is_strict && !self.is_within);
                }
                let with: Vec<Ty> = with.iter().map(|it| it.with_args(id, args)).collect();
                self.contained_args(&with, wanted)
            }
            Ty::Outside(name, wanted) => {
                let outside = &world.ancestry(id).outside;
                let named = |it: &&Ty| matches!(it, Ty::Outside(it, _) if it == name);
                if let Some(found) = outside.iter().find(named) {
                    let with = found.with_args(id, args);
                    self.contained_args(with.parts(), wanted)
                } else if outside.is_empty() {
                    Fit::No
                } else {
                    self.note_near(&Ty::Class(id, args.into()), b);
                    Fit::Maybe
                }
            }
            _ => Fit::No,
        }
    }

    /// Whether the arguments of one type are contained by those of another of the same class.
    fn contained_args(&mut self, own: &[Ty], wanted: &[Ty]) -> Fit {
        let around = std::mem::replace(&mut self.is_within, true);
        let pairs = own.iter().zip(wanted);
        let fit = pairs.map(|(a, b)| self.contained(a, b)).min();
        self.is_within = around;
        self.softened(fit.unwrap_or(Fit::Yes))
    }

    pub(super) fn softened(&self, fit: Fit) -> Fit {
        if self.is_poly && fit == Fit::No {
            Fit::Maybe
        } else {
            fit
        }
    }

    fn outside_sub(&mut self, a: &Ty, b: &Ty) -> Fit {
        match b {
            Ty::Outside(name, wanted) if matches!(a, Ty::Outside(it, _) if it == name) => {
                self.contained_args(a.parts(), wanted)
            }
            Ty::Outside(..) => {
                self.note_near(a, b);
                Fit::Maybe
            }
            // A library that the project uses was compiled without it: none of its classes extends one of the project.
            Ty::Class(id, _) if self.is_foreign(a) && self.world.is_project(*id) => Fit::No,
            _ => self.when_outside(b),
        }
    }

    fn is_foreign(&self, ty: &Ty) -> bool {
        matches!(ty, Ty::Outside(name, _) if self.world.paths.is_foreign(*name))
    }

    /// Whether a class that no source shows can be a subtype of `b`: never of a final class (JLS §8.1.1.2).
    fn when_outside(&self, b: &Ty) -> Fit {
        let Ty::Class(id, _) = b else {
            return Fit::Maybe;
        };
        let decl = self.world.decl(*id);
        let is_final = decl.mods.has(crate::java_unit::Mods::FINAL);
        if is_final || decl.kind == crate::java_unit::TypeKind::Record {
            Fit::No
        } else {
            Fit::Maybe
        }
    }

    /// Whether the type argument `a` is contained by `b` (JLS §4.5.1).
    fn contained(&mut self, a: &Ty, b: &Ty) -> Fit {
        match b {
            Ty::Any => Fit::Yes,
            Ty::Extends(upper) => match a {
                Ty::Any | Ty::Super(_) => {
                    let object = self.world.object.clone();
                    self.sub(&object, upper).max(Fit::Maybe)
                }
                _ => self.sub(a, upper),
            },
            Ty::Super(lower) => match a {
                Ty::Super(it) => self.sub(lower, it),
                Ty::Any | Ty::Extends(_) => Fit::Maybe,
                _ => self.sub(lower, a),
            },
            // Two parameter types are compared without capture (JLS §18.5.4), and a variable contains no wildcard (§18.2.3).
            Ty::Infer(_) if self.is_strict && is_wildcard(a) => Fit::No,
            // Only the type of an argument itself is captured (JLS §5.1.10, §6.5.6.1), and some were captured before.
            Ty::Infer(_) if self.depth > 1 && is_wildcard(a) => self.same(a, b).min(Fit::Maybe),
            _ => self.same(a, b),
        }
    }

    /// Whether two type arguments are the same type (JLS §4.3.4, §18.2.4).
    pub(super) fn same(&mut self, a: &Ty, b: &Ty) -> Fit {
        match (a, b) {
            (Ty::Infer(i), Ty::Infer(j)) if i == j => Fit::Yes,
            (Ty::Infer(i), it) | (it, Ty::Infer(i)) => self.bound_equal(*i, it),
            (Ty::Unknown | Ty::Near(_), _) | (_, Ty::Unknown | Ty::Near(_)) => Fit::Maybe,
            (Ty::Free, it) | (it, Ty::Free) => sure(!is_prim(it)),
            (Ty::Class(x, xs), Ty::Class(y, ys)) => {
                if !self.world.is_same(*x, *y) {
                    return Fit::No;
                }
                // `List` is not `List<String>` (JLS §4.3.4).
                if xs.is_empty() != ys.is_empty() {
                    return Fit::No;
                }
                self.same_args(xs, ys)
            }
            (Ty::Outside(x, xs), Ty::Outside(y, ys)) => {
                if x == y && xs.len() != ys.len() {
                    Fit::Maybe
                } else if x == y {
                    self.same_args(xs, ys)
                } else if [x, y].iter().any(|it| self.world.paths.is_guessed(**it)) {
                    Fit::Maybe
                } else {
                    Fit::No
                }
            }
            (Ty::Array(x), Ty::Array(y))
            | (Ty::Extends(x), Ty::Extends(y))
            | (Ty::Super(x), Ty::Super(y)) => self.same(x, y),
            // A capture is a type of its own, but its bounds may still be read.
            (Ty::Extends(x), y) | (y, Ty::Extends(x)) => self.same(x, y).min(Fit::Maybe),
            (Ty::Any | Ty::Super(_), it) | (it, Ty::Any | Ty::Super(_)) => {
                if a == b {
                    Fit::Yes
                } else {
                    sure(!is_prim(it)).min(Fit::Maybe)
                }
            }
            _ => sure(a == b),
        }
    }

    fn same_args(&mut self, own: &[Ty], others: &[Ty]) -> Fit {
        let pairs = own.iter().zip(others).map(|(a, b)| {
            let fit = self.same(a, b);
            // JLS §18.2.4: a wildcard equals no variable; here it may be read for its capture.
            let (one, other) = (is_wildcard(a), is_wildcard(b));
            fit.min(if one != other { Fit::Maybe } else { Fit::Yes })
        });
        pairs.min().unwrap_or(Fit::Yes)
    }
}

pub(super) fn sure(holds: bool) -> Fit {
    if holds {
        Fit::Yes
    } else {
        Fit::No
    }
}

pub(super) fn is_wildcard(ty: &Ty) -> bool {
    matches!(ty, Ty::Extends(_) | Ty::Super(_) | Ty::Any)
}

fn is_prim(ty: &Ty) -> bool {
    matches!(ty, Ty::Prim(_))
}
