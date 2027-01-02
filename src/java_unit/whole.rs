//! Whether the indices of a [`Unit`] make the trees of a source file. What reads a unit follows them without a check, and
//! a graph that somebody else wrote may hold any number in their place.
use super::{Expr, ExprId, LambdaBody, Mods, RefTarget, Stmt, StmtId, TypeId, Unit};

/// How deep the parts of a unit may nest. Each level of the syntax tree gives two levels here at most: a statement, and
/// the expression or the block in it.
/// source: twice the bound of the parser, which refuses a deeper source
/// (`the_deepest_source_that_the_parser_accepts_is_whole`).
const DEEPEST: usize = 2 * crate::parser::MAX_TREE_DEPTH;

enum Part {
    Expr(ExprId),
    Stmt(StmtId),
    Type(TypeId),
}

struct Visit<'u> {
    unit: &'u Unit,
    /// What was met: a part has one place, so that no walk is longer than the unit, and none turns in a circle.
    exprs: Vec<bool>,
    stmts: Vec<bool>,
    types: Vec<bool>,
}

impl Unit {
    pub(super) fn is_whole(&self) -> bool {
        let mut visit = Visit {
            unit: self,
            exprs: vec![false; self.exprs.len()],
            stmts: vec![false; self.stmts.len()],
            types: vec![false; self.types.len()],
        };
        let all = 0..self.types.len();
        let (members, locals): (Vec<usize>, _) = all.partition(|it| !self.types[*it].is_local);
        // A local type is met in the code around it. One that no code holds is read as well: a walk may start there.
        self.has_sound_owners()
            && members.into_iter().chain(locals).all(|id| {
                let is_met = self.types[id].is_local && visit.types[id];
                is_met || visit.part(&Part::Type(id as TypeId), self.nesting(id))
            })
    }

    /// Whether each type comes after the one around it, in a method that this one has, with the variable parameter that
    /// its modifiers promise, and each annotation stands in one of them.
    fn has_sound_owners(&self) -> bool {
        let is_type = |it: &TypeId| (*it as usize) < self.types.len();
        let annotated = |(of, _): &(Option<TypeId>, _)| of.as_ref().is_none_or(is_type);
        let has_owners = self.named_by_annotations.iter().all(annotated);
        has_owners
            && self.types.iter().enumerate().all(|(id, decl)| {
                let outer = decl.parent.map(|it| it as usize);
                let methods = match outer {
                    Some(it) if it < id => self.types[it].methods.len(),
                    Some(_) => return false,
                    None => 0,
                };
                decl.within.is_none_or(|it| (it as usize) < methods)
                    && decl
                        .methods
                        .iter()
                        .all(|it| !it.mods.has(Mods::VARARGS) || !it.params.is_empty())
            })
    }

    /// precondition: each type comes after the one around it.
    fn nesting(&self, id: usize) -> usize {
        let outer = |it: &usize| self.types[*it].parent.map(|it| it as usize);
        std::iter::successors(Some(id), outer)
            .take(DEEPEST + 1)
            .count()
    }
}

impl Visit<'_> {
    fn part(&mut self, part: &Part, depth: usize) -> bool {
        let (met, id) = match part {
            Part::Expr(id) => (&mut self.exprs, *id),
            Part::Stmt(id) => (&mut self.stmts, *id),
            Part::Type(id) => (&mut self.types, *id),
        };
        let is_new = met
            .get_mut(id as usize)
            .is_some_and(|it| !std::mem::replace(it, true));
        if !is_new || depth > DEEPEST {
            return false;
        }
        let mut parts = Vec::new();
        match part {
            Part::Expr(id) => of_expr(self.unit.expr(*id), &mut parts),
            Part::Stmt(id) => of_stmt(self.unit.stmt(*id), &mut parts),
            Part::Type(id) => {
                let decl = &self.unit.types[*id as usize];
                parts.extend(decl.fields.iter().filter_map(|it| it.init).map(Part::Expr));
                parts.extend(decl.initializers.iter().copied().map(Part::Stmt));
                parts.extend(decl.methods.iter().filter_map(|it| it.body).map(Part::Stmt));
            }
        }
        parts.iter().all(|it| self.part(it, depth + 1))
    }
}

