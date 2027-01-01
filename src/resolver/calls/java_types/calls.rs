//! Method invocations (JLS §15.12).
use super::admission::{of_outside, Choice};
use super::exprs::Head;
use super::functions::Function;
use super::members::{Asked, Candidates};
use super::relate::{Fit, Phase};
use super::select::{Opened, Written};
use super::types::{MethodId, Ty};
use super::walk::{Slot, Target, Value, Walk};
use crate::decisions::java_binding::Binding;
use crate::java_unit::{Call, Expr, ExprId, Mods, CONSTRUCTOR};

/// Where a call looks for its method.
pub(super) struct Receiver {
    pub(super) all: Candidates,
    pub(super) sure: bool,
    /// The type of what stands before the dot, or that of the class around the call.
    pub(super) on: Ty,
    /// Nothing stands before the name.
    /// A type stands before the name, not a value.
    pub(super) is_type: bool,
    /// The type without source where the method is, if it is in none that a source shows.
    pub(super) outside: Option<Ty>,
}

/// What a call takes, and the place that takes its value.
pub(super) struct Passed<'c> {
    pub(super) args: &'c [ExprId],
    pub(super) written: Written,
    pub(super) want: Option<&'c Ty>,
}

impl<'w, 'a> Walk<'w, 'a> {
    /// `is_used`: something reads the value of the call.
    pub(super) fn call(&mut self, call: &'a Call, want: Option<&Ty>, is_used: bool) -> Value {
        let mut receiver = self.receiver(call);
        // JLS §15.12.3: a method without result cannot be an operand, and the program compiles.
        let list = &mut receiver.all.list;
        if is_used && list.iter().any(|it| !it.result.is_void()) {
            list.retain(|it| !it.result.is_void());
        }
        let type_args = call.type_args.iter();
        let type_args = type_args.map(|it| self.world.resolve(it, &self.at()));
        let passed = Passed {
            args: &call.args,
            written: Written {
                type_args: type_args.collect(),
                diamond: None,
            },
            want,
        };
        if receiver.all.list.is_empty() {
            if let (true, Ty::Class(id, _)) = (*call.name == *CONSTRUCTOR, &receiver.on) {
                return self.default_constructor(call, *id, receiver.all.open);
            }
            match self.likely_receiver(&receiver.on, call) {
                Some(likely) => receiver = likely,
                None => return self.unread_call(call, &receiver, &passed.written),
            }
        }
        self.invoke(call.site, &receiver, &passed)
    }

    /// JLS §15.12.1: the type to search.
    fn receiver(&mut self, call: &'a Call) -> Receiver {
        let Some(on) = call.on else {
            return self.enclosing(&call.name);
        };
        if call.name.as_ref() == CONSTRUCTOR {
            return self.explicit_constructor(on);
        }
        let mut is_type = false;
        let mut asked = Asked::of_value(&call.name, self.class);
        let value = match self.unit.expr(on) {
            Expr::Super(of) => {
                asked = Asked::of_itself(&call.name, self.class);
                Value::of(self.super_type(of.as_ref()))
            }
            _ => match self.head(on) {
                Head::Value(value) => value,
                Head::Type(ty) => {
                    is_type = true;
                    Value::of(ty)
                }
                Head::Package(name) => Value::of(Ty::outside(&name)),
            },
        };
        let is_settled = self.is_settled(&value.ty);
        let value = self.standalone(value).doubted(is_settled);
        let mut all = self.world.methods(&value.ty, asked);
        all.open &= value.ty.is_known();
        Receiver {
            outside: self.unread(&value.ty),
            sure: value.sure,
            is_type,
            on: value.ty,
            all,
        }
    }

    /// The type without source that `ty` is or inherits from.
    pub(super) fn unread(&self, ty: &Ty) -> Option<Ty> {
        match ty {
            Ty::Class(id, _) => {
                let outside = &self.world.ancestry(*id).outside;
                let open = outside.iter().find(|it| !self.outside(it).1);
                open.or_else(|| outside.first()).cloned()
            }
            Ty::Outside(..) => Some(ty.clone()),
            Ty::All(list) => list.iter().find_map(|it| self.unread(it)),
            _ => None,
        }
    }

