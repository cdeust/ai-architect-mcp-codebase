//! The value that a chain of the parser stands for: `=orders|.First(1)|.Customer` (ADR-0069). The steps are those of
//! `parser::spec::walkers::csharp::scope`.

use super::hierarchy::{applied, Level};
use super::library;
use super::members::{Created, Found, Here, Value};
use super::names::{is_keyword, keyword, Named};
use super::overloads::{Argument, Call};
use super::world::{scope_of, Type, TypeId, World};
use super::written::{leading_generics, split, Written};

impl World {
    /// The value of `chain`, which the code of `here` writes.
    pub(super) fn value(&self, here: &Here, chain: &str) -> Value {
        let mut steps = split(chain, '|').into_iter();
        let mut value = match steps.next() {
            // `~|in.0.F(1)`: a call of a method around.
            Some("~") => match steps.next().and_then(|it| it.strip_prefix("in.")) {
                Some(step) => self.taken_by(here, None, step),
                None => Value::Unknown,
            },
            Some(root) => self.root(here, root),
            None => Value::Unknown,
        };
        for step in steps {
            if matches!(value, Value::Unknown | Value::Of(Type::Open)) {
                return Value::Unknown;
            }
            value = self.step(here, &value, step);
        }
        value
    }

    /// What is known of the arguments of a call that `here` writes.
    pub(super) fn arguments(
        &self,
        here: &Here,
        written: &[(Option<&str>, &str)],
    ) -> Vec<(Option<String>, Argument)> {
        let known = |chain: &str| match simple_argument(chain) {
            Some(it) => it,
            None => match self.value(here, chain) {
                Value::Of(of) => self.argument_of(here, of),
                _ => Argument::Unknown,
            },
        };
        written
            .iter()
            .map(|(name, chain)| (name.map(ToString::to_string), known(chain)))
            .collect()
    }

    pub(super) fn written(&self, here: &Here, written: &Written) -> Type {
        let own = here
            .method
            .map(|it| scope_of(&self.methods[it].generics))
            .unwrap_or_default();
        self.meaning(here.place, &own, written)
    }

    fn root(&self, here: &Here, root: &str) -> Value {
        let around = self.places[here.place].types.first().copied();
        if let Some(of) = root.strip_prefix(':') {
            return Value::Of(self.written(here, &Written::parse(of)));
        }
        let found = match root {
            "this" => around
                .map(|it| self.itself(it))
                .map(|(id, given)| Value::Of(Type::Known(id, given))),
            "base" => around.map(|it| Value::Of(self.base_of(it))),
            _ => root.strip_prefix('=').map(|it| self.name(here, it)),
        };
        found.unwrap_or(Value::Unknown)
    }

    /// The class that `base` stands for. source: ECMA-334 §12.8.15.
    fn base_of(&self, id: TypeId) -> Type {
        let is_interface =
            |it: &Type| matches!(it, Type::Known(id, _) if self.types[*id].label == "Trait");
        let mut classes = self.types[id].bases.iter().filter(|it| !is_interface(it));
        classes
            .next()
            .cloned()
            .unwrap_or_else(|| library::named("object", Vec::new()))
    }

    /// A name that is no local one: a member of a type around, a type, a namespace, or a call of a method.
    fn name(&self, here: &Here, text: &str) -> Value {
        let (name, generics, arguments) = called(text);
        if let Some(arguments) = arguments {
            let call = self.counted(here, &generics, arguments);
            return match self.direct_call(here, name, &call) {
                Found::Delegate(of) => of_result(self.result_of_delegate(&of)),
                found => of_result(self.result(&found)),
            };
        }
        let mut may_be_elsewhere = false;
        for around in self.places[here.place]
            .types
            .iter()
            .filter(|_| generics.is_empty())
        {
            let levels = self.levels(self.itself(*around), false);
            if let Some(of) = self.value_in(&levels, name) {
                // `Color Color`: the name is the type too. source: ECMA-334 §12.8.7.2.
                return Value::Of(of);
            }
            may_be_elsewhere |= levels.may_hold_more();
        }
        match self.written(here, &Written::parse(text)) {
            of @ Type::Known(..) => Value::Type(of),
            Type::Parameter(_) => Value::Unknown,
            _ if self.named(here.place, name, generics.len()) != Named::None => Value::Unknown,
            _ if self.namespace(here.place, name).is_some() => Value::Namespace(name.to_string()),
            // A name that a base we did not read may declare, or a class of a library.
            Type::Foreign(..)
                if may_be_elsewhere && keyword(name) == name && !is_type_like(name) =>
            {
                Value::Unknown
            }
            of => Value::Type(of),
        }
    }

