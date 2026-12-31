//! The choice of one method among those of a name (JLS §15.12.2).
use super::functions::Function;
use super::members::{Candidate, Candidates};
use super::relate::{sure, Fit, Phase, Relation, PHASES};
use super::types::{ClassId, Ty};
use super::walk::{Value, Walk};
use crate::java_unit::{Expr, ExprId, Gives, Lambda, Mods, Prim, TypeRef};

/// One argument, as the choice of a method reads it.
pub(super) enum Arg<'a> {
    Value(Value),
    Lambda {
        written: &'a Lambda,
        /// The value that its body gives, for a lambda whose parameters have their types written (JLS §15.12.2.2).
        gives: Option<Value>,
    },
    Ref(super::refs::RefShape),
}

/// A choice, and whether a compiler can make no other.
pub(super) struct Choice {
    pub(super) index: usize,
    pub(super) phase: Phase,
    pub(super) sure: bool,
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
    pub(super) params: Vec<Ty>,
    pub(super) result: Ty,
    pub(super) varargs: bool,
}

impl Opened<'_, '_> {
    /// The type of the parameter that takes the argument `index` in this phase.
    pub(super) fn param(&self, index: usize, phase: Phase) -> Ty {
        let last = self.params.len().saturating_sub(1);
        if phase == Phase::Variable && self.varargs && index >= last {
            return match self.params.get(last) {
                Some(Ty::Array(it)) => (**it).clone(),
                _ => Ty::Unknown,
            };
        }
        self.params.get(index).cloned().unwrap_or(Ty::Unknown)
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
        let mut bounds: Vec<Vec<Ty>> = Vec::new();
        for list in &it.bounds {
            bounds.push(list.iter().map(&through).collect());
        }
        if let Some(class) = written.diamond {
            for list in self.world.class_bounds(class) {
                bounds.push(list.iter().map(&through).collect());
            }
        }
        relation.add_vars(bounds);
        Opened {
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
                Arg::Lambda { written, gives }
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
        let found = self.chosen(all, args, (written, false))?;
        let is_doubted = |it: &Arg| matches!(it, Arg::Value(it) if !it.sure && it.ty.is_known());
        if found.sure || !args.iter().any(is_doubted) {
            return Some(found);
        }
        // Nothing is proved: the likely types decide.
        let likely = self.chosen(all, args, (written, true));
        Some(likely.map_or(found, |it| Choice { sure: false, ..it }))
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
                    return likely.map(|it| Choice { sure: false, ..it });
                }
                return self.best(all, &fits, (args, phase, &maybe));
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
    ) -> Option<Choice> {
        let at = (all, args, phase);
        let index = self.most_specific(all, fits, (args, phase))?;
        let beats =
            |other: usize| other == index || self.is_more_specific(at, index, other) == Fit::Yes;
        let alone =
            maybe.iter().all(|it| it.1 == phase && beats(it.0)) && fits.iter().all(|it| beats(*it));
        let sure = alone && (!all.open || is_exact(&all.list[index], args));
        Some(Choice { index, phase, sure })
    }

    /// The program compiles: a call with one candidate left means it, whatever this resolver could not read.
    fn most_likely(
        &self,
        all: &Candidates,
        maybe: &[(usize, Phase)],
        (args, written): (&[Arg], &Written),
    ) -> Option<Choice> {
        let phase = maybe.iter().map(|it| it.1).min()?;
        let first = maybe.iter().filter(|it| it.1 == phase);
        let first: Vec<usize> = first.map(|it| it.0).collect();
        let index = self.likeliest(all, &first, (args, phase))?;
        let mut rivals = maybe.iter().filter(|it| it.0 != index);
        let sure = rivals.all(|(rival, at)| {
            let later = *at > phase;
            (later || self.is_more_specific((all, args, phase), index, *rival) == Fit::Yes)
                && self.is_implied((all, args, written), (index, phase), (*rival, *at))
        });
        Some(Choice {
            index,
            phase,
            sure: sure && !all.open,
        })
    }

