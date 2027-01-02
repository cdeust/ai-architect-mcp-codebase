//! The type of each expression (JLS §15).
use super::fuel;
use super::functions::Function;
use super::members::Asked;
use super::paths::{Path, ROOT};
use super::relate::Relation;
use super::types::{promoted, ClassId, Ty};
use super::walk::{Mixed, Value, Walk};
use crate::java_unit::{Expr, ExprId, Op, Prim, TypeRef};
use std::sync::Arc;

/// What stands before a dot (JLS §6.5.2): a value, a type, or the beginning of a full name.
pub(super) enum Head {
    Value(Value),
    Type(Ty),
    Package(Path),
}

/// The value of an expression that takes the type of its target (JLS §15.27.3, §15.13.2). Not every type is one: `Object`
/// takes no lambda.
fn target(want: Option<&Ty>) -> Value {
    let unread = || Value {
        sure: false,
        mixed: Mixed::Yes,
        ..Value::unknown()
    };
    want.map_or_else(unread, |it| Value::of(it.clone()))
}

impl<'a> Walk<'_, 'a> {
    /// The function type of the place that takes a lambda.
    fn wanted(&self, want: Option<&Ty>) -> Option<Function> {
        let mut function = self.world.function(want?)?;
        function.sure &= !self.is_guessed;
        Some(function)
    }

    /// The value of `id`. `want`: the type of the place that takes it, for an expression whose type depends on it.
    pub(super) fn eval(&mut self, id: ExprId, want: Option<&Ty>) -> Value {
        if !fuel::spend(1) {
            return Value::unknown();
        }
        let key = (id, self.round);
        let kept = self.quiet > 0 && want.is_none();
        if let Some(found) = self.memo.get(&key).filter(|_| kept) {
            return found.clone();
        }
        let found = self.read(id, want);
        let is_settled = self.is_settled(&found.ty);
        let found = found.doubted(is_settled);
        if kept {
            self.memo.insert(key, found.clone());
        }
        found
    }

    fn read(&mut self, id: ExprId, want: Option<&Ty>) -> Value {
        match self.unit.expr(id) {
            Expr::Typed(ty) => Value::of(self.world.resolve(ty, &self.at())),
            Expr::Small => Value::of(Ty::INT),
            Expr::True => Value::of(Ty::BOOLEAN),
            Expr::Null => Value::of(Ty::Null),
            Expr::Name(_) | Expr::Field(..) => match self.head(id) {
                Head::Value(it) => it,
                Head::Type(_) | Head::Package(_) => Value::unknown(),
            },
            Expr::This(of) => Value::of(self.this(of.as_ref())),
            Expr::Super(_) => Value::unknown(),
            Expr::Call(call) => {
                let is_used = self.statement != Some(id);
                self.call(call, want, is_used)
            }
            Expr::New(new) => self.new_object(new, want),
            Expr::NewArray(ty, inside) => {
                let ty = self.world.resolve(ty, &self.at());
                self.each(inside, Some(&ty));
                Value::of(ty)
            }
            Expr::ArrayOf(list) => self.array(list, want),
            Expr::ClassOf(ty) => Value::of(self.class_literal(ty)),
            Expr::Lambda(lambda) => {
                let function = self.wanted(want);
                self.lambda(lambda, function.as_ref());
                target(want)
            }
            Expr::MethodRef(it) => {
                let function = self.wanted(want);
                self.method_ref(it, function.as_ref());
                target(want)
            }
            Expr::Cast(ty, value) => {
                let ty = self.world.resolve(ty, &self.at());
                // JLS §15.12, §15.25: a cast gives no target to a call or to a choice, unlike an assignment. `javac` gives it
                // to a lambda and to a method reference alone.
                let want = Some(&ty).filter(|_| self.is_function(*value));
                self.eval(*value, want);
                Value::of(ty)
            }
            Expr::Conditional(condition, then, other) => {
                self.conditional((*condition, *then, *other), want)
            }
            Expr::Switch(it) => self.switch(it, want),
            Expr::MaybeTrue(it) => self.eval(*it, want),
            Expr::Grouped(it) => {
                let value = self.eval(*it, want);
                let is_number = matches!(value.ty, Ty::Prim(_));
                let mixed = value
                    .mixed
                    .max(if is_number { Mixed::Open } else { Mixed::No });
                Value { mixed, ..value }
            }
            Expr::Unread(list) => {
                self.each(list, None);
                Value::unknown()
            }
            _ => self.operation(id),
        }
    }

    /// `{a, b}`: its type is that of the variable.
    fn array(&mut self, list: &[ExprId], want: Option<&Ty>) -> Value {
        let element = match want {
            Some(Ty::Array(it)) => Some(&**it),
            _ => None,
        };
        self.each(list, element);
        target(want)
    }

    fn each(&mut self, list: &[ExprId], want: Option<&Ty>) {
        for it in list {
            self.eval(*it, want);
        }
    }

    fn operation(&mut self, id: ExprId) -> Value {
        match self.unit.expr(id) {
            Expr::Binary(Op::And | Op::Or, ..) | Expr::Not(_) | Expr::Is(..) => {
                self.condition(id);
                Value::of(Ty::BOOLEAN)
            }
            Expr::Binary(op, left, right) => {
                let left = self.eval(*left, None);
                let right = self.eval(*right, None);
                if *op == Op::Plus {
                    self.joins(&left.ty, &right.ty);
                }
                self.binary(*op, left, right)
            }
            Expr::Unary(it) => {
                let value = self.eval(*it, None);
                let prim = self.unboxed(&value.ty);
                let ty = prim.map_or(Ty::Unknown, |it| Ty::Prim(promoted(it, Prim::Int)));
                Value { ty, ..value }
            }
            Expr::Step(it) => self.eval(*it, None),
            Expr::Assign(left, right) => {
                let left = self.eval(*left, None);
                let want = Some(&left.ty).filter(|it| it.is_known());
                let right = self.eval(*right, want);
                // A string takes another object by `+=` alone.
                if left.ty == self.world.string {
                    self.joins(&left.ty, &right.ty);
                }
                left
            }
            Expr::Index(array, index) => {
                let array = self.eval(*array, None);
                self.eval(*index, None);
                let ty = match &array.ty {
                    Ty::Array(it) => self.world.opened((**it).clone()),
                    it => self.world.near(std::slice::from_ref(it)),
                };
                Value { ty, ..array }
            }
            _ => Value::unknown(),
        }
    }

    fn is_function(&self, mut id: ExprId) -> bool {
        while let Expr::Grouped(it) = self.unit.expr(id) {
            id = *it;
        }
        matches!(self.unit.expr(id), Expr::Lambda(_) | Expr::MethodRef(_))
    }

    /// A string and another object are joined by the `toString` of this one (JLS §5.1.11, §15.18.1).
    fn joins(&mut self, left: &Ty, right: &Ty) {
        let string = self.world.string.clone();
        for (one, other) in [(left, right), (right, left)] {
            if *one == string && *other != string {
                self.insert(other, "toString");
            }
        }
    }

    pub(super) fn unboxed(&self, ty: &Ty) -> Option<Prim> {
        Relation::new(self.world).unboxed(ty)
    }

    fn binary(&self, op: Op, left: Value, right: Value) -> Value {
        let mut sure = left.sure && right.sure;
        let ty = match op {
            Op::Compare | Op::And | Op::Or => Ty::BOOLEAN,
            Op::Plus if left.ty == self.world.string || right.ty == self.world.string => {
                self.world.string.clone()
            }
            Op::Shift => match self.unboxed(&left.ty) {
                Some(it) => Ty::Prim(promoted(it, Prim::Int)),
                None => Ty::Unknown,
            },
            _ => match (self.unboxed(&left.ty), self.unboxed(&right.ty)) {
                (Some(Prim::Boolean), Some(Prim::Boolean)) => Ty::BOOLEAN,
                (Some(a), Some(b)) => Ty::Prim(promoted(a, b)),
                (Some(a), None) | (None, Some(a)) if a != Prim::Boolean => {
                    // The other side is a number that was not read, seldom a string (JLS §15.18).
                    sure &= op != Op::Plus && a == Prim::Double;
                    Ty::Prim(promoted(a, Prim::Int))
                }
                _ => Ty::Unknown,
            },
        };
        Value {
            ty,
            sure,
            poly: false,
            mixed: Mixed::No,
            hides: false,
            tied: false,
        }
    }

    fn class_literal(&self, ty: &TypeRef) -> Ty {
        let of = match self.world.resolve(ty, &self.at()) {
            Ty::Prim(it) => Relation::new(self.world).boxed(it),
            it => it,
        };
        match self.world.find("java.lang.Class", self.file) {
            Some(id) => Ty::Class(id, Arc::new([of])),
            None => Ty::Unknown,
        }
    }

    /// `this`, or the instance of an enclosing class (JLS §15.8.3, §15.8.4).
    fn this(&self, of: Option<&TypeRef>) -> Ty {
        let Some(of) = of else {
            return self.world.this_type(self.class);
        };
        match self.world.resolve(of, &self.at()) {
            Ty::Class(id, _) => self.world.this_type(id),
            it => it,
        }
    }

    /// JLS §6.5.2: a name is a variable when one is in scope, else a type, else a package.
    pub(super) fn head(&mut self, id: ExprId) -> Head {
        match self.named(id) {
            Head::Value(it) => {
                let is_settled = self.is_settled(&it.ty);
                Head::Value(it.doubted(is_settled))
            }
            it => it,
        }
    }

    fn named(&mut self, id: ExprId) -> Head {
        match self.unit.expr(id) {
            Expr::Name(name) => {
                let found = self.variable(name);
                if let Some(value) = found.as_ref().filter(|it| it.sure || it.ty.is_known()) {
                    return Head::Value(value.clone());
                }
                if let Some(ty) = self.world.simple(name, &self.at()) {
                    // A supertype that no source shows may declare a variable of this name, and then hides the type.
                    return Head::Type(ty);
                }
                match found {
                    // The same holds of a package: `com.acme.shop.Cart` in full in a class of an unread supertype.
                    Some(value) if !self.world.paths.starts_a_package(name) => Head::Value(value),
                    _ => Head::Package(self.world.paths.under(ROOT, name)),
                }
            }
            Expr::Field(on, name) => match self.head(*on) {
                Head::Value(value) => {
                    let value = self.standalone(value);
                    let asked = match self.unit.expr(*on) {
                        Expr::Super(_) => Asked::of_itself(name, self.class),
                        _ => Asked::of_value(name, self.class),
                    };
                    Head::Value(self.field_of(&value, asked))
                }
                Head::Type(ty) => self.static_member(&ty, name),
                Head::Package(package) => {
                    let full = self.world.paths.under(package, name);
                    match self.world.find_at(full, self.file) {
                        Some(id) => Head::Type(Ty::plain(id)),
                        None => Head::Package(full),
                    }
                }
            },
            Expr::Super(of) => Head::Value(Value::of(self.super_type(of.as_ref()))),
            _ => Head::Value(self.eval(id, None)),
        }
    }

    /// `super` as the receiver of a member; `of`: the type written before it.
    pub(super) fn super_type(&self, of: Option<&TypeRef>) -> Ty {
        let Some(of) = of else {
            return self.world.superclass(self.class);
        };
        let named = self.world.resolve(of, &self.at());
        match &named {
            // JLS §15.12.1: `Interface.super.m()` names a direct superinterface, `Class.super.m()` an enclosing class.
            Ty::Class(id, _) if self.encloses(*id) => self.world.superclass(*id),
            _ => named,
        }
    }

    fn encloses(&self, id: ClassId) -> bool {
        let mut at = Some(self.class);
        while let Some(class) = at {
            if class == id {
                return true;
            }
            at = self.world.parent(class);
        }
        false
    }

    fn field_of(&self, on: &Value, asked: Asked) -> Value {
        let ty = match &on.ty {
            Ty::Array(_) if asked.name == "length" => Ty::INT,
            Ty::Class(id, args) => match self.world.field(*id, args, asked) {
                Some(found) => {
                    let ty = self.localized(self.world.opened(found.ty));
                    return Value::of(ty).doubted(on.sure && found.sure);
                }
                None => self.world.near(&self.world.ancestry(*id).outside),
            },
            Ty::Var(var) => {
                let bounds = self.world.held_bounds(*var);
                let each = bounds.iter().take_while(|_| fuel::spend(1));
                let each = each.cloned().map(|ty| Value { ty, ..on.clone() });
                let mut each = each.map(|it| self.field_of(&it, asked));
                return each
                    .find(|it| it.ty.is_known())
                    .unwrap_or_else(Value::unknown);
            }
            it => self.world.near(std::slice::from_ref(it)),
        };
        Value {
            ty,
            sure: on.sure,
            poly: false,
            mixed: Mixed::No,
            hides: false,
            tied: false,
        }
    }

    fn static_member(&self, ty: &Ty, name: &str) -> Head {
        match ty {
            Ty::Class(id, args) => {
                let asked = Asked::of_value(name, self.class);
                if let Some(found) = self.world.field(*id, args, asked) {
                    // The type of the field says nothing of another copy of the class that has it.
                    let sure = found.sure && self.is_settled(ty);
                    return Head::Value(Value::of(self.world.opened(found.ty)).doubted(sure));
                }
                match self.world.member_type(*id, name) {
                    Some(id) => Head::Type(Ty::plain(id)),
                    None => Head::Value(Value::unknown()),
                }
            }
            Ty::Outside(outer, _) => {
                // By convention alone (JLS §6.1), and neither reading proves anything.
                if name.starts_with(char::is_uppercase) && name.contains(char::is_lowercase) {
                    Head::Type(Ty::outside(self.world.paths.under(*outer, name)))
                } else {
                    // A constant of a type is most often one of its instances.
                    Head::Value(Value::of(ty.clone()).doubted(false))
                }
            }
            _ => Head::Value(Value::unknown()),
        }
    }

    /// A type as this place can read it: a variable of a class or of a method that does not enclose the place stands
    /// for an argument that was not followed.
    pub(super) fn localized(&self, ty: Ty) -> Ty {
        let foreign = |it: &Ty| match it {
            Ty::Var(var) => !self.encloses(var.class),
            _ => false,
        };
        if !ty.any(&foreign) {
            return ty;
        }
        ty.map(&|it| foreign(it).then_some(Ty::Unknown))
    }
}
