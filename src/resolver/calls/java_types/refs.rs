//! Method references (JLS §15.13).
use super::access::Through;
use super::admission::{of_default_constructor, of_outside, Choice};
use super::exprs::Head;
use super::functions::Function;
use super::members::{Asked, Candidates};
use super::relate::{sure, Fit, Phase, Relation};
use super::select::{Arg, Written};
use super::types::{ClassId, Ty};
use super::walk::{Mixed, Target, Value, Walk};
use crate::decisions::java_binding::Binding;
use crate::java_unit::{Expr, MethodRef, Mods, RefTarget, CONSTRUCTOR};

/// The methods that a reference may mean, for the choice of the method that takes it.
pub(super) struct RefShape {
    /// How many arguments each one takes, a receiver included, and whether it takes more.
    arities: Vec<(usize, bool)>,
    exact: Option<Exact>,
    /// Nothing is known of the methods.
    open: bool,
}

/// The one method of an exact reference (JLS §15.13.1).
struct Exact {
    /// The type of a receiver that the function gives.
    receiver: Option<Ty>,
    params: Vec<Ty>,
    result: Ty,
    /// The type before `::` is the one that a compiler finds.
    sure: bool,
}

impl Exact {
    /// JLS §18.2.1: each parameter of the function goes to the one of the method, and the result of the method to that of
    /// the function.
    fn fits(&self, relation: &mut Relation, function: &Function) -> Fit {
        let mut params = function.params.iter();
        let mut worst = match &self.receiver {
            Some(receiver) => match params.next() {
                Some(it) => relation.converts(it, receiver, Phase::Strict),
                None => Fit::No,
            },
            None => Fit::Yes,
        };
        for (from, to) in params.zip(&self.params) {
            worst = worst.min(relation.converts(from, to, Phase::Loose));
        }
        if !function.result.is_void() {
            worst = worst.min(relation.converts(&self.result, &function.result, Phase::Loose));
        }
        if self.sure {
            worst
        } else {
            Fit::Maybe
        }
    }
}

impl RefShape {
    pub(super) fn fits(&self, relation: &mut Relation, function: &Function) -> Fit {
        if self.open {
            return Fit::Maybe;
        }
        let count = function.params.len();
        let mut arities = self.arities.iter();
        let takes = arities.any(|(n, more)| *n == count || *more && count + 1 >= *n);
        match &self.exact {
            Some(it) if takes => it.fits(relation, function),
            _ => sure(takes),
        }
    }

    pub(super) fn exact_result(&self) -> Option<Ty> {
        self.exact.as_ref().map(|it| it.result.clone())
    }
}

/// The receiver of a reference and the methods of its name there.
struct Selected {
    on: Value,
    /// `Type::name`: an instance method takes its receiver as the first argument.
    of_type: bool,
    /// `C::new` of a generic class without its arguments: they are inferred, as those of `new C<>()` (JLS §15.13.1).
    diamond: Option<ClassId>,
    /// `A::<String>m`: no argument of the function changes them.
    type_args: Vec<Ty>,
    all: Candidates,
}

