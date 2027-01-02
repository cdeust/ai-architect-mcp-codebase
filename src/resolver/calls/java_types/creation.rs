//! Instance creations, and the calls between constructors (JLS §15.9, §8.8.7).
use super::access::Through;
use super::admission::{of_default_constructor, of_outside};
use super::calls::{Passed, Receiver};
use super::members::Asked;
use super::select::Written;
use super::types::{ClassId, MethodId, Ty};
use super::walk::{Target, Value, Walk};
use crate::java_unit::{Call, Expr, ExprId, New, CONSTRUCTOR};

impl<'a> Walk<'_, 'a> {
    /// `this(..)` and `super(..)`.
    pub(super) fn explicit_constructor(&self, on: ExprId) -> Receiver {
        if !matches!(self.unit.expr(on), Expr::This(_)) {
            return self.constructors(&self.world.superclass(self.class), Through::Itself);
        }
        let mut found = self.constructors(&self.world.this_type(self.class), Through::Itself);
        // JLS §8.8.7: no constructor invokes itself.
        let own = self.method.map(|index| MethodId {
            class: self.class,
            index,
        });
        found.all.list.retain(|it| Some(it.id) != own);
        found
    }

    /// `super()` of a class that declares no constructor (JLS §8.8.9): what the site names is the class.
    pub(super) fn default_constructor(
        &mut self,
        call: &'a Call,
        class: ClassId,
        is_open: bool,
    ) -> Value {
        self.read_all(&call.args);
        let facts = of_default_constructor(!is_open);
        self.bind(call.site, self.class_target(class), facts);
        Value::unknown()
    }

    fn constructors(&self, ty: &Ty, through: Through) -> Receiver {
        let asked = Asked {
            name: CONSTRUCTOR,
            from: self.class,
            through,
        };
        Receiver {
            all: self.world.methods(ty, asked),
            sure: self.is_settled(ty),
            is_type: false,
            on: ty.clone(),
            outside: self.unread(ty),
        }
    }

    pub(super) fn new_object(&mut self, new: &'a New, want: Option<&Ty>) -> Value {
        let outer = new.outer.map(|it| self.eval(it, None));
        let mut ty = self.world.resolve(&new.ty, &self.at());
        if let Some(Ty::Class(outer, _)) = outer.map(|it| it.ty) {
            ty = self.inner_type(outer, new, ty);
        }
        let value = self.created(new, &ty, want);
        if let Some(body) = new.body {
            let start = self.world.starts[self.file as usize];
            let own = ClassId(start + body);
            self.class_body(own);
            // The expression has the type of this class (JLS §15.9.5), which may give a method a result of its own. That of
            // `new T<>() {..}` stays the one of `T`, whose arguments no source writes: what its members are is then open.
            if new.diamond {
                let decl = self.world.decl(own);
                let is_bare = decl.methods.is_empty() && decl.fields.is_empty();
                return Value {
                    hides: !is_bare,
                    ..value
                };
            }
            if matches!(value.ty, Ty::Class(..)) {
                return Value {
                    ty: Ty::Class(own, std::sync::Arc::from([])),
                    ..value
                };
            }
        }
        value
    }

    /// `outer.new Inner()`: the name is that of a member of the type of `outer` (JLS §15.9.1).
    fn inner_type(&self, outer: ClassId, new: &New, ty: Ty) -> Ty {
        let crate::java_unit::TypeRef::Named(parts) = &new.ty else {
            return ty;
        };
        let Some((name, args)) = parts.first() else {
            return ty;
        };
        let args = args.iter().map(|it| self.world.resolve(it, &self.at()));
        let inner = self.world.member_type(outer, name);
        inner.map_or(ty, |it| Ty::Class(it, args.collect()))
    }

    /// An instance of a class that no source shows.
    fn created_outside(&mut self, new: &'a New, ty: &Ty, want: Option<&Ty>) -> Value {
        self.read_all(&new.args);
        let (target, proved) = self.outside(ty);
        self.bind(new.site, target, of_outside(true, proved));
        // `new Page<>(..)` takes its arguments from its target.
        let same =
            |want: &&Ty| matches!((want, ty), (Ty::Outside(a, _), Ty::Outside(b, _)) if a == b);
        Value::of(want.filter(same).unwrap_or(ty).clone())
    }

    fn created(&mut self, new: &'a New, ty: &Ty, want: Option<&Ty>) -> Value {
        let Ty::Class(id, args) = ty else {
            return self.created_outside(new, ty, want);
        };
        let on = if new.diamond {
            self.world.this_type(*id)
        } else {
            ty.clone()
        };
        // JLS §6.6.2.2: a protected constructor makes an instance of a subclass alone.
        let mut receiver = self.constructors(
            &on,
            match new.body {
                Some(_) => Through::Itself,
                None => Through::Value,
            },
        );
        if receiver.all.list.is_empty() {
            self.read_all(&new.args);
            // The default constructor: what the site names is the class.
            let facts = of_default_constructor(!receiver.all.open);
            self.bind(new.site, self.class_target(*id), facts);
            if !new.diamond {
                return Value::of(ty.clone());
            }
            return self.diamond_value(*id, want);
        }
        let type_args = new.type_args.iter();
        let type_args = type_args.map(|it| self.world.resolve(it, &self.at()));
        let passed = Passed {
            args: &new.args,
            written: Written {
                type_args: type_args.collect(),
                diamond: new.diamond.then_some(*id),
            },
            want: want.filter(|_| new.diamond),
        };
        let args = if new.diamond {
            diamond_args(&on)
        } else {
            args.clone()
        };
        for it in &mut receiver.all.list {
            it.result = Ty::Class(*id, args.clone());
        }
        self.invoke(new.site, &receiver, &passed)
    }

    /// `new C<>()` without a constructor: its arguments are those of its target.
    fn diamond_value(&self, id: ClassId, want: Option<&Ty>) -> Value {
        let mut bounds = self.world.class_bounds(id).iter();
        Value {
            poly: true,
            tied: bounds.any(|it| !it.is_empty()),
            ..Value::of(self.diamond_type(id, want))
        }
    }

    fn diamond_type(&self, id: ClassId, want: Option<&Ty>) -> Ty {
        let arity = self.arity(id);
        match want {
            Some(Ty::Class(_, args)) if args.len() == arity => Ty::Class(id, args.clone()),
            _ => Ty::Class(id, vec![Ty::Free; arity].into()),
        }
    }

    fn arity(&self, id: ClassId) -> usize {
        self.world.decl(id).params.len()
    }

    pub(super) fn class_target(&self, id: ClassId) -> Target {
        if self.world.is_project(id) {
            Target::Class(id)
        } else {
            Target::Outside
        }
    }
}

fn diamond_args(on: &Ty) -> std::sync::Arc<[Ty]> {
    match on {
        Ty::Class(_, args) => args.clone(),
        _ => std::sync::Arc::new([]),
    }
}