    /// Whether `it` is applicable whenever `rival` is: wherever an argument leaves a doubt, the parameter of `rival` is a
    /// subtype of its own. The program compiles, so that one of the two is.
    fn is_implied(
        &self,
        (all, args, written): (&Candidates, &[Arg], &Written),
        (it, phase): (usize, Phase),
        (rival, at): (usize, Phase),
    ) -> bool {
        let mut open = self.open(&all.list[it], written);
        let rival = self.closed_params(&all.list[rival]);
        args.iter().enumerate().all(|(i, arg)| {
            let param = open.param(i, phase);
            self.arg_fits(&mut open.relation, arg, (&param, phase)) == Fit::Yes
                || passes(&mut open.relation, &rival.param(i, at), &param) == Fit::Yes
        })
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
        if !takes {
            return Fit::No;
        }
        let mut open = self.open(it, written);
        let mut worst = Fit::Yes;
        for (i, arg) in args.iter().enumerate() {
            let param = open.param(i, phase);
            let fit = match arg {
                Arg::Value(value) if trusts => {
                    open.relation.is_poly = value.poly;
                    let fit = open.relation.converts(&value.ty, &param, phase);
                    open.relation.is_poly = false;
                    fit
                }
                _ => self.arg_fits(&mut open.relation, arg, (&param, phase)),
            };
            worst = worst.min(fit);
            if worst == Fit::No {
                break;
            }
        }
        worst
    }

    fn arg_fits(&self, relation: &mut Relation, arg: &Arg, (to, phase): (&Ty, Phase)) -> Fit {
        match arg {
            Arg::Value(value) => {
                relation.is_poly = value.poly;
                let fit = relation.converts(&value.ty, to, phase);
                relation.is_poly = false;
                if value.sure {
                    fit
                } else {
                    Fit::Maybe
                }
            }
            Arg::Lambda { written, gives } => match self.function_or(to) {
                Ok(function) => {
                    let shape = lambda_fits(written.gives, written.params.len(), &function);
                    let Some(value) = gives.as_ref().filter(|_| !function.result.is_void()) else {
                        return shape;
                    };
                    relation.is_poly = true;
                    let fit = relation.converts(&value.ty, &function.result, Phase::Loose);
                    relation.is_poly = false;
                    shape.min(if value.sure { fit } else { Fit::Maybe })
                }
                Err(fit) => fit,
            },
            Arg::Ref(shape) => match self.function_or(to) {
                Ok(function) => shape.fits(&function),
                Err(fit) => fit,
            },
        }
    }

    /// The function type of a parameter, or how well a lambda fits a parameter that has none.
    fn function_or(&self, to: &Ty) -> Result<Function, Fit> {
        if let Some(found) = self.world.function(to) {
            return Ok(found);
        }
        Err(match to {
            // JLS §15.12.2.1: a type parameter of the method accepts any lambda.
            Ty::Infer(_) => Fit::Yes,
            Ty::Class(id, _) => sure(!self.world.ancestry(*id).outside.is_empty()).min(Fit::Maybe),
            Ty::Prim(_) | Ty::Array(_) => Fit::No,
            _ => Fit::Maybe,
        })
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

    /// Among methods that nothing tells apart for certain, the one that most arguments are known to fit; of two, the one
    /// that does not call itself, as an overload that hands its arguments over does not.
    fn likeliest(
        &self,
        all: &Candidates,
        fits: &[usize],
        (args, phase): (&[Arg], Phase),
    ) -> Option<usize> {
        let best = self.not_beaten(all, fits, (args, phase));
        let list = if best.is_empty() { fits } else { &best };
        let written = Written::default();
        let rank = |index: &usize| {
            let it = &all.list[*index];
            let mut open = self.open(it, &written);
            let each = args.iter().enumerate().map(|(i, arg)| {
                let param = open.param(i, phase);
                self.likelihood(&mut open.relation, arg, (&param, phase))
            });
            let known: i32 = each.sum();
            let is_self = it.id.class == self.class && Some(it.id.index) == self.method;
            (known, !is_self)
        };
        // Of equals, the first.
        list.iter().rev().copied().max_by_key(rank)
    }

    /// 1 for an argument that the parameter is known to fit, or that its name says so; -1 for one that it seldom fits.
    fn likelihood(&self, relation: &mut Relation, arg: &Arg, (param, phase): (&Ty, Phase)) -> i32 {
        if self.arg_fits(relation, arg, (param, phase)) == Fit::Yes {
            return 1;
        }
        let Arg::Value(value) = arg else {
            return 0;
        };
        let throwable = self.world.named("java.lang.Throwable");
        let is_throwable =
            |ty: &Ty| matches!(ty, Ty::Class(..)) && relation_to(self, ty, &throwable) == Fit::Yes;
        match &value.ty {
            // By convention (JLS §6.1) the name of a `Throwable` ends so.
            Ty::Outside(name, _) if name.ends_with("Exception") || name.ends_with("Error") => {
                i32::from(is_throwable(param))
            }
            Ty::Near(list) => {
                let is_own = matches!(param, Ty::Class(id, _) if self.world.is_project(*id));
                if list
                    .iter()
                    .any(|it| relation_to(self, it, param) == Fit::Yes)
                {
                    1
                } else {
                    // A library names no class of the project, and the type of a caught exception is always read.
                    -i32::from(is_own || is_throwable(param))
                }
            }
            _ => 0,
        }
    }

    fn is_more_specific(
        &self,
        (all, args, phase): (&Candidates, &[Arg], Phase),
        a: usize,
        b: usize,
    ) -> Fit {
        let (a, b) = (&all.list[a], &all.list[b]);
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
            worst = worst.min(fit);
        }
        worst
    }

