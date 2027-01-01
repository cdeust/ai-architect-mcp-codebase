//! Whether a statement can complete normally (JLS §14.22). Two rules read it: the scope of a pattern variable after
//! `if (!(o instanceof T t)) return;` (JLS §6.3.2.2), and the shape of a lambda block (JLS §15.27.2).
use super::{Arm, Expr, ExprId, Gives, Stmt, StmtId, Unit};

/// A `break` or a `continue` that no statement read so far takes.
#[derive(Debug)]
struct Jump<'u> {
    is_continue: bool,
    label: Option<&'u str>,
    /// A `finally` that does not complete comes in its place. It goes nowhere, and is still a reachable `break` of the loop
    /// that it names: no pattern variable of the condition is in scope after that loop (JLS §6.3.2.3).
    is_stopped: bool,
}

/// The jumps out of a statement, each once in the order of the text. Every statement is read once: one that asked again what
/// is inside it at each level of a nest would take 2^levels steps.
#[derive(Debug, Default)]
struct Jumps<'u> {
    all: Vec<Jump<'u>>,
    /// The question is which `break` is reachable. `javac` 21 then goes on after a `break` as if it were no jump, and ends no
    /// statement by one: what follows `while (true) { break; }` is not reached (found with it on 48 statements; JLS
    /// §14.22 says the contrary).
    for_breaks: bool,
}

impl<'u> Jumps<'u> {
    /// Takes those since `start` that name this statement, and says whether one comes to it.
    fn take(&mut self, start: usize, names: impl Fn(&Jump<'u>) -> bool) -> bool {
        let since = self.all.split_off(start);
        let (taken, left): (Vec<_>, Vec<_>) = since.into_iter().partition(names);
        self.all.extend(left);
        let mut taken = taken.iter().filter(|it| !it.is_stopped);
        taken.any(|it| it.is_continue || !self.for_breaks)
    }
}

impl Unit {
    pub(crate) fn completes(&self, id: StmtId) -> bool {
        self.ends(id, None, &mut Jumps::default())
    }

    /// Whether the statement can complete normally. `name`: the label right before it, which a
    /// `continue` may give to a loop (JLS §14.16). `jumps`: gets those that leave it.
    fn ends<'u>(&'u self, id: StmtId, name: Option<&'u str>, jumps: &mut Jumps<'u>) -> bool {
        let start = jumps.all.len();
        match self.stmt(id) {
            Stmt::Return(_) | Stmt::Yield(_) | Stmt::Throw(_) => false,
            it @ (Stmt::Break(label) | Stmt::Continue(label)) => {
                let label = label.as_deref();
                let is_continue = matches!(it, Stmt::Continue(_));
                jumps.all.push(Jump {
                    is_continue,
                    label,
                    is_stopped: false,
                });
                jumps.for_breaks && !is_continue
            }
            Stmt::Block(list) | Stmt::Parts(_, list) => self.end(list, jumps),
            Stmt::Labeled(label, body) => {
                let label = &**label;
                let ends = self.ends(*body, Some(label), jumps);
                jumps.take(start, |it| !it.is_continue && it.label == Some(label)) || ends
            }
            Stmt::If(_, then, Some(other)) => {
                let ends = self.ends(*then, None, jumps);
                self.ends(*other, None, jumps) || ends
            }
            Stmt::If(_, then, None) => {
                self.ends(*then, None, jumps);
                true
            }
            Stmt::While(condition, body) => {
                self.loop_ends(*body, name, jumps).1 || !self.is_true(*condition)
            }
            // The one loop whose end asks for that of its body.
            Stmt::DoWhile(body, condition) => {
                let (again, left) = self.loop_ends(*body, name, jumps);
                left || again && !self.is_true(*condition)
            }
            Stmt::For(it) => {
                let left = self.loop_ends(it.body, name, jumps).1;
                left || it.condition.is_some_and(|it| !self.is_true(it))
            }
            Stmt::ForEach(it) => {
                self.loop_ends(it.body, name, jumps);
                true
            }
            Stmt::Try(it) => {
                let mut ends = self.ends(it.body, None, jumps);
                for (.., block) in &it.catches {
                    ends |= self.ends(*block, None, jumps);
                }
                let Some(block) = it.finally else {
                    return ends;
                };
                let inside = jumps.all.len();
                let is_passed = self.ends(block, None, jumps);
                if !is_passed {
                    // What it throws or returns comes in place of each jump out of the blocks before it.
                    let before = jumps.all[start..inside].iter_mut();
                    before.for_each(|it| it.is_stopped = true);
                }
                ends && is_passed
            }
            Stmt::Expr(id) => match self.expr(*id) {
                Expr::Switch(it) => self.switch_ends(&it.arms, jumps),
                _ => true,
            },
            Stmt::Local(..) | Stmt::Type(_) => true,
        }
    }

    /// Whether a list of statements completes: what follows one that does not is in no program.
    fn end<'u>(&'u self, list: &[StmtId], jumps: &mut Jumps<'u>) -> bool {
        list.iter().all(|it| self.ends(*it, None, jumps))
    }

    /// Whether the body of a loop comes to its condition, by its end or by a `continue`, and whether a `break` leaves the
    /// loop.
    fn loop_ends<'u>(
        &'u self,
        body: StmtId,
        name: Option<&'u str>,
        jumps: &mut Jumps<'u>,
    ) -> (bool, bool) {
        let start = jumps.all.len();
        let ends = self.ends(body, None, jumps);
        let again = jumps.take(start, |it| {
            it.is_continue && (it.label.is_none() || it.label == name)
        });
        let left = jumps.take(start, |it| !it.is_continue && it.label.is_none());
        (ends || again, left)
    }

    fn switch_ends<'u>(&'u self, arms: &'u [Arm], jumps: &mut Jumps<'u>) -> bool {
        let start = jumps.all.len();
        let ends: Vec<bool> = arms.iter().map(|it| self.end(&it.body, jumps)).collect();
        let left = jumps.take(start, |it| !it.is_continue && it.label.is_none());
        let mut arms = arms.iter().zip(ends).peekable();
        // The body of an arrow ends with a `break` that no one writes.
        let passes = |it: &(&Arm, bool)| it.1 && !(it.0.arrow && jumps.for_breaks);
        let (mut has_default, mut ends) = (false, arms.peek().is_none());
        while let Some(it) = arms.next() {
            has_default |= it.0.is_default;
            ends |= passes(&it) && (it.0.arrow || arms.peek().is_none());
        }
        left || ends || !has_default
    }

    fn is_true(&self, id: ExprId) -> bool {
        matches!(self.expr(id), Expr::True)
    }

    /// Whether a `break` in the body of a loop leaves it. `label`: that of the loop (JLS §14.15).
    pub(crate) fn leaves(&self, body: StmtId, label: Option<&str>) -> bool {
        let breaks = self.breaks_of(body);
        breaks.iter().any(|it| it.is_none() || *it == label)
    }

    /// Whether a `break` in the statement with this label leaves it.
    pub(crate) fn breaks_to(&self, body: StmtId, label: &str) -> bool {
        self.breaks_of(body).contains(&Some(label))
    }

    fn breaks_of(&self, id: StmtId) -> Vec<Option<&str>> {
        let mut jumps = Jumps {
            for_breaks: true,
            ..Jumps::default()
        };
        self.ends(id, None, &mut jumps);
        let breaks = jumps.all.iter().filter(|it| !it.is_continue);
        breaks.map(|it| it.label).collect()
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
