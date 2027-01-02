//! The choice of one method among those of a name (JLS §15.12.2).
use super::admission::Choice;
use super::fits::settled;
use super::fuel;
use super::members::{Candidate, Candidates};
use super::relate::{sure, Fit, Phase, Relation, PHASES};
use super::signatures::Declared;
use super::types::{ClassId, Ty};
use super::walk::{Mixed, Value, Walk};
use crate::java_unit::{Expr, ExprId, Lambda, Mods, Prim, TypeRef};
use std::sync::Arc;

/// One argument, as the choice of a method reads it.
pub(super) enum Arg<'a> {
    Value(Value),
    Lambda {
        written: &'a Lambda,
        /// The value that its body gives, for a lambda whose parameters have their types written (JLS §15.12.2.2).
        gives: Option<Value>,
        /// The types written for its parameters, when each has one.
        types: Option<Vec<Ty>>,
    },
    Ref(super::refs::RefShape),
}

impl Arg<'_> {
    /// Whether it suits a type that no other value is known to have. A lambda has none of its own.
    pub(super) fn is_null(&self) -> bool {
        !matches!(self, Arg::Value(it) if it.ty != Ty::Null)
    }
}

/// What a call writes beside its arguments.
#[derive(Default)]
pub(super) struct Written {
    pub(super) type_args: Vec<Ty>,
    /// The class of `new C<>(..)`, whose parameters are inferred as those of a method (JLS §15.9.3).
    pub(super) diamond: Option<ClassId>,
}

/// A candidate with its type parameters as the first inference variables of a relation.
pub(super) struct Opened<'w, 'a> {
    pub(super) relation: Relation<'w, 'a>,
    pub(super) params: Arc<[Ty]>,
    pub(super) result: Ty,
    pub(super) varargs: bool,
    /// Whether the type arguments that the call writes are as many as the parameters, and within their bounds
    /// (JLS §15.12.2.1, §15.12.2.2).
    pub(super) written: Fit,
}

impl Opened<'_, '_> {
    /// The type of the parameter that takes the argument `index` in this phase.
    pub(super) fn param(&self, index: usize, phase: Phase) -> Ty {
        let index = self.param_index(index, phase);
        let param = self.params.get(index).cloned().unwrap_or(Ty::Unknown);
        if !(self.takes_rest(phase) && index + 1 >= self.params.len()) {
            return param;
        }
        match param {
            Ty::Array(it) => (*it).clone(),
            _ => Ty::Unknown,
        }
    }

    /// Its place: the last one takes each argument past it.
    pub(super) fn param_index(&self, index: usize, phase: Phase) -> usize {
        if self.takes_rest(phase) {
            index.min(self.params.len().saturating_sub(1))
        } else {
            index
        }
    }

    fn takes_rest(&self, phase: Phase) -> bool {
        phase == Phase::Variable && self.varargs
    }
}

impl<'w, 'a> Walk<'w, 'a> {
    pub(super) fn open(&self, it: &Candidate, written: &Written) -> Opened<'w, 'a> {
        let own = it.bounds.len();
        let given = written.type_args.len() == own && own > 0;
        let through = |ty: &Ty| {
            ty.map(&|ty| match ty {
                Ty::Var(var) if var.class == it.id.class && var.method == Some(it.id.index) => {
                    Some(if given {
                        written.type_args[var.index as usize].clone()
                    } else {
                        Ty::Infer(u32::from(var.index))
                    })
                }
                Ty::Var(var) if Some(var.class) == written.diamond && var.method.is_none() => {
                    Some(Ty::Infer(own as u32 + u32::from(var.index)))
                }
                _ => None,
            })
        };
        let mut relation = Relation::new(self.world);
        relation.is_shared = self.is_shared;
        if own == 0 && written.diamond.is_none() {
            return Opened {
                written: Fit::Yes,
                relation,
                params: it.params.clone(),
                result: it.result.clone(),
                varargs: it.varargs,
            };
        }
        let of_class = written.diamond.map(|it| self.world.class_bounds(it));
        // Each call has inference variables of its own, in types of their own.
        let declared = || it.bounds.iter().chain(of_class.into_iter().flatten());
        fuel::spend(it.params.len() + declared().map(Declared::to_map).sum::<usize>());
        let bounds: Vec<Declared> = declared().map(|it| it.map(&through)).collect();
        let mut fits = sure(given || own == 0 || written.type_args.is_empty());
        for (arg, list) in written.type_args.iter().zip(&bounds).filter(|_| given) {
            for bound in list.iter() {
                fits = fits.min(relation.sub(arg, bound));
            }
        }
        relation.add_vars(bounds);
        Opened {
            written: fits,
            relation,
            params: it.params.iter().map(&through).collect(),
            result: through(&it.result),
            varargs: it.varargs,
        }
    }

