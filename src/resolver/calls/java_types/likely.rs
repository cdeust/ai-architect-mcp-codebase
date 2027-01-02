//! The choice among methods when a type that no source shows leaves several. None of these rules proves anything: each
//! says which declaration a program most often means, and the answer is marked as likely.
use super::admission::Choice;
use super::members::Candidates;
use super::relate::{sure, Fit, Phase, Relation};
use super::select::{passes, Arg, Written};
use super::types::Ty;
use super::walk::{Mixed, Walk};

impl Walk<'_, '_> {
    /// The program compiles: a call with one candidate left means it, whatever this resolver could not read.
    pub(super) fn most_likely(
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
            let implied = |at| self.is_implied((all, args, written), (index, phase), (*rival, at));
            // What does not fit `Object[]` may be one of a variable number of `Object`.
            let is_varied = all.list[*rival].varargs && *at != Phase::Variable;
            (later || self.is_more_specific((all, args, phase), index, *rival) == Fit::Yes)
                && implied(*at)
                && (!is_varied || implied(Phase::Variable))
        });
        Some(Choice {
            index,
            phase,
            whole: !all.open,
            applies: sure,
            alone: sure,
        })
    }

    /// None of the methods takes these arguments, though the program compiles: a type was misread, and the number of the
    /// arguments still tells. A supertype that no source shows may declare another one.
    pub(super) fn misread(&self, all: &Candidates, args: &[Arg]) -> Option<Choice> {
        let phases = [Phase::Loose, Phase::Variable];
        let (index, phase) = phases.into_iter().filter(|_| !all.open).find_map(|phase| {
            let takes = |it: &super::members::Candidate| match phase {
                Phase::Variable => it.varargs && args.len() + 1 >= it.params.len(),
                _ => it.params.len() == args.len(),
            };
            let all_that = all.list.iter().enumerate().filter(|it| takes(it.1));
            let fits: Vec<usize> = all_that.map(|it| it.0).collect();
            Some((self.likeliest(all, &fits, (args, phase))?, phase))
        })?;
        Some(Choice {
            index,
            phase,
            whole: !all.open,
            applies: false,
            alone: false,
        })
    }

    /// Whether `it` is applicable whenever `rival` is: wherever an argument leaves a doubt, the parameter of `rival` is a
    /// subtype of its own, or each one is, whatever the arguments say of the type parameters: what those of `rival` stand
    /// for suits `it` then. The program compiles, so that one of the two is. A bound that names a variable is a question of
    /// its own, and a lambda in a conditional suits no supertype of its function that is none.
    fn is_implied(
        &self,
        (all, args, written): (&Candidates, &[Arg], &Written),
        (it, phase): (usize, Phase),
        (rival, at): (usize, Phase),
    ) -> bool {
        let may_be_a_lambda =
            |it: &Arg| matches!(it, Arg::Value(it) if it.mixed == Mixed::Yes && !it.is_read());
        // The capture of a wildcard is no function type, and nothing but `null` or itself is below it (JLS §5.1.10).
        let is_captured = |(i, arg): (usize, &Arg)| all.list[it].is_captured(i) && !arg.is_null();
        if args.iter().enumerate().any(is_captured) {
            return false;
        }
        let mut open = self.open(&all.list[it], written);
        if open.relation.is_tied() || args.iter().any(may_be_a_lambda) {
            return false;
        }
        let rival = self.closed_params(&all.list[rival]);
        let by_argument = args.iter().enumerate().all(|(i, arg)| {
            let param = open.param(i, phase);
            let before = open.relation.vars.clone();
            if self.arg_fits(&mut open.relation, arg, (&param, phase)) == Fit::Yes {
                return true;
            }
            // A bound that is there is not compared again: what refuted the argument would say nothing of the other type.
            open.relation.vars = before;
            let fit = passes(&mut open.relation, &rival.param(i, at), &param);
            self.arg_fits(&mut open.relation, arg, (&param, phase));
            fit == Fit::Yes
        });
        if by_argument && open.relation.is_settled() {
            return true;
        }
        let mut open = self.open(&all.list[it], written);
        let by_type = (0..args.len()).all(|i| {
            let param = open.param(i, phase);
            passes(&mut open.relation, &rival.param(i, at), &param) == Fit::Yes
        });
        by_type && open.relation.is_settled()
    }

    /// Among methods that nothing tells apart for certain, the one that most arguments are known to fit; of two, the one
    /// that does not call itself, as an overload that hands its arguments over does not.
    fn likeliest(
        &self,
        all: &Candidates,
        fits: &[usize],
        (args, phase): (&[Arg], Phase),
    ) -> Option<usize> {
        let beats = |a: usize, b: usize| {
            self.is_more_specific((all, args, phase), a, b) == Fit::Yes
                && self.is_more_specific((all, args, phase), b, a) != Fit::Yes
        };
        let is_beaten = |it: usize| fits.iter().any(|other| beats(*other, it));
        let best: Vec<usize> = fits.iter().copied().filter(|it| !is_beaten(*it)).collect();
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
            Ty::Outside(name, _) if self.world.paths.named(*name, is_of_a_throwable) => {
                i32::from(is_throwable(param))
            }
            Ty::Near(list) => {
                // `new T(one)` for `T(D... all)`.
                let param = match param {
                    Ty::Array(it) => it,
                    it => it,
                };
                let is_own = matches!(param, Ty::Class(id, _) if self.world.is_project(*id));
                let says =
                    |it: &Ty| is_named(self, it, param) || relation_to(self, it, param) == Fit::Yes;
                let is_attribute = |it: &Ty| matches!(it, Ty::Outside(name, _) if self.world.paths.is_guessed(*name));
                if list.iter().any(says) {
                    1
                } else if matches!(param, Ty::Outside(..)) && list.iter().any(is_attribute) {
                    // The name of an attribute says another type.
                    -1
                } else {
                    // A library names no class of the project, and the type of a caught exception is always read.
                    -i32::from(is_own || is_throwable(param))
                }
            }
            Ty::Outside(..) => i32::from(is_named(self, &value.ty, param)),
            _ => 0,
        }
    }

    /// Whether a lambda with a value suits this parameter, whatever the value is.
    pub(super) fn takes_a_lambda(&self, param: &Ty) -> Fit {
        let function = self.world.function(param);
        sure(function.is_some_and(|it| !it.result.is_void()))
    }
}