    /// A call without receiver: the innermost class that has a member of the name, then the static imports (JLS §6.5.7.1).
    fn enclosing(&self, name: &str) -> Receiver {
        let (mut sure, mut unread) = (true, Vec::new());
        for slot in self.env.iter().rev() {
            let Slot::Class(id) = slot else {
                continue;
            };
            let asked = Asked::of_itself(name, self.class);
            let on = self.world.this_type(*id);
            let all = self.world.methods(&on, asked);
            sure &= self.is_settled(&on);
            if !all.list.is_empty() {
                // In an older release the class may have none of the name, and one around it does.
                sure &= all.list.iter().any(|it| it.late == 0);
                return Receiver {
                    outside: self.unread(&on),
                    all,
                    sure,
                    is_type: false,
                    on,
                };
            }
            sure &= !all.open;
            unread.extend(self.unread(&on));
        }
        let mut found = self.imported(name);
        if !found.all.list.is_empty() {
            found.sure &= sure;
            return found;
        }
        // It is in one of those that no source shows: proved outside when each of them is.
        unread.extend(found.outside.take());
        let open = unread.iter().position(|it| !self.outside(it).1);
        found.outside = (!unread.is_empty()).then(|| unread.swap_remove(open.unwrap_or(0)));
        found
    }

    fn imported(&self, name: &str) -> Receiver {
        let mut found = Receiver {
            all: Candidates::default(),
            sure: true,
            on: self.world.this_type(self.class),
            is_type: false,
            outside: None,
        };
        let statics = self.unit.imports.iter().filter(|it| it.is_static);
        // A single import hides those on demand (JLS §6.4.1), and one that no source shows may do so.
        for on_demand in [false, true] {
            found.sure = found.outside.is_none();
            for it in statics.clone().filter(|it| it.on_demand == on_demand) {
                let class = if on_demand {
                    it.path.as_ref()
                } else {
                    match it.path.rsplit_once('.') {
                        Some((class, member)) if member == name => class,
                        _ => continue,
                    }
                };
                let Some(id) = self.world.find_path(class, self.file) else {
                    found.outside = Some(Ty::outside(class));
                    continue;
                };
                let asked = Asked::of_itself(name, self.class);
                let more = self.world.methods(&Ty::plain(id), asked);
                found.sure &= self.is_settled(&Ty::plain(id));
                found.all.open |= more.open;
                let is_static = |it: &super::members::Candidate| {
                    self.world.method(it.id).mods.has(Mods::STATIC)
                };
                found
                    .all
                    .list
                    .extend(more.list.into_iter().filter(is_static));
            }
            if !found.all.list.is_empty() {
                // Overloads of one name can come from several imports: one that no source shows may add some.
                found.all.open |= found.outside.is_some();
                break;
            }
        }
        found
    }

    pub(super) fn target(&self, id: MethodId) -> Target {
        if self.world.is_project(id.class) {
            Target::Method(id)
        } else {
            Target::Outside
        }
    }

    /// A call of a method that no source shows.
    fn beyond(&mut self, site: Option<u32>, on: &Receiver, passed: &Passed) -> Value {
        self.read_all(passed.args);
        let target = if on.all.open {
            Target::Outside
        } else {
            Target::Unknown
        };
        self.bind(site, target, of_outside(on.sure, false));
        Value::of(self.world.near(std::slice::from_ref(&on.on))).doubted(false)
    }

    pub(super) fn invoke(&mut self, site: Option<u32>, on: &Receiver, passed: &Passed) -> Value {
        let away = self.is_away(&on.all, on.outside.as_ref());
        let Some(choice) = self.choice(&on.all, passed) else {
            self.read_all(passed.args);
            let target = if away {
                Target::Outside
            } else {
                Target::Unknown
            };
            self.bind(site, target, of_outside(on.sure, away));
            return Value::unknown();
        };
        let one = &on.all.list[choice.index];
        let is_self = one.id.class == self.class && Some(one.id.index) == self.method;
        let is_endless = is_self && self.always_runs(site, one.id);
        let is_bettered = on.all.open && !choice.is_sure() && self.takes_anything(one, passed.args);
        if is_bettered || is_endless && !(on.sure && choice.is_sure()) {
            // The call means what no source shows: no program is written to call itself for ever, and a method of the unread
            // supertype that names the type of the library is more specific (JLS §15.12.2.5).
            return self.beyond(site, on, passed);
        }
        let mut open = self.open(one, &passed.written);
        let chosen = (choice.phase, on.sure && choice.is_sure());
        let (fit, all_sure) = self.pass(&mut open, passed, chosen);
        // JLS §15.12.3: a type has no instance method to call. This source does not compile as it is.
        let is_static = self.world.method(one.id).mods.has(Mods::STATIC);
        let compiles = fit != Fit::No && (!on.is_type || is_static);
        let applies = choice.applies && compiles;
        let facts = Choice { applies, ..choice }.of(one, on.sure);
        let (sure, elsewhere) = (facts.is_certain(), away);
        self.bind(site, self.target(one.id), Binding { elsewhere, ..facts });
        // `new C<String>(raw)` keeps what it writes.
        let is_written =
            &*self.world.method(one.id).name == CONSTRUCTOR && passed.written.diamond.is_none();
        if open.relation.is_unchecked && !is_written {
            let ty = self.unchecked(&open, one);
            return Value::of(self.localized(ty)).doubted(sure && all_sure);
        }
        let poly = open.result.has_infer();
        let (mixed, tied) = open.relation.leaves(&open.result);
        let ty = if passed.want.is_some() {
            open.relation.applied(&open.result)
        } else {
            open.relation.concluded(&open.result)
        };
        let ty = self.class_of_value(one.id, &on.on).unwrap_or(ty);
        Value {
            ty: self.localized(self.world.opened(ty)),
            sure: sure && (all_sure || !poly),
            poly,
            mixed,
            tied,
        }
    }