    /// A call in a chain, of which only the shape of the arguments is known.
    fn counted(&self, here: &Here, generics: &[Written], arguments: Vec<Argument>) -> Call {
        Call {
            arguments: arguments.into_iter().map(|it| (None, it)).collect(),
            generics: generics.iter().map(|it| self.written(here, it)).collect(),
        }
    }

    fn step(&self, here: &Here, value: &Value, step: &str) -> Value {
        if let Some(member) = step.strip_prefix('.') {
            return self.member(here, value, member);
        }
        if let Some(taker) = step.strip_prefix("in.") {
            return self.taken_by(here, Some(value), taker);
        }
        let Value::Of(of) = value else {
            return Value::Unknown;
        };
        let known = match step {
            "await" => library::awaited(of),
            "each" => self.element(of),
            "[]" => self.indexed(of),
            "??" => match of {
                Type::Foreign(name, inner) if name == "Nullable" => inner.first().cloned(),
                of => Some(of.clone()),
            },
            "many" => Some(library::named("[]", vec![of.clone()])),
            _ => step
                .strip_prefix('λ')
                .and_then(|at| self.given_to(of, at.parse().ok()?)),
        };
        of_result(known)
    }

    fn result_of_delegate(&self, of: &Type) -> Option<Type> {
        let Type::Known(id, given) = of else {
            return library::result_of_delegate(of);
        };
        let declared = &self.types[*id];
        declared
            .returns
            .as_ref()
            .map(|it| applied(it, &declared.generics, given))
    }

    /// The parameter `at` of the function that a delegate holds.
    fn given_to(&self, of: &Type, at: usize) -> Option<Type> {
        let (taken, _) = self.delegate(of)?;
        taken?.into_iter().nth(at)
    }

    /// `0.F(λ1;?)`: the type of the parameter 0 of the method `F` that such a call names; `new(…)` for a creation.
    fn taken_by(&self, here: &Here, on: Option<&Value>, text: &str) -> Value {
        let Some((at, text)) = text.split_once('.') else {
            return Value::Unknown;
        };
        let (name, generics, arguments) = called(text);
        let call = self.counted(here, &generics, arguments.unwrap_or_default());
        let found = match on {
            None => self.direct_call(here, name, &call),
            Some(Value::Of(of)) if name == "new" => {
                let all = match self.creation(here, of, &call) {
                    Created::Constructor(one) => vec![one],
                    Created::Several(all) => all,
                    _ => Vec::new(),
                };
                Found::Several(all)
            }
            Some(on) => self.member_call(here, on, name, &call),
        };
        match (found, on) {
            (Found::One(one), _) => of_result(self.taken(&[one], at)),
            (Found::Several(all), _) => of_result(self.taken(&all, at)),
            (Found::Delegate(of), _) => {
                of_result(at.parse().ok().and_then(|at| self.given_to(&of, at)))
            }
            // `new List<Order> { … }`.
            (Found::Outside, Some(Value::Of(of))) if name == "Add" => {
                of_result(library::element_of(of))
            }
            (Found::Outside, Some(Value::Of(of))) if name == "TryGetValue" && at == "1" => {
                of_result(library::indexed(of))
            }
            // A method of the library, given a function of one element.
            (Found::Outside | Found::NoReceiver, Some(Value::Of(of))) => {
                let element = self.first_taken(of, name);
                of_result(element.map(|it| library::named("Action", vec![it])))
            }
            _ => Value::Unknown,
        }
    }

    /// `library::first_taken`, of a type or of the library class it derives from.
    fn first_taken(&self, of: &Type, name: &str) -> Option<Type> {
        let Type::Known(id, given) = of else {
            return library::first_taken(of, name);
        };
        let levels = self.levels((*id, given.clone()), true);
        let mut bases = levels.foreign.iter();
        bases.find_map(|it| library::first_taken(it, name))
    }

    fn element(&self, of: &Type) -> Option<Type> {
        let Type::Known(id, given) = of else {
            return library::element_of(of);
        };
        let levels = self.levels((*id, given.clone()), true);
        levels.foreign.iter().find_map(library::element_of)
    }

    fn indexed(&self, of: &Type) -> Option<Type> {
        let Type::Known(id, given) = of else {
            return library::indexed(of);
        };
        let levels = self.levels((*id, given.clone()), false);
        self.value_in(&levels, "[]")
            .or_else(|| levels.foreign.iter().find_map(library::indexed))
    }

