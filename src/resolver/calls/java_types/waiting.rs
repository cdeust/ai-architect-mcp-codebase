//! The arguments of a call that are read after the others: the lambdas and the method references (JLS §18.5.2.2).
use super::fuel;
use super::relate::{Phase, Relation};
use super::select::Opened;
use super::types::Ty;
use super::world::World;
use std::collections::VecDeque;

/// Those of one parameter together: a call passes a hundred thousand of them to one `T...`, and what they wait for is the
/// same.
struct Group {
    param: usize,
    /// The parameters of the function type; none for what has no function type.
    needs: Option<Vec<Ty>>,
    args: VecDeque<usize>,
}

/// By parameter, which is the order of the arguments.
#[derive(Default)]
pub(super) struct Waiting(Vec<Group>);

impl Waiting {
    /// The arguments come in their order.
    pub(super) fn push(&mut self, world: &World, open: &Opened, (arg, phase): (usize, Phase)) {
        let param = open.param_index(arg, phase);
        match self.0.last_mut().filter(|it| it.param == param) {
            Some(group) => group.args.push_back(arg),
            None => self.0.push(Group {
                param,
                needs: world.function(&open.param(arg, phase)).map(|it| it.params),
                args: VecDeque::from([arg]),
            }),
        }
    }

    /// The first argument whose function type has no parameter left open, or else the first.
    pub(super) fn next(&mut self, relation: &Relation) -> Option<usize> {
        let is_open = |ty: &Ty| relation.applied(ty).any(&|it| *it == Ty::Free);
        let is_ready = |it: &Group| {
            let needs = it.needs.iter().flatten();
            !fuel::spend(1) || !needs.take_while(|_| fuel::spend(1)).any(is_open)
        };
        let index = self.0.iter().position(is_ready).unwrap_or(0);
        let group = self.0.get_mut(index)?;
        let next = group.args.pop_front();
        if group.args.is_empty() {
            self.0.remove(index);
        }
        next
    }
}
