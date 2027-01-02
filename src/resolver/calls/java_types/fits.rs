//! Whether an argument suits a parameter (JLS §15.12.2.1 to §15.12.2.4).
use super::functions::Function;
use super::relate::{is_wildcard, sure, Fit, Phase, Relation};
use super::select::Arg;
use super::types::Ty;
use super::walk::{Mixed, Value, Walk};
use crate::java_unit::Gives;

impl Walk<'_, '_> {
    pub(super) fn arg_fits(
        &self,
        relation: &mut Relation,
        arg: &Arg,
        (to, phase): (&Ty, Phase),
    ) -> Fit {
        match arg {
            Arg::Value(value) => {
                relation.is_poly = value.poly;
                let fit = relation.converts(&value.ty, to, phase);
                relation.is_poly = false;
                self.said(value, to, fit).min(untied(relation, value, to))
            }
            Arg::Lambda {
                written,
                gives,
                types,
            } => match self.function_or(to) {
                Ok(function) => {
                    let mut shape = lambda_fits(written.gives, written.params.len(), &function);
                    for (own, param) in types.iter().flatten().zip(&function.params) {
                        shape = shape.min(takes(relation, (own, param), to));
                    }
                    let Some(value) = gives.as_ref().filter(|_| !function.result.is_void()) else {
                        return shape;
                    };
                    relation.is_poly = true;
                    let fit = relation.converts(&value.ty, &function.result, Phase::Loose);
                    relation.is_poly = false;
                    let fit = self.said(value, &function.result, fit);
                    shape.min(fit.min(untied(relation, value, &function.result)))
                }
                Err(fit) => fit,
            },
            Arg::Ref(shape) => match self.function_or(to) {
                Ok(function) => shape.fits(relation, &function),
                Err(fit) => fit,
            },
        }
    }

    /// What `fit`, found of the type of a value, says of the value. When it is one of several, each has to fit `to`: a type
    /// above their least upper bound is above each of them, but a number may convert where its box does not, and each
    /// bounds a type parameter by its own type.
    fn said(&self, value: &Value, to: &Ty, fit: Fit) -> Fit {
        let is_number = |it: &Ty| Relation::new(self.world).unboxed(it).is_some();
        if !value.sure {
            return Fit::Maybe;
        }
        if value.mixed >= Mixed::Joined && (is_number(to) || is_number(&value.ty)) {
            fit.min(Fit::Maybe)
        } else if !value.is_one_for(to) {
            Fit::Maybe
        } else {
            fit
        }
    }

    /// The function type of a parameter, or how well a lambda fits a parameter that has none.
    fn function_or(&self, to: &Ty) -> Result<Function, Fit> {
        // The capture of a wildcard is no function type, whatever its bound is (JLS §5.1.10, §9.9).
        if is_wildcard(to) {
            return Err(Fit::No);
        }
        if let Some(found) = self.world.function(to) {
            return Ok(found);
        }
        Err(match to {
            // JLS §15.12.2.1: a type parameter of the method accepts any lambda.
            Ty::Infer(_) => Fit::Yes,
            Ty::Class(id, _) => sure(!self.world.ancestry(*id).outside.is_empty()).min(Fit::Maybe),
            Ty::Prim(_) | Ty::Array(_) => Fit::No,
            _ => Fit::Maybe,
        })
    }
}

/// What `value` may be for `to`, when it is a generic call whose open type parameters are not free: to what `to` makes of
/// them, the bounds and the other places of each are not compared here.
fn untied(relation: &Relation, value: &Value, to: &Ty) -> Fit {
    if value.tied && !relation.is_any_of_its_class(to) {
        Fit::Maybe
    } else {
        Fit::Yes
    }
}

/// What is found of a candidate, when its variables are settled too.
pub(super) fn settled(relation: &Relation, fit: Fit) -> Fit {
    if fit == Fit::Yes && !relation.is_settled() {
        Fit::Maybe
    } else {
        fit
    }
}

/// Whether a lambda can write `own` for a parameter of this type: it has to be the same (JLS §15.27.3). A wildcard in the
/// type `of` the function leaves it a choice (§18.5.3), but no primitive type is one.
fn takes(relation: &mut Relation, (own, param): (&Ty, &Ty), of: &Ty) -> Fit {
    let fit = relation.same(own, param);
    let is_prim = matches!(own, Ty::Prim(_));
    let has_choice = of.parts().iter().any(is_wildcard);
    if has_choice && !is_prim {
        fit.max(Fit::Maybe)
    } else {
        fit
    }
}

/// Whether the shape of a lambda suits a function type (JLS §15.12.2.1).
fn lambda_fits(gives: Gives, params: usize, function: &Function) -> Fit {
    let result = if function.result.is_void() {
        gives.nothing
    } else {
        gives.value
    };
    let fit = sure(result);
    sure(function.params.len() == params).min(if gives.is_open {
        fit.max(Fit::Maybe)
    } else {
        fit
    })
}
