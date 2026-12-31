//! Whether a statement can complete normally (JLS §14.22). Two rules read it: the scope of a pattern variable after
//! `if (!(o instanceof T t)) return;` (JLS §6.3.2.2), and the shape of a lambda block (JLS §15.27.2).
use super::{Arm, Expr, ExprId, Gives, Stmt, StmtId, Unit};

impl Unit {
    pub(crate) fn completes(&self, id: StmtId) -> bool {
        match self.stmt(id) {
            Stmt::Return(_)
            | Stmt::Yield(_)
            | Stmt::Throw(_)
            | Stmt::Break { .. }
            | Stmt::Continue => false,
            Stmt::Block(list) => list.iter().all(|it| self.completes(*it)),
            Stmt::Parts(_, list) => {
                list.iter().all(|it| self.completes(*it))
                    || list.iter().any(|it| self.breaks(*it, true))
            }
            Stmt::If(_, then, Some(other)) => self.completes(*then) || self.completes(*other),
            Stmt::While(condition, body) => !self.is_true(*condition) || self.breaks(*body, false),
            Stmt::DoWhile(body, condition) => {
                !self.is_true(*condition) && self.completes(*body) || self.breaks(*body, false)
            }
            Stmt::For(it) => {
                it.condition.is_some_and(|it| !self.is_true(it)) || self.breaks(it.body, false)
            }
            Stmt::Try(it) => {
                it.finally.is_none_or(|it| self.completes(it))
                    && (self.completes(it.body) || it.catches.iter().any(|it| self.completes(it.2)))
            }
            Stmt::Expr(id) => match self.expr(*id) {
                Expr::Switch(it) => self.switch_completes(&it.arms),
                _ => true,
            },
            Stmt::Local(..) | Stmt::If(..) | Stmt::ForEach(_) | Stmt::Type(_) => true,
        }
    }

    fn switch_completes(&self, arms: &[Arm]) -> bool {
        let ends = |arm: &Arm| arm.body.iter().all(|it| self.completes(*it));
        let breaks = |arm: &Arm| arm.body.iter().any(|it| self.breaks(*it, false));
        !arms.iter().any(|it| it.is_default)
            || arms.iter().any(breaks)
            || arms.last().is_none_or(ends)
            || arms.iter().any(|it| it.arrow && ends(it))
    }

    fn is_true(&self, id: ExprId) -> bool {
        matches!(self.expr(id), Expr::True)
    }

    /// Whether a `break` inside `id` leaves the statement around it. `nested`: `id` is in a loop or a switch of its own, so
    /// that only a labeled one does.
    fn breaks(&self, id: StmtId, nested: bool) -> bool {
        match self.stmt(id) {
            Stmt::Break { labeled } => *labeled || !nested,
            Stmt::Block(list) | Stmt::Parts(_, list) => {
                list.iter().any(|it| self.breaks(*it, nested))
            }
            Stmt::If(_, then, other) => {
                self.breaks(*then, nested) || other.is_some_and(|it| self.breaks(it, nested))
            }
            Stmt::While(_, body) | Stmt::DoWhile(body, _) => self.breaks(*body, true),
            Stmt::For(it) => self.breaks(it.body, true),
            Stmt::ForEach(it) => self.breaks(it.body, true),
            Stmt::Try(it) => {
                self.breaks(it.body, nested)
                    || it.catches.iter().any(|it| self.breaks(it.2, nested))
                    || it.finally.is_some_and(|it| self.breaks(it, nested))
            }
            Stmt::Expr(id) => match self.expr(*id) {
                Expr::Switch(it) => {
                    let mut body = it.arms.iter().flat_map(|it| &it.body);
                    body.any(|it| self.breaks(*it, true))
                }
                _ => false,
            },
            _ => false,
        }
    }

    /// The shape of a lambda block.
    pub(super) fn block_gives(&self, id: StmtId) -> Gives {
        let mut gives = Gives {
            value: false,
            nothing: self.completes(id),
        };
        self.returns(id, &mut gives);
        // `() -> { throw new X(); }` fits both shapes.
        if !gives.value && !gives.nothing {
            gives = Gives {
                value: true,
                nothing: true,
            };
        }
        gives
    }

    fn returns(&self, id: StmtId, gives: &mut Gives) {
        match self.stmt(id) {
            Stmt::Return(Some(_)) => gives.value = true,
            Stmt::Return(None) => gives.nothing = true,
            Stmt::Block(list) | Stmt::Parts(_, list) => {
                list.iter().for_each(|it| self.returns(*it, gives));
            }
            Stmt::If(_, then, other) => {
                self.returns(*then, gives);
                other.iter().for_each(|it| self.returns(*it, gives));
            }
            Stmt::While(_, body) | Stmt::DoWhile(body, _) => self.returns(*body, gives),
            Stmt::For(it) => self.returns(it.body, gives),
            Stmt::ForEach(it) => self.returns(it.body, gives),
            Stmt::Try(it) => {
                self.returns(it.body, gives);
                it.catches.iter().for_each(|it| self.returns(it.2, gives));
                it.finally.iter().for_each(|it| self.returns(*it, gives));
            }
            Stmt::Expr(id) => {
                if let Expr::Switch(it) = self.expr(*id) {
                    let body = it.arms.iter().flat_map(|it| &it.body);
                    body.for_each(|it| self.returns(*it, gives));
                }
            }
            _ => {}
        }
    }
}