fn relation_to(walk: &Walk, a: &Ty, b: &Ty) -> Fit {
    if b.has_infer() {
        return Fit::Maybe;
    }
    Relation::new(walk.world).sub(a, b)
}

/// Whether the name of a type that no source shows ends with the words of the other one. The name of a class is a noun
/// phrase (JLS §6.1), which its last word governs: a `ThrowableProblem` is a `Problem`, `getAsString` gives a `String`,
/// and `getFieldErrors` gives each `FieldError`.
fn is_named(walk: &Walk, a: &Ty, b: &Ty) -> bool {
    let (Ty::Outside(a, _), Some(b)) = (a, name_of(walk, b)) else {
        return false;
    };
    let ends = |a: &str| {
        let before = a.strip_suffix(b.as_str());
        before.is_some_and(|it| it.is_empty() || b.starts_with(char::is_uppercase))
    };
    let named = |a: &str| ends(a) || a.strip_suffix('s').is_some_and(ends);
    walk.world.paths.named(*a, named)
}

fn is_of_a_throwable(name: &str) -> bool {
    name.ends_with("Exception") || name.ends_with("Error")
}

fn name_of(walk: &Walk, ty: &Ty) -> Option<String> {
    match ty {
        Ty::Outside(name, _) => Some(walk.world.paths.named(*name, str::to_owned)),
        Ty::Class(id, _) => Some(walk.world.decl(*id).name.to_string()),
        _ => None,
    }
}