fn of_expr(expr: &Expr, to: &mut Vec<Part>) {
    use Part::{Expr as E, Stmt as S};
    match expr {
        Expr::Typed(_) | Expr::Small | Expr::True | Expr::Null | Expr::Name(_) => {}
        Expr::This(_) | Expr::Super(_) | Expr::ClassOf(_) => {}
        Expr::Field(on, _) | Expr::Cast(_, on) | Expr::Is(on, _) => to.push(E(*on)),
        Expr::Not(on)
        | Expr::Unary(on)
        | Expr::Step(on)
        | Expr::Grouped(on)
        | Expr::MaybeTrue(on) => to.push(E(*on)),
        Expr::Call(it) => to.extend(it.on.iter().chain(&it.args).copied().map(E)),
        Expr::New(it) => {
            to.extend(it.outer.iter().chain(&it.args).copied().map(E));
            to.extend(it.body.map(Part::Type));
        }
        Expr::NewArray(_, list) | Expr::ArrayOf(list) | Expr::Unread(list) => {
            to.extend(list.iter().copied().map(E));
        }
        Expr::Lambda(it) => to.push(match it.body {
            LambdaBody::Expr(id) => E(id),
            LambdaBody::Block(id) => S(id),
        }),
        Expr::MethodRef(it) => {
            if let RefTarget::Expr(id) = it.on {
                to.push(E(id));
            }
        }
        Expr::Conditional(a, b, c) => to.extend([E(*a), E(*b), E(*c)]),
        Expr::Binary(_, a, b) | Expr::Assign(a, b) | Expr::Index(a, b) => {
            to.extend([E(*a), E(*b)]);
        }
        Expr::Switch(it) => {
            to.push(E(it.on));
            for arm in &it.arms {
                to.extend(arm.guard.iter().chain(&arm.value).copied().map(E));
                to.extend(arm.body.iter().copied().map(S));
            }
        }
    }
}

fn of_stmt(stmt: &Stmt, to: &mut Vec<Part>) {
    use Part::{Expr as E, Stmt as S};
    match stmt {
        Stmt::Break(_) | Stmt::Continue(_) => {}
        Stmt::Local(_, list) => to.extend(list.iter().filter_map(|it| it.init).map(E)),
        Stmt::Expr(id) | Stmt::Yield(id) | Stmt::Throw(id) => to.push(E(*id)),
        Stmt::Return(id) => to.extend(id.map(E)),
        Stmt::Block(list) => to.extend(list.iter().copied().map(S)),
        Stmt::If(on, then, other) => {
            to.extend([E(*on), S(*then)]);
            to.extend(other.map(S));
        }
        Stmt::While(on, body) | Stmt::DoWhile(body, on) => to.extend([E(*on), S(*body)]),
        Stmt::For(it) => {
            to.extend(it.init.iter().copied().map(S));
            to.extend(it.condition.iter().chain(&it.update).copied().map(E));
            to.push(S(it.body));
        }
        Stmt::ForEach(it) => to.extend([E(it.over), S(it.body)]),
        Stmt::Try(it) => {
            to.extend(it.resources.iter().copied().map(S));
            to.push(S(it.body));
            to.extend(it.catches.iter().map(|it| S(it.2)));
            to.extend(it.finally.map(S));
        }
        Stmt::Type(id) => to.push(Part::Type(*id)),
        Stmt::Labeled(_, body) => to.push(S(*body)),
        Stmt::Parts(exprs, stmts) => {
            to.extend(exprs.iter().copied().map(E));
            to.extend(stmts.iter().copied().map(S));
        }
    }
}
