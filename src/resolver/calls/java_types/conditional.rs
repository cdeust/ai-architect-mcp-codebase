//! The type of an expression that gives one of several values (JLS §15.25, §15.28.1).
use super::relate::{is_wildcard, Fit, Relation};
use super::types::{promoted, Ty};
use super::walk::{Mixed, Value, Walk};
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

    /// The value of a conditional. Nothing when none of the two has a type: each of them is `null`.
    pub(super) fn joined(&self, values: Vec<Operand>) -> Option<Value> {
        let value = self.given(values)?;
        // Of two numbers it is one, whatever the target (JLS §15.25.2).
        let mixed = match value.ty {
            Ty::Prim(_) => Mixed::Open,
            _ => value.mixed,
        };
        Some(Value { mixed, ..value })
    }

    /// The values of a `switch`, or those that a lambda returns. Unlike those of a conditional, each has to fit the target by
    /// itself even when all are numbers (JLS §15.28.1, §15.27.3).
    pub(super) fn given(&self, mut values: Vec<Operand>) -> Option<Value> {
        let count = values.len();
        values.retain(|it| it.0.ty != Ty::Null);
        let has_null = values.len() < count;
        let (mut ty, is_known) = match values.as_slice() {
            [] => return has_null.then(|| Value::of(Ty::Null)),
            [one] => (one.0.ty.clone(), true),
            _ => self.unified(&values),
        };
        let mut relation = Relation::new(self.world);
        let boxed = relation.unboxed(&ty).filter(|_| has_null);
        if let Some(prim) = boxed {
            ty = relation.boxed(prim);
        }
        // Each value is captured by itself, and two captures of one wildcard are two types (JLS §5.1.10).
        let is_captured = values.len() > 1 && ty.parts().iter().any(is_wildcard);
        let mut differs = |it: &Ty| match relation.same(it, &ty) {
            _ if is_captured => Mixed::Yes,
            _ if *it == ty => Mixed::No,
            Fit::Yes => Mixed::Open,
            _ => Mixed::Yes,
        };
        let each = values.iter().map(|it| it.0.mixed.max(differs(&it.0.ty)));
        let mixed = match boxed {
            Some(_) => Mixed::Yes,
            None => each.max().unwrap_or(Mixed::No),
        };
        // A raw type converts to one that another of the values does not fit (JLS §5.1.9), and so does one left open.
        let is_raw = matches!(&ty, Ty::Class(id, args) if self.world.is_raw(*id, args));
        let is_loose = is_raw || ty.any(&|it| *it == Ty::Free);
        let is_known = is_known && !(is_loose && mixed != Mixed::No);
        Some(Value {
            sure: is_known && values.iter().all(|it| it.0.sure),
            poly: values.iter().any(|it| it.0.poly),
            mixed,
            tied: values.iter().any(|it| it.0.tied),
            hides: values.iter().any(|it| it.0.hides),
            ty,
        })
    }

    /// The value where no target fixes the type arguments that are left open (JLS §18.5.2.1): each of them is `Object`, or
    /// what its bounds say, which is not read here.
    pub(super) fn standalone(&self, value: Value) -> Value {
        let hides = value.hides;
        let value = value.doubted(!hides);
        let is_open = |it: &Ty| *it == Ty::Free;
        if !value.ty.any(&is_open) {
            // Another of its values may have left open what this type says.
            let is_one = !value.poly || matches!(value.mixed, Mixed::No | Mixed::Joined);
            return value.doubted(is_one);
        }
        let object = |it: &Ty| is_open(it).then(|| self.world.object.clone());
        let ty = value.ty.map(&object);
        Value { ty, ..value }.doubted(false)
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
        // A number and a truth value have only a supertype of their boxes in common (JLS §15.25).
        let truths = prims.iter().filter(|it| it.0 == Prim::Boolean).count();
        if prims.len() == values.len() && (truths == 0 || truths == prims.len()) {
            let (prim, sure) = numeric(&prims);
            // The result of a generic method counts by the type that the method declares (JLS §15.25).
            let is_generic = values.iter().any(|it| it.0.poly);
            return (Ty::Prim(prim), sure && !is_generic);
        }
        let is_free = |it: &&Operand| it.0.ty == Ty::Free;
        let known = values.iter().filter(|it| !is_free(it)).map(|it| &it.0.ty);
        let boxed: Vec<Ty> = known
            .map(|it| match it {
                Ty::Prim(prim) => relation.boxed(*prim),
                it => it.clone(),
            })
            .collect();
        // Without a target, an open one is `Object`, and so are they all.
        let is_known = !values.iter().any(|it| is_free(&it));
        (self.world.least_upper(&boxed), is_known)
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