    /// JLS §4.3.2: the type of `value.getClass()` is `Class<? extends |T|>`, for the type `T` of the value.
    fn class_of_value(&self, id: MethodId, on: &Ty) -> Option<Ty> {
        let is_of_object = self.world.api_name(id.class) == "java.lang.Object";
        if !is_of_object || &*self.world.method(id).name != "getClass" || !on.is_known() {
            return None;
        }
        let Ty::Class(class, _) = self.world.named("java.lang.Class") else {
            return None;
        };
        let erased = std::sync::Arc::new(self.world.erased(on));
        Some(Ty::Class(class, [Ty::Extends(erased)].into()))
    }

    /// Whether no method of the project can be meant, whichever one is: all are of the Java API or of a library.
    pub(super) fn is_away(&self, all: &Candidates, unread: Option<&Ty>) -> bool {
        all.list
            .iter()
            .all(|it| !self.world.is_project(it.id.class))
            && unread.is_none_or(|it| self.outside(it).1)
    }

    fn choice(&mut self, all: &Candidates, passed: &Passed) -> Option<Choice> {
        let count = passed.args.len();
        let takes = |it: &&super::members::Candidate| {
            let params = it.params.len();
            params == count || it.varargs && count + 1 >= params
        };
        let mut fitting = all.list.iter().filter(takes);
        if let (Some(one), None) = (fitting.next(), fitting.next()) {
            let index = all.list.iter().position(|it| it.id == one.id)?;
            if !all.open || count == 0 && !one.varargs {
                let phase = if one.varargs {
                    self.variable_phase(one, passed)
                } else {
                    Phase::Loose
                };
                return Some(Choice {
                    index,
                    phase,
                    whole: true,
                    applies: true,
                    alone: true,
                });
            }
        }
        let args = self.args(passed.args);
        let found = self.choose(all, &args, &passed.written)?;
        let mut params = all.list.iter().flat_map(|it| &it.params);
        let is_settled = params.all(|it| self.is_settled(it));
        Some(if is_settled { found } else { found.likely() })
    }

    /// Whether the last argument is the array itself.
    fn variable_phase(&mut self, one: &super::members::Candidate, passed: &Passed) -> Phase {
        if one.params.len() != passed.args.len() {
            return Phase::Variable;
        }
        let Some(last) = passed.args.last() else {
            return Phase::Variable;
        };
        self.quiet += 1;
        let value = self.eval(*last, None);
        self.quiet -= 1;
        if matches!(value.ty, Ty::Array(_) | Ty::Null) {
            Phase::Loose
        } else {
            Phase::Variable
        }
    }

    /// Reads every argument under the type of its parameter, and gathers what each says of the type parameters
    /// (JLS §18.5.1, §18.5.2). `is_known`: a compiler chooses this method and no other.
    fn pass(
        &mut self,
        open: &mut Opened<'w, 'a>,
        passed: &Passed,
        (phase, is_known): (Phase, bool),
    ) -> (Fit, bool) {
        let (mut worst, mut sure) = (Fit::Yes, true);
        let mut later = Vec::new();
        for (i, arg) in passed.args.iter().enumerate() {
            if self.waits(*arg) || self.is_open(*arg) {
                later.push(i);
                continue;
            }
            let value = self.pass_value(open, *arg, (&open.param(i, phase), is_known));
            worst = worst.min(value.0);
            sure &= value.1;
        }
        // No target says anything of the result of an unchecked conversion.
        if let Some(want) = passed.want.filter(|_| !open.relation.is_unchecked) {
            // A cast is a target too, and asks for less than an assignment (JLS §5.5): it refutes nothing.
            open.relation.is_poly = true;
            let is_unchecked = open.relation.is_unchecked;
            let result = open.result.clone();
            match want {
                Ty::Prim(it) => {
                    let boxed = open.relation.boxed(*it);
                    if let Ty::Infer(var) = result {
                        open.relation.bound_above(var, &boxed);
                    }
                }
                _ if result.has_infer() => {
                    open.relation.sub(&result, want);
                }
                _ => {}
            }
            open.relation.is_poly = false;
            open.relation.is_unchecked = is_unchecked;
        }
        while !later.is_empty() {
            let ready = later.iter().position(|i| {
                let function = self.world.function(&open.param(*i, phase));
                function.is_none_or(|it| {
                    let params = it.params.iter().map(|it| open.relation.applied(it));
                    !params.into_iter().any(|it| it.any(&|it| *it == Ty::Free))
                })
            });
            let i = later.remove(ready.unwrap_or(0));
            let param = open.param(i, phase);
            sure &= self.pass_function(open, passed.args[i], (&param, is_known && sure));
        }
        (worst, sure)
    }

