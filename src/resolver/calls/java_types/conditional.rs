//! The type of an expression that gives one of several values (JLS §15.25, §15.28.1).
use super::relate::Relation;
use super::types::{promoted, Ty};
use super::walk::{Value, Walk};
use crate::java_unit::{Expr, ExprId, Prim, TypeRef};

/// What is known of an operand as a constant of type `int`, which can take the type of a narrower operand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Constant {
    /// From 0 to 127: a value of every numeric type.
    Small,
    /// The opposite of one: no value of `char`.
    Negative,
    /// Another literal, whose value the graph does not hold.
    Literal,
    /// A name, or an operation: a constant only if each part of it is one.
    Perhaps,
    No,
}

/// One of the values, with what it is as a constant.
pub(super) type Operand = (Value, Constant);

impl<'a> Walk<'_, 'a> {
    pub(super) fn operand(&mut self, id: ExprId, want: Option<&Ty>) -> Operand {
        let value = self.eval(id, want);
        let constant = match self.unit.expr(id) {
            Expr::Small => Constant::Small,
            Expr::Unary(it) if *self.unit.expr(*it) == Expr::Small => Constant::Negative,
            Expr::Typed(TypeRef::Prim(_)) => Constant::Literal,
            Expr::Name(_)
            | Expr::Field(..)
            | Expr::Unary(_)
            | Expr::Binary(..)
            | Expr::Cast(..)
            | Expr::Conditional(..) => Constant::Perhaps,
            _ => Constant::No,
        };
        let is_int = value.ty == Ty::INT;
        (value, if is_int { constant } else { Constant::No })
    }

    /// Nothing when no value has a type: each of them is `null`, or there is none.
    pub(super) fn joined(&self, mut values: Vec<Operand>) -> Option<Value> {
        let count = values.len();
        values.retain(|it| it.0.ty != Ty::Null);
        let has_null = values.len() < count;
        let sure = values.iter().all(|it| it.0.sure);
        let poly = values.iter().any(|it| it.0.poly);
        let (mut ty, is_known) = match values.len() {
            0 => return None,
            1 => (values.pop()?.0.ty, true),
            _ => self.unified(&values),
        };
        if let (Ty::Prim(prim), true) = (&ty, has_null) {
            ty = Relation::new(self.world).boxed(*prim);
        }
        Some(Value {
            ty,
            sure: sure && is_known,
            poly,
        })
    }

    /// The type of two values or more, and whether a compiler can find no other.
    fn unified(&self, values: &[Operand]) -> (Ty, bool) {
        let first = &values[0].0.ty;
        if values.iter().all(|it| it.0.ty == *first) {
            return (first.clone(), true);
        }
        let relation = Relation::new(self.world);
        let prims = values
            .iter()
            .filter_map(|(it, constant)| Some((relation.unboxed(&it.ty)?, *constant)));
        let prims: Vec<(Prim, Constant)> = prims.collect();
        if prims.len() == values.len() {
            let (prim, sure) = numeric(&prims);
            return (Ty::Prim(prim), sure);
        }
        let known = values
            .iter()
            .map(|it| &it.0.ty)
            .filter(|it| **it != Ty::Free);
        let boxed: Vec<Ty> = known
            .map(|it| match it {
                Ty::Prim(prim) => relation.boxed(*prim),
                it => it.clone(),
            })
            .collect();
        (self.world.least_upper(&boxed), true)
    }
}

/// JLS §15.28.1, which says of any number of values what the tables of §15.25 say of two.
fn numeric(all: &[(Prim, Constant)]) -> (Prim, bool) {
    let wide = [Prim::Double, Prim::Float, Prim::Long, Prim::Boolean];
    if !all.iter().any(|it| wide.contains(&it.0)) {
        for narrow in [Prim::Char, Prim::Short, Prim::Byte] {
            if !all.iter().any(|it| it.0 == narrow) {
                continue;
            }
            let others = all.iter().filter(|it| !fits(it.0, narrow));
            let kinds: Vec<Constant> = others.map(|it| it.1).collect();
            if kinds.iter().all(|it| is_value_of(*it, narrow)) {
                return (narrow, true);
            }
            let never = |it: &Constant| *it == Constant::No || *it == Constant::Negative;
            let is_open = |it: &Constant| !never(it) || is_value_of(*it, narrow);
            if kinds.iter().all(is_open) {
                let is_literal = !kinds.contains(&Constant::Perhaps);
                return (if is_literal { narrow } else { Prim::Int }, false);
            }
        }
    }
    let prims = all.iter().map(|it| it.0);
    let widest = prims.reduce(|a, b| if a == b { a } else { promoted(a, b) });
    (widest.unwrap_or(Prim::Int), true)
}

fn fits(prim: Prim, narrow: Prim) -> bool {
    prim == narrow || (prim, narrow) == (Prim::Byte, Prim::Short)
}

fn is_value_of(constant: Constant, narrow: Prim) -> bool {
    constant == Constant::Small || constant == Constant::Negative && narrow != Prim::Char
}

#[cfg(test)]
mod tests {
    use super::*;
    use Constant::*;

    #[test]
    fn a_constant_takes_the_type_of_the_narrow_operand() {
        // Each row of the first two groups was compared with the overload that javac 21 chooses.
        assert_eq!(
            numeric(&[(Prim::Int, Small), (Prim::Char, No)]),
            (Prim::Char, true)
        );
        assert_eq!(
            numeric(&[(Prim::Int, Negative), (Prim::Byte, No)]),
            (Prim::Byte, true)
        );
        assert_eq!(
            numeric(&[(Prim::Byte, No), (Prim::Short, No)]),
            (Prim::Short, true)
        );
        assert_eq!(
            numeric(&[(Prim::Int, No), (Prim::Char, No)]),
            (Prim::Int, true)
        );
        assert_eq!(
            numeric(&[(Prim::Byte, No), (Prim::Char, No)]),
            (Prim::Int, true)
        );
        assert_eq!(
            numeric(&[(Prim::Int, Small), (Prim::Long, No)]),
            (Prim::Long, true)
        );
        // The graph does not hold the value.
        assert_eq!(
            numeric(&[(Prim::Int, Literal), (Prim::Char, No)]),
            (Prim::Char, false)
        );
        assert_eq!(
            numeric(&[(Prim::Int, Perhaps), (Prim::Char, No)]),
            (Prim::Int, false)
        );
    }
}