    /// Reads the arguments for the choice alone.
    pub(super) fn args(&mut self, args: &[ExprId]) -> Vec<Arg<'a>> {
        self.quiet += 1;
        let found = args.iter().map(|it| self.arg(*it)).collect();
        self.quiet -= 1;
        found
    }

    fn arg(&mut self, id: ExprId) -> Arg<'a> {
        match self.unit.expr(id) {
            Expr::Lambda(written) => {
                let explicit = written.params.iter().all(|it| it.1 != TypeRef::Inferred);
                let gives = (explicit && written.gives.value)
                    .then(|| self.lambda(written, None))
                    .flatten();
                let types = explicit.then(|| {
                    let types = written.params.iter();
                    let types = types.map(|it| self.world.resolve(&it.1, &self.at()));
                    types.collect()
                });
                Arg::Lambda {
                    written,
                    gives,
                    types,
                }
            }
            Expr::MethodRef(it) => Arg::Ref(self.ref_shape(it)),
            _ => Arg::Value(self.eval(id, None)),
        }
    }

    /// The method that the call means, none when the arguments fit none of them.
    pub(super) fn choose(
        &self,
        all: &Candidates,
        args: &[Arg],
        written: &Written,
    ) -> Option<Choice> {
        if fuel::is_out() {
            return None;
        }
        let Some(found) = self.chosen(all, args, (written, false)) else {
            return self.misread(all, args);
        };
        if found.is_sure() {
            return Some(found);
        }
        // Nothing is proved: the likely types decide.
        let likely = self.chosen(all, args, (written, true));
        Some(likely.unwrap_or(found).likely())
    }

    fn chosen(
        &self,
        all: &Candidates,
        args: &[Arg],
        (written, trusts): (&Written, bool),
    ) -> Option<Choice> {
        let mut maybe: Vec<(usize, Phase)> = Vec::new();
        for phase in PHASES {
            let mut fits = Vec::new();
            for (index, it) in all.list.iter().enumerate() {
                match self.fits(it, args, (phase, written, trusts)) {
                    Fit::Yes => fits.push(index),
                    Fit::Maybe if !maybe.iter().any(|it| it.0 == index) => {
                        maybe.push((index, phase));
                    }
                    _ => {}
                }
            }
            if !fits.is_empty() {
                let earlier = maybe.iter().any(|it| it.1 < Phase::Variable);
                if phase == Phase::Variable && earlier {
                    // A fixed number of parameters that is that of the arguments is seldom a coincidence.
                    let likely = self.most_likely(all, &maybe, (args, written));
                    return likely.map(Choice::likely);
                }
                return self.best(all, &fits, (args, phase, &maybe), written);
            }
        }
        self.most_likely(all, &maybe, (args, written))
    }

    /// The best of the methods that apply in this phase; certain when none of those that may apply could win.
    fn best(
        &self,
        all: &Candidates,
        fits: &[usize],
        (args, phase, maybe): (&[Arg], Phase, &[(usize, Phase)]),
        written: &Written,
    ) -> Option<Choice> {
        let at = (all, args, phase);
        let index = self.most_specific(all, fits, (args, phase))?;
        let beats =
            |other: usize| other == index || self.is_more_specific(at, index, other) == Fit::Yes;
        // Two that are both more specific than the other make no program, unless they are one method declared twice: then
        // what is read here of one of them is not all.
        let is_even = |other: usize| {
            other != index
                && self.is_more_specific(at, other, index) == Fit::Yes
                && !self.is_declared_twice(&all.list[index], &all.list[other])
        };
        let alone = maybe.iter().all(|it| it.1 == phase && beats(it.0))
            && fits.iter().all(|it| beats(*it) && !is_even(*it));
        // A release that lacks this one takes an older one that the arguments fit, in whatever phase.
        let late = all.list[index].late;
        let is_older = |it: &&Candidate| it.late < late;
        let mut older = all.list.iter().filter(is_older);
        let takes =
            |it: &Candidate| PHASES.map(|phase| self.fits(it, args, (phase, written, false)));
        let alone = alone && !older.any(|it| takes(it).iter().any(|it| *it != Fit::No));
        Some(Choice {
            index,
            phase,
            whole: !all.open || is_exact(&all.list[index], args),
            applies: true,
            alone,
        })
    }

    fn is_declared_twice(&self, a: &Candidate, b: &Candidate) -> bool {
        let mut pairs = a.params.iter().zip(b.params.iter());
        a.params.len() == b.params.len() && pairs.all(|(a, b)| self.world.erases_to(a, b))
    }

    fn fits(
        &self,
        it: &Candidate,
        args: &[Arg],
        (phase, written, trusts): (Phase, &Written, bool),
    ) -> Fit {
        let count = it.params.len();
        let takes = if phase == Phase::Variable {
            it.varargs && args.len() + 1 >= count
        } else {
            args.len() == count
        };
        if !takes || !fuel::spend(1 + count) {
            return Fit::No;
        }
        let mut open = self.open(it, written);
        let mut worst = open.written;
        for (i, arg) in args.iter().enumerate() {
            let param = open.param(i, phase);
            let fit = match arg {
                // An expression has more often a value than none.
                Arg::Lambda {
                    gives: Some(it), ..
                } if trusts && !it.ty.is_known() => self
                    .arg_fits(&mut open.relation, arg, (&param, phase))
                    .max(self.takes_a_lambda(&param)),
                Arg::Value(value) if trusts => {
                    open.relation.is_poly = value.poly;
                    let fit = open.relation.converts(&value.ty, &param, phase);
                    open.relation.is_poly = false;
                    fit
                }
                _ => self.arg_fits(&mut open.relation, arg, (&param, phase)),
            };
            worst = worst.min(fit);
            if !trusts && it.is_captured(i) && !arg.is_null() {
                worst = worst.min(Fit::Maybe);
            }
            if worst == Fit::No {
                break;
            }
        }
        if trusts {
            worst
        } else {
            settled(&open.relation, worst)
        }
    }

    /// The candidate more specific than every other (JLS §15.12.2.5).
    fn most_specific(
        &self,
        all: &Candidates,
        fits: &[usize],
        (args, phase): (&[Arg], Phase),
    ) -> Option<usize> {
        let best = self.not_beaten(all, fits, (args, phase));
        // Of several with one signature, a compiler prefers one that is not abstract.
        let is_abstract = |it: &usize| {
            let method = self.world.method(all.list[*it].id);
            method.mods.has(Mods::ABSTRACT)
        };
        let concrete = best.iter().copied().find(|it| !is_abstract(it));
        concrete
            .or_else(|| best.first().copied())
            .or_else(|| fits.first().copied())
    }

    fn not_beaten(
        &self,
        all: &Candidates,
        fits: &[usize],
        (args, phase): (&[Arg], Phase),
    ) -> Vec<usize> {
        let at = (all, args, phase);
        let best = fits.iter().copied().filter(|index| {
            let mut others = fits.iter().filter(|it| *it != index);
            others.all(|it| self.is_more_specific(at, *index, *it) != Fit::No)
        });
        best.collect()
    }

    pub(super) fn is_more_specific(
        &self,
        (all, args, phase): (&Candidates, &[Arg], Phase),
        a: usize,
        b: usize,
    ) -> Fit {
        let (a, b) = (&all.list[a], &all.list[b]);
        if !fuel::spend(1 + args.len()) {
            return Fit::No;
        }
        let written = Written::default();
        let mut other = self.open(b, &written);
        let own = self.closed_params(a);
        let mut worst = Fit::Yes;
        let count = if phase == Phase::Variable {
            args.len().max(a.params.len()).max(b.params.len())
        } else {
            args.len()
        };
        for i in 0..count {
            let from = own.param(i, phase);
            let to = other.param(i, phase);
            let fit = match args.get(i) {
                Some(arg) => self.param_beats(&mut other.relation, arg, (&from, &to)),
                None => passes(&mut other.relation, &from, &to),
            };
            // The wildcard may be a capture, which a variable can be.
            let is_open = a.is_captured(i) || b.is_captured(i);
            worst = worst.min(if is_open { fit.max(Fit::Maybe) } else { fit });
        }
        settled(&other.relation, worst)
    }

    /// The parameters of a candidate with its own type variables left as they are.
    pub(super) fn closed_params(&self, it: &Candidate) -> Opened<'w, 'a> {
        Opened {
            relation: Relation::new(self.world),
            params: it.params.clone(),
            result: Ty::Unknown,
            varargs: it.varargs,
            written: Fit::Yes,
        }
    }

    fn param_beats(&self, relation: &mut Relation, arg: &Arg, (a, b): (&Ty, &Ty)) -> Fit {
        let by_type = passes(relation, a, b);
        if by_type == Fit::Yes || matches!(arg, Arg::Value(_)) {
            // JLS §15.12.2.5: a primitive argument prefers the primitive parameter through the phases alone.
            return by_type;
        }
        let (Some(from), Some(to)) = (self.world.function(a), self.world.function(b)) else {
            return by_type;
        };
        if from.params.len() != to.params.len() {
            return Fit::No;
        }
        // A subtype is the more specific of the two, whatever its function gives.
        if matches!((a, b), (Ty::Class(a, _), Ty::Class(b, _)) if a != b && self.world.ancestor(*b, *a).is_some())
        {
            return by_type;
        }
        let gives = match arg {
            Arg::Lambda { gives, types, .. } => match (gives, types) {
                (Some(value), _) => Some((value.ty.clone(), value.mixed == Mixed::No)),
                (None, Some(_)) => None,
                (None, None) => return by_type,
            },
            Arg::Ref(shape) => match shape.exact_result() {
                Some(ty) => Some((ty, true)),
                None => return by_type,
            },
            Arg::Value(_) => return by_type,
        };
        let pairs = from.params.iter().zip(&to.params);
        let same = pairs.map(|(a, b)| relation.same(a, b)).min();
        let same = same.unwrap_or(Fit::Yes);
        if same == Fit::No {
            return by_type;
        }
        same.min(result_beats(
            relation,
            gives.as_ref(),
            (&from.result, &to.result),
        ))
    }
}

