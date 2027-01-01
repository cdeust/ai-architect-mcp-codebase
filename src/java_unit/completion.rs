//! Whether a statement can complete normally (JLS §14.22). Two rules read it: the scope of a pattern variable after
//! `if (!(o instanceof T t)) return;` (JLS §6.3.2.2), and the shape of a lambda block (JLS §15.27.2).
use super::{Arm, Expr, ExprId, Gives, Stmt, StmtId, Unit};

impl Unit {
    pub(crate) fn completes(&self, id: StmtId) -> bool {
        match self.stmt(id) {
            Stmt::Return(_) | Stmt::Yield(_) | Stmt::Throw(_) | Stmt::Break(_) | Stmt::Continue => {
                false
            }
            Stmt::Block(list) | Stmt::Parts(_, list) => list.iter().all(|it| self.completes(*it)),
            Stmt::Labeled(label, body) => self.completes(*body) || self.breaks_to(*body, label),
            Stmt::If(_, then, Some(other)) => self.completes(*then) || self.completes(*other),
            Stmt::While(condition, body) => !self.is_true(*condition) || self.leaves(*body, None),
            Stmt::DoWhile(body, condition) => {
                !self.is_true(*condition) && self.completes(*body) || self.leaves(*body, None)
            }
            Stmt::For(it) => {
                it.condition.is_some_and(|it| !self.is_true(it)) || self.leaves(it.body, None)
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
        let breaks = |arm: &Arm| arm.body.iter().any(|it| self.leaves(*it, None));
        // Each arm is asked once: twice at each level of a nest would be 2^levels.
        let Some((last, before)) = arms.split_last() else {
            return true;
        };
        !arms.iter().any(|it| it.is_default)
            || arms.iter().any(breaks)
            || ends(last)
            || before.iter().any(|it| it.arrow && ends(it))
    }

    fn is_true(&self, id: ExprId) -> bool {
        matches!(self.expr(id), Expr::True)
    }

    /// Whether a `break` in the body of a loop or of a switch leaves it. `label`: that of the loop (JLS §14.15).
    pub(crate) fn leaves(&self, body: StmtId, label: Option<&str>) -> bool {
        self.has_break(body, (label, false))
    }

    /// Whether a `break` in the statement with this label leaves it.
    pub(crate) fn breaks_to(&self, body: StmtId, label: &str) -> bool {
        self.has_break(body, (Some(label), true))
    }

    /// Whether `id` holds a `break` with this label, or one without any that no loop and no switch in `id` takes.
    /// `nested`: `id` is in one that does.
    fn has_break(&self, id: StmtId, (label, nested): (Option<&str>, bool)) -> bool {
        let breaks = |id: StmtId, nested: bool| self.has_break(id, (label, nested));
        match self.stmt(id) {
            Stmt::Break(Some(it)) => Some(&**it) == label,
            Stmt::Break(None) => !nested,
            Stmt::Block(list) | Stmt::Parts(_, list) => list.iter().any(|it| breaks(*it, nested)),
            Stmt::Labeled(_, body) => breaks(*body, nested),
            Stmt::If(_, then, other) => {
                breaks(*then, nested) || other.is_some_and(|it| breaks(it, nested))
            }
            Stmt::While(_, body) | Stmt::DoWhile(body, _) => breaks(*body, true),
            Stmt::For(it) => breaks(it.body, true),
            Stmt::ForEach(it) => breaks(it.body, true),
            Stmt::Try(it) => {
                breaks(it.body, nested)
                    || it.catches.iter().any(|it| breaks(it.2, nested))
                    || it.finally.is_some_and(|it| breaks(it, nested))
            }
            Stmt::Expr(id) => match self.expr(*id) {
                Expr::Switch(it) => {
                    let mut body = it.arms.iter().flat_map(|it| &it.body);
                    body.any(|it| breaks(*it, true))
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
            Stmt::While(_, body) | Stmt::DoWhile(body, _) | Stmt::Labeled(_, body) => {
                self.returns(*body, gives);
            }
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