impl<'a> Walk<'_, 'a> {
    fn selected(&mut self, it: &'a MethodRef, first: Option<&Ty>) -> Selected {
        let (mut on, of_type) = match &it.on {
            RefTarget::Type(ty) => (Value::of(self.world.resolve(ty, &self.at())), true),
            RefTarget::Expr(id) => match self.head(*id) {
                Head::Value(value) => (value, false),
                Head::Type(ty) => (Value::of(ty), true),
                Head::Package(name) => (Value::of(Ty::outside(name)), true),
            },
        };
        let is_settled = self.is_settled(&on.ty);
        on = self.standalone(on).doubted(is_settled);
        let is_new = it.name.as_ref() == CONSTRUCTOR;
        let diamond = match &on.ty {
            Ty::Class(id, args) if is_new && self.world.is_raw(*id, args) => Some(*id),
            _ => None,
        };
        // JLS §15.13.1: a raw type takes the arguments of the first parameter.
        if let (true, Ty::Class(id, args), Some(first)) = (of_type && !is_new, &on.ty, first) {
            if args.is_empty() && !self.world.decl(*id).params.is_empty() {
                if let Some(args) = self.world.as_super(first, *id) {
                    on.ty = Ty::Class(*id, args.into());
                }
            }
        }
        let is_super =
            matches!(&it.on, RefTarget::Expr(id) if matches!(self.unit.expr(*id), Expr::Super(_)));
        let through = if is_super {
            Through::Itself
        } else {
            Through::Value
        };
        let asked = Asked {
            name: &it.name,
            from: self.class,
            through,
        };
        let all = match diamond {
            Some(id) => self.world.methods(&self.world.this_type(id), asked),
            None => self.world.methods(&on.ty, asked),
        };
        let written = it.type_args.iter();
        let type_args = written.map(|it| self.world.resolve(it, &self.at()));
        Selected {
            on,
            of_type,
            diamond,
            type_args: type_args.collect(),
            all,
        }
    }

    pub(super) fn ref_shape(&mut self, it: &'a MethodRef) -> RefShape {
        let found = self.selected(it, None);
        if let (true, Ty::Array(_)) = (it.name.as_ref() == CONSTRUCTOR, &found.on.ty) {
            return RefShape {
                arities: vec![(1, false)],
                exact: Some(Exact {
                    receiver: None,
                    params: vec![Ty::INT],
                    result: found.on.ty,
                    sure: found.on.sure,
                }),
                open: false,
            };
        }
        let is_new = it.name.as_ref() == CONSTRUCTOR;
        let mut arities = Vec::new();
        for one in &found.all.list {
            let is_static = self.world.method(one.id).mods.has(Mods::STATIC);
            let takes_receiver = found.of_type && !is_static && !is_new;
            let count = one.params.len() + usize::from(takes_receiver);
            arities.push((count, one.varargs));
        }
        if is_new && arities.is_empty() {
            arities.push((0, false));
        }
        let exact = self.exact(&found, is_new);
        RefShape {
            arities,
            exact,
            open: found.all.open,
        }
    }

    /// The method of an exact reference. One of a raw type is not exact, and neither is one of a generic method or of one
    /// with a variable arity.
    fn exact(&self, found: &Selected, is_new: bool) -> Option<Exact> {
        let [one] = found.all.list.as_slice() else {
            return None;
        };
        let is_raw = matches!(&found.on.ty, Ty::Class(id, args)
            if args.is_empty() && !self.world.decl(*id).params.is_empty());
        if one.varargs || !one.bounds.is_empty() || found.of_type && is_raw {
            return None;
        }
        let is_static = self.world.method(one.id).mods.has(Mods::STATIC);
        let takes_receiver = found.of_type && !is_static && !is_new;
        Some(Exact {
            receiver: takes_receiver.then(|| found.on.ty.clone()),
            params: one.params.to_vec(),
            result: if is_new {
                found.on.ty.clone()
            } else {
                one.result.clone()
            },
            sure: found.on.sure && !one.may_be_hidden,
        })
    }

    /// Binds a reference under its function type, and gives the result of the method.
    pub(super) fn method_ref(&mut self, it: &'a MethodRef, function: Option<&Function>) -> Value {
        let first = function.and_then(|it| it.params.first());
        let found = self.selected(it, first);
        let is_new = it.name.as_ref() == CONSTRUCTOR;
        if is_new && !matches!(found.on.ty, Ty::Class(..)) {
            let (target, proved) = self.outside(&found.on.ty);
            self.bind(it.site, target, of_outside(true, proved));
            return found.on;
        }
        if let (true, true, Ty::Class(id, _)) = (is_new, found.all.list.is_empty(), &found.on.ty) {
            let facts = of_default_constructor(!found.all.open);
            self.bind(it.site, self.class_target(*id), facts);
            return found.on;
        }
        let Some((choice, skipped)) = self.choose_ref(&found, function, is_new) else {
            let (target, proved) = if found.all.list.is_empty() {
                self.outside(&found.on.ty)
            } else {
                (Target::Unknown, false)
            };
            self.bind(it.site, target, of_outside(true, proved));
            return Value::unknown();
        };
        let one = &found.all.list[choice.index];
        let away = self.is_away(&found.all, self.unread(&found.on.ty).as_ref());
        let facts = choice.of(one, found.on.sure);
        let sure = facts.is_certain();
        let elsewhere = away;
        self.bind(it.site, self.target(one.id), Binding { elsewhere, ..facts });
        if is_new {
            return self.new_type(&found);
        }
        let params = function.map_or(&[][..], |it| &it.params);
        let given = params.get(skipped..).unwrap_or_default();
        let written = Written {
            type_args: found.type_args.clone(),
            diamond: None,
        };
        let mut open = self.open(one, &written);
        for (i, ty) in given.iter().enumerate() {
            let param = open.param(i, choice.phase);
            open.relation.converts(ty, &param, Phase::Loose);
        }
        let ty = if open.relation.is_unchecked {
            self.unchecked(&open, one)
        } else {
            open.relation.concluded(&open.result)
        };
        let ty = self.world.opened(ty);
        Value {
            ty: self.localized(ty),
            sure,
            poly: false,
            mixed: Mixed::No,
            hides: false,
            tied: false,
        }
    }

    /// What an exact reference says of the parameters of a function whose types are still open (JLS §18.2.1).
    pub(super) fn exact_params(&mut self, it: &'a MethodRef) -> Option<Vec<Ty>> {
        let found = self.selected(it, None);
        let [one] = found.all.list.as_slice() else {
            return None;
        };
        if one.varargs || !one.bounds.is_empty() || found.all.open || found.diamond.is_some() {
            return None;
        }
        let is_static = self.world.method(one.id).mods.has(Mods::STATIC);
        let is_new = it.name.as_ref() == CONSTRUCTOR;
        let receiver = (found.of_type && !is_static && !is_new).then_some(found.on.ty);
        Some(
            receiver
                .into_iter()
                .chain(one.params.iter().cloned())
                .collect(),
        )
    }

    /// `ArrayList::new`: its missing type arguments are inferred from the target.
    fn new_type(&self, found: &Selected) -> Value {
        match &found.on.ty {
            Ty::Class(id, args) if args.is_empty() => {
                let count = self.world.decl(*id).params.len();
                let args = vec![Ty::Free; count];
                Value::of(Ty::Class(*id, args.into()))
            }
            _ => found.on.clone(),
        }
    }

    /// The two searches of JLS §15.13.1; and how many parameters of the function are no arguments.
    fn choose_ref(
        &self,
        found: &Selected,
        function: Option<&Function>,
        is_new: bool,
    ) -> Option<(Choice, usize)> {
        let all = &found.all;
        let mut only = None;
        if let [one] = all.list.as_slice() {
            // JLS §15.13.1: no function type changes what an exact reference means. Read in part, it is still the one.
            let mods = self.world.method(one.id).mods;
            let takes_receiver = found.of_type && !is_new && !mods.has(Mods::STATIC);
            only = Some((the_only_one(!all.open), usize::from(takes_receiver)));
            if function.is_none() || !all.open {
                return only;
            }
        }
        let function = function?;
        // What nothing fixes is what the bounds of its type parameter say (JLS §18.4), which is not read here.
        let is_sure = |it: &Ty| function.sure && !it.any(&|it| *it == Ty::Free);
        let given = |it: &Ty| Arg::Value(Value::of(it.clone()).doubted(is_sure(it)));
        let values =
            |from: usize| -> Vec<Arg> { function.params.iter().skip(from).map(given).collect() };
        let is_static = |it: &Choice| {
            let method = self.world.method(all.list[it.index].id);
            is_new || method.mods.has(Mods::STATIC)
        };
        let written = Written {
            diamond: found.diamond,
            type_args: found.type_args.clone(),
        };
        // A function without parameters leaves no doubt on a value, and it is one of a guess all the same.
        let asked = |from: usize| {
            let found = self.choose(all, &values(from), &written)?;
            Some(if function.sure { found } else { found.likely() })
        };
        let whole = asked(0);
        if !found.of_type || is_new {
            return whole.map_or(only, |it| Some((it, 0)));
        }
        let whole = whole.filter(is_static);
        let rest = function.params.first().and_then(|_| asked(1));
        let rest = rest.filter(|it| !is_static(it));
        match (whole, rest) {
            (Some(it), None) => Some((it, 0)),
            (None, Some(it)) => Some((it, 1)),
            // A compiler refuses a reference that both searches answer: one of the two was not read in full.
            (Some(it), Some(_)) => Some((it.likely(), 0)),
            (None, None) => only,
        }
    }
}

/// The choice of the one method that there is; `whole` when no other can exist.
fn the_only_one(whole: bool) -> Choice {
    Choice {
        index: 0,
        phase: Phase::Strict,
        whole,
        applies: true,
        alone: true,
    }
}