    fn pass_value(
        &mut self,
        open: &mut Opened<'w, 'a>,
        arg: ExprId,
        (param, is_known): (&Ty, bool),
    ) -> (Fit, bool) {
        let want = open.relation.applied(param);
        let before = std::mem::replace(&mut self.is_guessed, !is_known);
        let value = self.eval(arg, Some(&want));
        self.is_guessed = before;
        open.relation.is_poly = value.poly;
        let fit = open.relation.converts(&value.ty, param, Phase::Loose);
        open.relation.is_poly = false;
        let sure = value.sure && value.is_read() && value.is_one_for(param);
        (fit, sure)
    }

    fn pass_function(
        &mut self,
        open: &mut Opened<'w, 'a>,
        arg: ExprId,
        (param, is_known): (&Ty, bool),
    ) -> bool {
        let function = self.world.function(param);
        if let (Expr::MethodRef(it), Some(function)) = (self.unit.expr(arg), &function) {
            let is_open = function.params.iter().any(Ty::has_infer);
            let exact = is_open.then(|| self.exact_params(it)).flatten();
            for (from, to) in function.params.iter().zip(exact.unwrap_or_default()) {
                open.relation.converts(from, &to, Phase::Loose);
            }
        }
        let is_read = function.is_some();
        let seen = function.as_ref().map(|it| Function {
            params: it
                .params
                .iter()
                .map(|it| open.relation.applied(it))
                .collect(),
            result: open.relation.applied(&it.result),
            sure: is_known,
        });
        let value = match self.unit.expr(arg) {
            Expr::Lambda(it) => self.lambda(it, seen.as_ref()),
            Expr::MethodRef(it) => Some(self.method_ref(it, seen.as_ref())),
            _ => return self.pass_value(open, arg, (param, is_known)).1,
        };
        let (Some(value), Some(function)) = (value, function) else {
            return is_read;
        };
        if !function.result.is_void() {
            open.relation.is_poly = value.poly;
            open.relation
                .converts(&value.ty, &function.result, Phase::Loose);
            open.relation.is_poly = false;
        }
        value.sure && value.is_read() && value.is_one_for(&function.result)
    }

    /// Whether the argument reads the types that the other arguments fix (JLS §18.5.2.2).
    fn waits(&self, id: ExprId) -> bool {
        match self.unit.expr(id) {
            Expr::Lambda(_) | Expr::MethodRef(_) => true,
            Expr::Call(it) => it.args.iter().any(|it| self.waits(*it)),
            Expr::New(it) => it.diamond && it.args.iter().any(|it| self.waits(*it)),
            Expr::Conditional(_, a, b) => self.waits(*a) || self.waits(*b),
            _ => false,
        }
    }

    /// Whether only the target fixes the type of this argument, as for `Function.identity()` (JLS §18.5.2.1).
    fn is_open(&mut self, id: ExprId) -> bool {
        let is_empty = match self.unit.expr(id) {
            Expr::Call(it) => it.args.is_empty(),
            Expr::New(it) => it.diamond && it.args.is_empty(),
            _ => false,
        };
        if !is_empty {
            return false;
        }
        self.quiet += 1;
        let value = self.eval(id, None);
        self.quiet -= 1;
        value.poly && value.ty.any(&|it| *it == Ty::Free)
    }

    /// Whether nothing but values of library types goes to a method, and one of them to a parameter `T` of its own.
    fn takes_anything(&mut self, one: &super::members::Candidate, args: &[ExprId]) -> bool {
        let is_own = |ty: &Ty| {
            matches!(ty, Ty::Var(var) if var.class == one.id.class
                && var.method == Some(one.id.index)
                && one.bounds.get(var.index as usize).is_none_or(Vec::is_empty))
        };
        if !one.params.iter().zip(args).any(|it| is_own(it.0)) {
            return false;
        }
        self.quiet += 1;
        let mut each = args.iter();
        let found = each.all(|it| matches!(self.eval(*it, None).ty, Ty::Outside(..)));
        self.quiet -= 1;
        found
    }
}