    fn member(&self, here: &Here, value: &Value, text: &str) -> Value {
        let (name, generics, arguments) = called(text);
        if let Some(arguments) = arguments {
            return self.called_member(here, value, (name, &generics, arguments));
        }
        match value {
            Value::Namespace(outer) => {
                let full = format!("{outer}.{text}");
                match self.written(here, &Written::parse(&full)) {
                    of @ Type::Known(..) => Value::Type(of),
                    _ if self.namespace(here.place, &full).is_some() => Value::Namespace(full),
                    _ => Value::Unknown,
                }
            }
            Value::Of(Type::Known(id, given)) | Value::Type(Type::Known(id, given)) => {
                self.member_of((*id, given.clone()), value, (name, generics.len()))
            }
            Value::Of(of @ Type::Foreign(own, inner)) => {
                match (library::value_in(of, name), inner.first()) {
                    (Some(of), _) => Value::Of(of),
                    // `size?.Width`: the parser leaves the question mark out.
                    (None, Some(inner)) if own == "Nullable" => {
                        self.member(here, &Value::Of(inner.clone()), text)
                    }
                    _ => Value::Unknown,
                }
            }
            Value::Of(Type::Parameter(of)) => {
                let bounds = self
                    .bounds(here, of)
                    .into_iter()
                    .map(|it| self.member(here, &Value::Of(it), text));
                bounds
                    .into_iter()
                    .find(|it| *it != Value::Unknown)
                    .unwrap_or(Value::Unknown)
            }
            Value::Type(of @ Type::Foreign(..)) => match library::static_member(of, name) {
                Some(of) => Value::Of(of),
                // `System.IO.Path`: a namespace of a library, and at last a type of it.
                None if is_type_like(name) => Value::Type(library::named(name, Vec::new())),
                None => Value::Unknown,
            },
            _ => Value::Unknown,
        }
    }

    fn called_member(
        &self,
        here: &Here,
        value: &Value,
        (name, generics, arguments): (&str, &[Written], Vec<Argument>),
    ) -> Value {
        // `task.ConfigureAwait(false)` is awaited as the task is.
        if let (Value::Of(of), "ConfigureAwait") = (value, name) {
            if library::awaited(of).is_some() {
                return value.clone();
            }
        }
        let call = self.counted(here, generics, arguments);
        let found = self.member_call(here, value, name, &call);
        let of_library = || match value {
            Value::Of(of) => library::result_of(of, name),
            Value::Type(of) => library::static_member(of, name),
            _ => None,
        };
        of_result(self.result(&found).or_else(|| match found {
            Found::Outside => of_library(),
            Found::Nothing => library::result_of_object(name),
            _ => None,
        }))
    }

    fn member_of(&self, level: Level, value: &Value, (name, arity): (&str, usize)) -> Value {
        let id = level.0;
        let given = level.1.clone();
        let levels = self.levels(level, false);
        if let Some(of) = self.value_in(&levels, name) {
            return Value::Of(of);
        }
        if self.types[id].constants.contains(name) {
            return Value::Of(Type::Known(id, given));
        }
        if matches!(value, Value::Type(_)) {
            let inner = self.nested(id, name, arity);
            return inner.map_or(Value::Unknown, |it| {
                Value::Type(Type::Known(it, Vec::new()))
            });
        }
        let from_library = levels
            .foreign
            .iter()
            .find_map(|it| library::value_in(it, name));
        of_result(from_library)
    }
}

fn of_result(of: Option<Type>) -> Value {
    of.map_or(Value::Unknown, Value::Of)
}

/// `Console`, `int`: what a name can be when nothing declares it.
fn is_type_like(name: &str) -> bool {
    is_keyword(name) || name.starts_with(char::is_uppercase)
}

/// `λ2`, `null` and `?`, which are no chain. `λ2=` gives a value, `λ2!` gives none.
fn simple_argument(text: &str) -> Option<Argument> {
    match text {
        "null" => return Some(Argument::Null),
        "?" => return Some(Argument::Unknown),
        _ => {}
    }
    let shape = text.strip_prefix('λ')?;
    let gives = match shape.chars().last() {
        Some('=') => Some(true),
        Some('!') => Some(false),
        _ => None,
    };
    let count = shape.trim_end_matches(['=', '!']).parse().ok();
    Some(Argument::Lambda(count, gives))
}

/// `Find<int>(2)` as its name, its type arguments and its arguments: a number of them, or `λ1;?` when one is a function
/// written in place. A name alone has none.
fn called(text: &str) -> (&str, Vec<Written>, Option<Vec<Argument>>) {
    let end = text.find(['<', '(']).unwrap_or(text.len());
    let (name, rest) = text.split_at(end);
    let (generics, rest) = leading_generics(rest);
    let written = rest.strip_prefix('(').and_then(|it| it.strip_suffix(')'));
    let arguments = written.map(|it| match it.parse::<usize>() {
        Ok(count) => vec![Argument::Unknown; count],
        Err(_) => split(it, ';')
            .into_iter()
            .map(|it| simple_argument(it).unwrap_or(Argument::Unknown))
            .collect(),
    });
    (name, generics, arguments)
}