/// The last condition of JLS §15.12.2.5: of two functions with the same parameters, the one whose result is the better
/// for what the lambda or the method gives.
fn result_beats(relation: &mut Relation, gives: Option<&(Ty, bool)>, (a, b): (&Ty, &Ty)) -> Fit {
    if b.is_void() {
        return Fit::Yes;
    }
    if a.is_void() {
        return Fit::No;
    }
    let is_prim = |it: &Ty| matches!(it, Ty::Prim(_));
    // `javac` counts no `switch` as a number here, and a conditional only where no parentheses stand around it.
    let gives_prim = match gives {
        Some((ty, true)) => sure(is_prim(ty)),
        Some((ty, false)) if is_prim(ty) => Fit::Maybe,
        _ => Fit::No,
    };
    match (is_prim(a), is_prim(b)) {
        (true, false) => gives_prim,
        (false, true) => sure(gives_prim == Fit::No),
        _ => passes(relation, a, b),
    }
}

/// `S <: T` for two parameter types (JLS §15.12.2.5).
pub(super) fn passes(relation: &mut Relation, a: &Ty, b: &Ty) -> Fit {
    if a == b {
        return Fit::Yes;
    }
    relation.is_strict = true;
    let fit = relation.converts(a, b, Phase::Strict);
    relation.is_strict = false;
    fit
}

/// Whether no method can be more specific than `it` for these arguments: each has exactly the type of its parameter.
fn is_exact(it: &Candidate, args: &[Arg]) -> bool {
    if it.varargs || !it.bounds.is_empty() {
        return false;
    }
    let pairs = it.params.iter().zip(args);
    let mut pairs = pairs.map(|(param, arg)| match arg {
        Arg::Value(value) => {
            let simple = matches!(param, Ty::Prim(it) if *it != Prim::Void)
                || matches!(param, Ty::Class(_, args) if args.is_empty());
            simple && value.sure && value.ty == *param
        }
        _ => false,
    });
    pairs.all(|it| it)
}
