//! Statements, and the scope of the variables that they declare (JLS §6.3).
use super::members::Asked;
use super::types::ClassId;
use super::types::Ty;
use super::walk::{Mixed, Results, Slot, Value, Walk};
use crate::java_unit::{
    Arm, Completion, Expr, ExprId, For, ForEach, Name, Op, Pattern, Stmt, StmtId, Switch, Try,
    TypeRef,
};
use std::collections::HashSet;

/// The pattern variables that a condition introduces (JLS §6.3.1).
#[derive(Default)]
pub(super) struct Bindings<'a> {
    when_true: Vec<(&'a str, Value)>,
    when_false: Vec<(&'a str, Value)>,
}

impl<'a> Walk<'_, 'a> {
    pub(super) fn declare(&mut self, variables: &[(&'a str, Value)]) {
        for (name, value) in variables {
            self.env.push(Slot::Var(name, value.clone()));
        }
    }

    pub(super) fn stmt(&mut self, id: StmtId) {
        match self.unit.stmt(id) {
            Stmt::Block(list) => self.block(list),
            // Of a statement alone, only the variables that a block declares stay in scope: `block` keeps them.
            _ => {
                let mark = self.env.len();
                self.step(id);
                self.env.truncate(mark);
            }
        }
    }

    fn block(&mut self, list: &'a [StmtId]) {
        let mark = self.env.len();
        for it in list {
            self.step(*it);
        }
        self.env.truncate(mark);
    }

    /// It introduces what the statement in it does (JLS §6.3.2.5), unless a `break` comes to its end (§14.22).
    fn labeled(&mut self, label: &'a Name, body: StmtId) {
        let mark = self.env.len();
        self.label = Some(label);
        self.step(body);
        if self.env.len() > mark && self.is_so(self.unit.breaks_to(body, label)) {
            self.env.truncate(mark);
        }
    }

    /// One statement of a block. What it declares for the statements after it stays in scope.
    fn step(&mut self, id: StmtId) {
        let label = self.label.take();
        match self.unit.stmt(id) {
            Stmt::Block(list) => self.block(list),
            Stmt::Local(ty, variables) => self.local(ty, variables),
            Stmt::Expr(it) => {
                self.statement = Some(*it);
                self.eval(*it, None);
            }
            Stmt::Throw(it) => {
                self.eval(*it, None);
            }
            Stmt::If(condition, then, other) => self.if_else(*condition, *then, *other),
            Stmt::While(condition, body) => {
                let scope = self.condition(*condition);
                self.within(&scope.when_true, *body);
                self.after_loop(scope, (*body, label));
            }
            Stmt::DoWhile(body, condition) => {
                self.stmt(*body);
                let scope = self.condition(*condition);
                self.after_loop(scope, (*body, label));
            }
            Stmt::For(it) => self.for_loop(it, label),
            Stmt::ForEach(it) => self.for_each(it),
            Stmt::Try(it) => self.try_catch(it),
            Stmt::Return(value) => self.give(*value, false),
            Stmt::Yield(value) => self.give(Some(*value), true),
            Stmt::Break(_) | Stmt::Continue(_) => {}
            Stmt::Labeled(label, body) => self.labeled(label, *body),
            Stmt::Type(index) => {
                let start = self.world.starts[self.file as usize];
                let id = ClassId(start + index);
                self.env.push(Slot::Local(id));
                self.class_body(id);
            }
            Stmt::Parts(exprs, stmts) => {
                for it in exprs {
                    self.eval(*it, None);
                }
                for it in stmts {
                    self.stmt(*it);
                }
            }
        }
    }

    fn within(&mut self, scope: &[(&'a str, Value)], body: StmtId) {
        let mark = self.env.len();
        self.declare(scope);
        self.stmt(body);
        self.env.truncate(mark);
    }

    fn local(&mut self, ty: &TypeRef, variables: &'a [crate::java_unit::Declarator]) {
        for it in variables {
            let written = self.world.resolve(ty, &self.at());
            let written = (0..it.dimensions).fold(written, |ty, _| Ty::array_of(ty));
            let is_var = *ty == TypeRef::Inferred;
            let want = (!is_var).then_some(&written);
            let given = it.init.map(|init| self.eval(init, want));
            let value = match given {
                Some(given) if is_var => self.standalone(given),
                _ => Value::of(written),
            };
            self.env.push(Slot::Var(&it.name, value));
        }
    }

    fn if_else(&mut self, condition: ExprId, then: StmtId, other: Option<StmtId>) {
        let scope = self.condition(condition);
        self.within(&scope.when_true, then);
        if let Some(other) = other {
            self.within(&scope.when_false, other);
        }
        if scope.when_true.is_empty() && scope.when_false.is_empty() {
            return;
        }
        // JLS §6.3.2.2.
        let then_completes = self.is_so(self.unit.completes(then));
        let other_completes = other.is_none_or(|it| self.is_so(self.unit.completes(it)));
        if !then_completes && other_completes {
            self.declare(&scope.when_false);
        } else if then_completes && !other_completes {
            self.declare(&scope.when_true);
        }
    }

    fn for_loop(&mut self, it: &'a For, label: Option<&str>) {
        let mark = self.env.len();
        for init in &it.init {
            self.step(*init);
        }
        let scope = it.condition.map(|it| self.condition(it));
        let scope = scope.unwrap_or_default();
        let inside = self.env.len();
        self.declare(&scope.when_true);
        for update in &it.update {
            self.statement = Some(*update);
            self.eval(*update, None);
        }
        self.stmt(it.body);
        self.env.truncate(inside);
        self.env.truncate(mark);
        self.after_loop(scope, (it.body, label));
    }

    /// JLS §6.3.2.3 to §6.3.2.5: what the condition introduces when it is false is in scope after the loop, unless a
    /// `break` in its body leaves the loop.
    fn after_loop(&mut self, scope: Bindings<'a>, (body, label): (StmtId, Option<&str>)) {
        if !scope.when_false.is_empty() && !self.is_so(self.unit.leaves(body, label)) {
            self.declare(&scope.when_false);
        }
    }

    /// What decides the scope of a pattern variable. Where it may be the contrary, nothing is proved in the rest of the
    /// method: a name there may be another variable.
    fn is_so(&mut self, answer: Completion) -> bool {
        self.broken |= answer.is_open;
        answer.holds
    }

    fn for_each(&mut self, it: &'a ForEach) {
        let over = self.eval(it.over, None);
        let iterator = self.insert(&over.ty, "iterator");
        self.insert(&iterator, "hasNext");
        self.insert(&iterator, "next");
        let value = if it.ty == TypeRef::Inferred {
            let over = self.standalone(over);
            self.standalone(Value {
                ty: self.element(&over.ty),
                ..over
            })
        } else {
            Value::of(self.world.resolve(&it.ty, &self.at()))
        };
        self.within(&[(&it.name, value)], it.body);
    }

    /// What a loop over `ty` gives (JLS §14.14.2).
    fn element(&self, ty: &Ty) -> Ty {
        if let Ty::Array(it) = ty {
            return (**it).clone();
        }
        let Some(iterable) = self.world.find("java.lang.Iterable", self.file) else {
            return Ty::Unknown;
        };
        match self.world.as_super(ty, iterable) {
            Some(args) => match args.first() {
                Some(it) => self.world.opened(it.clone()),
                None => self.world.object.clone(),
            },
            None => self.world.near(std::slice::from_ref(ty)),
        }
    }

    /// JLS §14.20: the parameter of a `catch` is a `Throwable`, whatever its own source says.
    fn caught(&self, ty: &TypeRef) -> Ty {
        let throwable = self.world.named("java.lang.Throwable");
        match self.world.resolve(ty, &self.at()) {
            it @ Ty::Outside(..) => Ty::All([it, throwable].into()),
            it if !it.is_known() => throwable,
            it => it,
        }
    }

    fn try_catch(&mut self, it: &'a Try) {
        let mark = self.env.len();
        for resource in &it.resources {
            self.step(*resource);
            let ty = match (self.unit.stmt(*resource), self.env.last()) {
                (Stmt::Expr(it), _) => self.eval(*it, None).ty,
                (_, Some(Slot::Var(_, it))) => it.ty.clone(),
                _ => continue,
            };
            self.insert(&ty, "close");
        }
        self.stmt(it.body);
        self.env.truncate(mark);
        for (ty, name, body) in &it.catches {
            let value = Value::of(self.caught(ty));
            self.within(&[(name, value)], *body);
        }
        if let Some(finally) = it.finally {
            self.stmt(finally);
        }
    }

    fn give(&mut self, value: Option<ExprId>, to_switch: bool) {
        let Some(value) = value else {
            return;
        };
        let frame = self
            .results
            .iter()
            .rposition(|it| it.is_switch == to_switch);
        let want = frame.and_then(|it| self.results[it].want.clone());
        let found = self.operand(value, want.as_ref());
        if let Some(frame) = frame {
            self.results[frame].values.push(found);
        }
    }

    /// Reads a condition, and gives the pattern variables that it introduces.
    pub(super) fn condition(&mut self, id: ExprId) -> Bindings<'a> {
        match self.unit.expr(id) {
            Expr::Binary(Op::And, left, right) => {
                let mut scope = self.condition(*left);
                let more = self.condition_within(&scope.when_true, *right);
                scope.when_true.extend(more.when_true);
                scope.when_false.clear();
                scope
            }
            Expr::Binary(Op::Or, left, right) => {
                let mut scope = self.condition(*left);
                let more = self.condition_within(&scope.when_false, *right);
                scope.when_false.extend(more.when_false);
                scope.when_true.clear();
                scope
            }
            Expr::Not(it) => {
                let scope = self.condition(*it);
                Bindings {
                    when_true: scope.when_false,
                    when_false: scope.when_true,
                }
            }
            Expr::Is(value, pattern) => {
                let value = self.eval(*value, None);
                let mut scope = Bindings::default();
                self.pattern(pattern, &value.ty, &mut scope.when_true);
                scope
            }
            _ => {
                self.eval(id, Some(&Ty::BOOLEAN));
                Bindings::default()
            }
        }
    }

    fn condition_within(&mut self, scope: &[(&'a str, Value)], id: ExprId) -> Bindings<'a> {
        let mark = self.env.len();
        self.declare(scope);
        let found = self.condition(id);
        self.env.truncate(mark);
        found
    }

    /// `c ? a : b`, each side with the variables that the condition introduces for it.
    pub(super) fn conditional(
        &mut self,
        parts: (ExprId, ExprId, ExprId),
        want: Option<&Ty>,
    ) -> Value {
        let scope = self.condition(parts.0);
        let mut values = Vec::new();
        for (scope, side) in [(&scope.when_true, parts.1), (&scope.when_false, parts.2)] {
            let mark = self.env.len();
            self.declare(scope);
            values.push(self.operand(side, want));
            self.env.truncate(mark);
        }
        let value = self.joined(values).unwrap_or_else(|| Value::of(Ty::Null));
        // `javac` asks whether both sides are numbers before it knows the variables of the condition, and then finds none
        // in `o instanceof Integer i ? i : 1L`: each side has to fit the target (JLS §15.25.3).
        let is_early = !scope.when_true.is_empty() || !scope.when_false.is_empty();
        let is_known = !(is_early && matches!(value.ty, Ty::Prim(_)));
        value.doubted(is_known)
    }

    fn pattern(&mut self, pattern: &'a Pattern, on: &Ty, into: &mut Vec<(&'a str, Value)>) {
        match pattern {
            Pattern::Any => {}
            Pattern::Type(ty, name) => {
                let Some(name) = name else {
                    return;
                };
                let ty = if *ty == TypeRef::Inferred {
                    on.clone()
                } else {
                    self.world.resolve(ty, &self.at())
                };
                into.push((name, Value::of(ty)));
            }
            Pattern::Record(ty, inner) => {
                let ty = self.world.resolve(ty, &self.at());
                for (i, it) in inner.iter().enumerate() {
                    let component = self.component(&ty, i);
                    self.read_component(&ty, i);
                    self.pattern(it, &component, into);
                }
            }
        }
    }

    /// A pattern asks the accessor for the value (JLS §14.30.2).
    fn read_component(&mut self, ty: &Ty, index: usize) {
        if let Ty::Class(id, _) = ty {
            let world = self.world;
            if let Some(field) = world.decl(*id).fields.get(index) {
                self.insert(ty, &field.name);
            }
        }
    }

    fn component(&self, ty: &Ty, index: usize) -> Ty {
        let Some(Ty::Class(id, args)) = Some(ty).filter(|it| self.is_settled(it)) else {
            return Ty::Unknown;
        };
        let fields = &self.world.decl(*id).fields;
        let found = fields.get(index);
        let found = found.and_then(|it| {
            let asked = Asked::of_itself(&it.name, *id);
            self.world.field(*id, args, asked)
        });
        // Without arguments they are inferred from the value (JLS §18.5.5), which is not read here.
        let is_raw = args.is_empty() && !self.world.decl(*id).params.is_empty();
        found.filter(|_| !is_raw).map_or(Ty::Unknown, |it| it.ty)
    }

    pub(super) fn switch(&mut self, it: &'a Switch, want: Option<&Ty>) -> Value {
        let on = self.eval(it.on, None);
        self.results.push(Results {
            values: Vec::new(),
            want: want.cloned(),
            is_switch: true,
        });
        let mark = self.env.len();
        for arm in &it.arms {
            let start = self.env.len();
            self.arm(arm, &on.ty, want);
            if arm.arrow {
                self.env.truncate(mark);
            } else {
                // JLS §6.3, §6.3.4: a variable that the group declares is in scope in the next ones. A local class is not, and
                // neither is a variable of a pattern.
                let declared = self.declared_by(&arm.body);
                let group = self.env.split_off(start);
                let stays = |it: &Slot| matches!(it, Slot::Var(name, _) if declared.contains(name));
                self.env.extend(group.into_iter().filter(stays));
            }
        }
        self.env.truncate(mark);
        let values = self.results.pop().map_or_else(Vec::new, |it| it.values);
        let value = self.given(values).unwrap_or_else(Value::unknown);
        let mixed = value.mixed.max(match value.ty {
            Ty::Prim(_) => Mixed::Open,
            _ => Mixed::No,
        });
        Value { mixed, ..value }
    }

    /// The variables that these statements declare themselves.
    fn declared_by(&self, body: &[StmtId]) -> HashSet<&'a str> {
        let mut found = HashSet::new();
        for it in body {
            if let Stmt::Local(_, list) = self.unit.stmt(*it) {
                found.extend(list.iter().map(|it| &*it.name));
            }
        }
        found
    }

    fn arm(&mut self, arm: &'a Arm, on: &Ty, want: Option<&Ty>) {
        let mut scope = Vec::new();
        for it in &arm.patterns {
            self.pattern(it, on, &mut scope);
        }
        self.declare(&scope);
        if let Some(guard) = arm.guard {
            let more = self.condition(guard);
            self.declare(&more.when_true);
        }
        if let Some(value) = arm.value {
            let found = self.operand(value, want);
            if let Some(frame) = self.results.last_mut() {
                frame.values.push(found);
            }
        }
        for it in &arm.body {
            self.step(*it);
        }
    }
}