    /// The parameters of a candidate with its own type variables left as they are.
    fn closed_params(&self, it: &Candidate) -> Opened<'w, 'a> {
        Opened {
            relation: Relation::new(self.world),
            params: it.params.clone(),
            result: Ty::Unknown,
            varargs: it.varargs,
        }
    }

    fn param_beats(&self, relation: &mut Relation, arg: &Arg, (a, b): (&Ty, &Ty)) -> Fit {
        let by_type = passes(relation, a, b);
        if by_type == Fit::Yes || matches!(arg, Arg::Value(_)) {
            // JLS §15.12.2.5: a primitive argument prefers the primitive parameter through the phases alone.
            return by_type;
        }
        let (Some(a), Some(b)) = (self.world.function(a), self.world.function(b)) else {
            return by_type;
        };
        if a.params.len() != b.params.len() {
            return Fit::No;
        }
        let gives = match arg {
            Arg::Lambda { gives, written } => match gives {
                Some(value) => Some(value.ty.clone()),
                None if written.params.iter().all(|it| it.1 != TypeRef::Inferred) => None,
                None => return by_type,
            },
            Arg::Ref(shape) => match shape.exact_result() {
                Some(ty) => Some(ty),
                None => return by_type,
            },
            Arg::Value(_) => return by_type,
        };
        if b.result.is_void() {
            return Fit::Yes;
        }
        if a.result.is_void() {
            return Fit::No;
        }
        let is_prim = |it: &Ty| matches!(it, Ty::Prim(_));
        match (is_prim(&a.result), is_prim(&b.result)) {
            (true, false) => sure(gives.as_ref().is_some_and(is_prim)),
            (false, true) => sure(!gives.as_ref().is_some_and(is_prim)),
            _ => passes(relation, &a.result, &b.result),
        }
    }
}

fn relation_to(walk: &Walk, a: &Ty, b: &Ty) -> Fit {
    if b.has_infer() {
        return Fit::Maybe;
    }
    Relation::new(walk.world).sub(a, b)
}

/// `S <: T` for two parameter types (JLS §15.12.2.5).
fn passes(relation: &mut Relation, a: &Ty, b: &Ty) -> Fit {
    if a == b {
        return Fit::Yes;
    }
    relation.converts(a, b, Phase::Strict)
}

/// Whether the shape of a lambda suits a function type (JLS §15.12.2.1).
fn lambda_fits(gives: Gives, params: usize, function: &Function) -> Fit {
    let result = if function.result.is_void() {
        gives.nothing
    } else {
        gives.value
    };
    sure(function.params.len() == params && result)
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
