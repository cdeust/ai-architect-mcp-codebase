//! Calls on what no source shows: a method of a library, or of generated code. Nothing here proves a binding. The types that
//! the program writes around such a call (its type arguments, `User.class`, the result of a lambda) say which classes of
//! the project its value may be, and a later call can then find its likely method there.
use super::admission::of_outside;
use super::calls::Receiver;
use super::functions::Function;
use super::members::{Asked, Candidate};
use super::select::Written;
use super::types::{MethodId, Ty};
use super::walk::{Target, Value, Walk};
use crate::java_unit::{Call, Expr, ExprId, Stmt};
use std::slice::from_ref;

impl<'a> Walk<'_, 'a> {
    pub(super) fn read_all(&mut self, args: &[ExprId]) {
        for it in args {
            self.eval(*it, None);
        }
    }

    /// The one class near an unknown receiver that has a method of the name for as many arguments.
    pub(super) fn likely_receiver(&self, on: &Ty, call: &Call) -> Option<Receiver> {
        let Ty::Near(list) = on else {
            return None;
        };
        let asked = Asked::of_value(&call.name, self.class);
        let count = call.args.len();
        let takes = |it: &Candidate| {
            let params = it.params.len();
            self.world.is_project(it.id.class)
                && (params == count || it.varargs && count + 1 >= params)
        };
        let mut found: Option<(Ty, Vec<Candidate>)> = None;
        for it in list.iter() {
            let mut all = self.world.methods(it, asked).list;
            all.retain(|it| takes(it));
            let ids = |list: &[Candidate]| list.iter().map(|it| it.id).collect::<Vec<MethodId>>();
            match &found {
                _ if all.is_empty() => {}
                None => found = Some((it.clone(), all)),
                Some(before) if ids(&before.1) == ids(&all) => {}
                Some(_) => return None,
            }
        }
        let (on, list) = found?;
        Some(Receiver {
            all: super::members::Candidates { list, open: false },
            sure: false,
            is_type: false,
            outside: None,
            on,
        })
    }

    pub(super) fn unread_call(
        &mut self,
        call: &'a Call,
        on: &Receiver,
        written: &Written,
    ) -> Value {
        let outside = on.outside.as_ref();
        let (target, proved) = outside.map_or((Target::Unknown, false), |it| self.outside(it));
        self.bind(call.site, target, of_outside(on.sure, proved));
        let mut from: Vec<Ty> = written.type_args.clone();
        let suggested = self.suggested(&call.name, &on.on);
        let is_attribute = suggested.is_some() && call.name.starts_with("get");
        from.extend(suggested);
        from.push(match &on.on {
            // The attribute has its own type, not the one that the name of an earlier call says.
            Ty::Near(list) if is_attribute => {
                let read = list.iter().filter(|it| !matches!(it, Ty::Outside(..)));
                Ty::Near(read.cloned().collect())
            }
            // An inherited method gives what its own class knows of, seldom an object of the class that inherits it.
            Ty::Class(id, _) if self.world.is_project(*id) => match outside {
                Some(it) => self.world.near(from_ref(it)),
                None => on.on.clone(),
            },
            it => it.clone(),
        });
        let given = self.world.near(&from);
        let (mut results, mut values) = (Vec::new(), Vec::new());
        for it in &call.args {
            let (value, is_result) = self.unread_arg(*it, &given);
            let into = if is_result { &mut results } else { &mut values };
            into.push(value.ty);
        }
        Value::of(self.unread_result(results, (from, values))).doubted(false)
    }

    /// Whether every run of this method comes to the call: if it called itself there, it would never end.
    pub(super) fn always_runs(&self, site: Option<u32>, id: MethodId) -> bool {
        let body = self.world.method(id).body.map(|it| self.unit.stmt(it));
        let Some(Stmt::Block(list)) = body else {
            return false;
        };
        let mut next = match list.first().map(|it| self.unit.stmt(*it)) {
            Some(Stmt::Return(Some(it)) | Stmt::Expr(it)) => Some(*it),
            _ => None,
        };
        while let Some(it) = next {
            next = match self.unit.expr(it) {
                Expr::Call(call) if call.site == site => return true,
                Expr::Call(call) => call.on,
                Expr::Cast(_, it) | Expr::Grouped(it) => Some(*it),
                _ => None,
            };
        }
        false
    }

    /// The type that the name of a library method suggests (JLS §6.1): "methods to get and set an attribute thought of as
    /// a variable V should be named getV and setV". Of any other name, that a type often gives another of its own: a
    /// factory, a builder, a tree.
    fn suggested(&self, name: &str, on: &Ty) -> Option<Ty> {
        let attribute = name.strip_prefix("get").filter(|it| !it.is_empty());
        let suggested = match (attribute, on) {
            (Some(it), Ty::Outside(..) | Ty::Near(_)) => Ty::outside(&format!("?{it}")),
            (None, Ty::Outside(name, _)) => Ty::outside(name),
            _ => return None,
        };
        Some(Ty::Near([suggested].into()))
    }

    /// The value of an argument, or for a lambda the one that it gives.
    fn unread_arg(&mut self, id: ExprId, given: &Ty) -> (Value, bool) {
        let function = |count: usize| Function {
            params: vec![given.clone(); count],
            result: Ty::Unknown,
            sure: false,
        };
        match self.unit.expr(id) {
            Expr::Lambda(it) => {
                let value = self.lambda(it, Some(&function(it.params.len())));
                (value.unwrap_or_else(Value::unknown), true)
            }
            Expr::MethodRef(it) if given.is_near() => {
                (self.method_ref(it, Some(&function(1))), true)
            }
            _ => (self.eval(id, None), false),
        }
    }

    fn unread_result(&self, mut results: Vec<Ty>, (from, values): (Vec<Ty>, Vec<Ty>)) -> Ty {
        let named: Vec<Ty> = values.iter().filter_map(|it| self.class_of(it)).collect();
        if !named.is_empty() {
            return self.world.near(&named);
        }
        results.extend(from);
        results.extend(values);
        self.world.near(&results)
    }

    /// `User` for a value of the type `Class<User>`.
    fn class_of(&self, ty: &Ty) -> Option<Ty> {
        match ty {
            Ty::Class(id, args) if self.world.api_name(*id) == "java.lang.Class" => {
                let near = self.world.near(from_ref(args.first()?));
                near.is_near().then(|| args[0].clone())
            }
            _ => None,
        }
    }
}
