//! The walk over the bodies of one file: what is in scope at each place, and what each call site binds to.
use super::functions::Function;
use super::members::Asked;
use super::names::{At, Locals};
use super::relate::is_wildcard;
use super::types::{ClassId, MethodId, Ty};
use super::world::World;
use super::{ages, fuel};
use crate::decisions::java_binding::Binding;
use crate::java_unit::{ExprId, Lambda, LambdaBody, Mods, Unit};
use std::cell::RefCell;
use std::collections::HashMap;

/// The value of an expression.
#[derive(Debug, Clone)]
pub(super) struct Value {
    pub(super) ty: Ty,
    /// False when a supertype that no source shows could give the name another meaning.
    pub(super) sure: bool,
    /// The type arguments still depend on the target (JLS §15.2).
    pub(super) poly: bool,
    /// It is one of several values, as an argument each has to fit the parameter by its own type (JLS §15.25, §15.28.1).
    pub(super) mixed: Mixed,
    /// Its class declares members that its type does not show.
    pub(super) hides: bool,
    /// A type parameter that its type leaves open is not free for that: it has a bound, or stands in two places.
    pub(super) tied: bool,
}

/// How the types of several values differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Mixed {
    No,
    /// One leaves type arguments open that another has: what they become depends on the parameter. Or it is the number or
    /// the truth value of a conditional or of a `switch`, which a compiler may type again for a target.
    Open,
    /// It is the least upper bound of what several arguments of a generic method say.
    Joined,
    Yes,
}

impl Value {
    pub(super) fn of(ty: Ty) -> Self {
        Value {
            ty,
            sure: true,
            poly: false,
            mixed: Mixed::No,
            hides: false,
            tied: false,
        }
    }

    pub(super) fn unknown() -> Self {
        Value::of(Ty::Unknown)
    }

    /// Whether its type says of a type parameter in `to` what each of the values says.
    pub(super) fn is_one_for(&self, to: &Ty) -> bool {
        match self.mixed {
            Mixed::No => true,
            Mixed::Open => !matches!(to, Ty::Infer(_)) || matches!(self.ty, Ty::Prim(_)),
            Mixed::Joined | Mixed::Yes => !to.has_infer(),
        }
    }

    /// Whether no part of its type is unknown: else a type parameter that it leaves open may not be so.
    pub(super) fn is_read(&self) -> bool {
        !self.ty.any(&|it| matches!(it, Ty::Unknown | Ty::Near(_)))
    }

    pub(super) fn doubted(self, sure: bool) -> Self {
        Value {
            sure: self.sure && sure,
            ..self
        }
    }
}

/// What a call site binds to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Target {
    Method(MethodId),
    /// The default constructor (JLS §8.8.9), which has no source of its own.
    Class(ClassId),
    /// A class that no source of the project declares.
    Outside,
    /// Not decided.
    Unknown,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Bound {
    /// The number of the site in its file.
    pub(super) site: u32,
    pub(super) file: u32,
    pub(super) target: Target,
    /// What is known of the choice: whether it is certain is read from there.
    pub(super) facts: Binding,
}

/// What the walk of one file finds.
#[derive(Debug, Default)]
pub(super) struct Found {
    pub(super) bound: Vec<Bound>,
    /// The methods that the compiler calls without a call in the source (JLS §14.14.2, §14.20.3).
    pub(super) inserted: Vec<MethodId>,
    /// The walk had no more to spend, and a site without an answer was not read.
    pub(super) is_cut: bool,
}

pub(super) enum Slot<'a> {
    Var(&'a str, Value),
    Class(ClassId),
    /// A local class, from its declaration to the end of the block around it (JLS §6.3).
    Local(ClassId),
}

/// The body whose results are gathered: a method, a lambda, or a switch.
pub(super) struct Results {
    pub(super) values: Vec<super::conditional::Operand>,
    pub(super) want: Option<Ty>,
    pub(super) is_switch: bool,
}

pub(super) struct Walk<'w, 'a> {
    pub(super) world: &'w World<'a>,
    pub(super) file: u32,
    pub(super) unit: &'a Unit,
    pub(super) env: Vec<Slot<'a>>,
    pub(super) class: ClassId,
    pub(super) method: Option<u32>,
    pub(super) results: Vec<Results>,
    /// Above zero while an argument is read only for its type.
    pub(super) quiet: u32,
    /// Inside a lambda that writes no type for a parameter which gets one with a wildcard.
    pub(super) is_shared: bool,
    /// The type that an argument is read under is that of a method which is only likely.
    pub(super) is_guessed: bool,
    /// The types already read, by expression and by round: the body of a lambda has a round for each type of its
    /// parameters.
    pub(super) memo: HashMap<(ExprId, u32), Value>,
    pub(super) round: u32,
    /// The expression that a statement reads for its effect alone (JLS §14.8).
    pub(super) statement: Option<ExprId>,
    pub(super) rounds: u32,
    /// The label of the statement that is read next.
    pub(super) label: Option<&'a str>,
    pub(super) broken: bool,
    /// The member types of each type of the file.
    members: Vec<Vec<u32>>,
    pub(super) found: Found,
    /// The classes asked of [`Self::is_settled`], each with the answer.
    settled: RefCell<HashMap<ClassId, bool>>,
}

/// Binds the call sites of one file.
pub(super) fn walk_file(world: &World, file: u32) -> Found {
    let unit = &world.files[file as usize].unit;
    let start = world.starts[file as usize];
    let mut walk = Walk {
        world,
        file,
        unit,
        env: Vec::new(),
        class: ClassId(start),
        method: None,
        results: Vec::new(),
        quiet: 0,
        is_shared: false,
        is_guessed: false,
        memo: HashMap::new(),
        round: 0,
        statement: None,
        rounds: 0,
        label: None,
        broken: false,
        members: members(unit),
        found: Found::default(),
        settled: RefCell::default(),
    };
    let mut all = || {
        for (index, decl) in unit.types.iter().enumerate() {
            if decl.parent.is_none() {
                walk.class_body(ClassId(start + index as u32));
            }
        }
        walk.found.is_cut = fuel::is_out();
    };
    let release = world.modules.oldest_release(file);
    ages::with(release, || fuel::with(unit.exprs.len(), &mut all));
    walk.found
}

fn members(unit: &Unit) -> Vec<Vec<u32>> {
    let mut all = vec![Vec::new(); unit.types.len()];
    for (index, it) in unit.types.iter().enumerate().filter(|it| !it.1.is_local) {
        if let Some(parent) = it.parent {
            all[parent as usize].push(index as u32);
        }
    }
    all
}

impl<'w, 'a> Walk<'w, 'a> {
    /// Walks the members of a class where it is declared: a local class sees the variables around it.
    pub(super) fn class_body(&mut self, id: ClassId) {
        if self.quiet > 0 {
            return;
        }
        let world = self.world;
        let decl = world.decl(id);
        let before = (self.class, self.method, self.broken);
        let results = std::mem::take(&mut self.results);
        let mark = self.env.len();
        self.env.push(Slot::Class(id));
        (self.class, self.method) = (id, None);
        self.broken |= decl.mods.has(Mods::BROKEN);
        for field in &decl.fields {
            if let Some(init) = field.init {
                self.fresh();
                let ty = world.resolve(&field.ty, &self.at());
                self.eval(init, Some(&ty));
            }
        }
        for block in &decl.initializers {
            self.fresh();
            self.stmt(*block);
        }
        for index in 0..decl.methods.len() {
            self.method_body(id, index);
        }
        self.method = None;
        let start = world.starts[self.file as usize];
        for index in self.members[(id.0 - start) as usize].clone() {
            self.class_body(ClassId(start + index));
        }
        self.env.truncate(mark);
        (self.class, self.method, self.broken) = before;
        self.results = results;
    }

    /// Starts a member: nothing read before is read again.
    fn fresh(&mut self) {
        if self.results.is_empty() && self.env.iter().all(|it| matches!(it, Slot::Class(_))) {
            self.memo.clear();
        }
    }

    fn method_body(&mut self, id: ClassId, index: usize) {
        let method = &self.world.decl(id).methods[index];
        let Some(body) = method.body else {
            return;
        };
        self.fresh();
        self.method = Some(index as u32);
        let signature = &self.world.signatures(id)[index];
        let mark = self.env.len();
        for ((name, _), ty) in method.params.iter().zip(signature.params.iter()) {
            self.env.push(Slot::Var(name, Value::of(ty.clone())));
        }
        let broken = self.broken;
        self.broken |= method.mods.has(Mods::BROKEN);
        self.results.push(Results {
            values: Vec::new(),
            want: Some(signature.result.clone()),
            is_switch: false,
        });
        self.stmt(body);
        self.results.pop();
        self.broken = broken;
        self.env.truncate(mark);
    }

    pub(super) fn at(&self) -> At<'_> {
        At {
            file: Some(self.file),
            class: Some(self.class),
            method: self.method,
            header_of: None,
            locals: Locals::Around(&self.env),
        }
    }

    /// Whether this file can mean no other copy of the classes that the type names, nor of their supertypes: the other
    /// copy may have other members.
    pub(super) fn is_settled(&self, ty: &Ty) -> bool {
        let is_settled = |it: &Ty| match it {
            Ty::Class(id, _) => self.is_the_one(*id),
            _ => true,
        };
        !ty.any(&|it| !is_settled(it))
    }

    fn is_the_one(&self, class: ClassId) -> bool {
        if let Some(found) = self.settled.borrow().get(&class) {
            return *found;
        }
        let mut all = self.world.ancestry(class).all.iter();
        let found = all.all(|it| self.world.is_the_one(it.0, self.file));
        self.settled.borrow_mut().insert(class, found);
        found
    }

    /// The answer for a member of `ty`, a type without source: proved outside of the project when no build of the project
    /// can generate the type.
    pub(super) fn outside(&self, ty: &Ty) -> (Target, bool) {
        match ty {
            Ty::Outside(name, _) => (Target::Outside, self.world.paths.is_foreign(*name)),
            Ty::Class(..) | Ty::Array(_) | Ty::Var(_) | Ty::All(_) => (Target::Outside, false),
            _ => (Target::Unknown, false),
        }
    }

    pub(super) fn bind(&mut self, site: Option<u32>, target: Target, facts: Binding) {
        let Some(site) = site.filter(|_| self.quiet == 0) else {
            return;
        };
        self.found.bound.push(Bound {
            site,
            file: self.file,
            target,
            facts: Binding {
                source_whole: facts.source_whole && !self.broken && !fuel::is_out(),
                ..facts
            },
        });
    }

    /// Notes a method without parameters that a statement calls by itself, and gives the type of its result.
    pub(super) fn insert(&mut self, on: &Ty, name: &str) -> Ty {
        let asked = Asked::of_value(name, self.class);
        let list = self.world.methods(on, asked).list;
        let Some(it) = list.into_iter().find(|it| it.params.is_empty()) else {
            return Ty::Unknown;
        };
        if self.quiet == 0 && self.world.is_project(it.id.class) {
            self.found.inserted.push(it.id);
        }
        it.result
    }

    /// The class whose member a variable of the scope is, or the variable itself (JLS §6.4.1).
    pub(super) fn variable(&self, name: &str) -> Option<Value> {
        let asked = Asked::of_itself(name, self.class);
        let (mut sure, mut unread) = (true, Vec::new());
        // A slot is but a comparison of two names.
        fuel::spend(self.env.len() / 8);
        for slot in self.env.iter().rev() {
            match slot {
                Slot::Var(it, value) if *it == name => return Some(value.clone().doubted(sure)),
                Slot::Var(..) | Slot::Local(_) => {}
                Slot::Class(id) => {
                    let this = self.world.this_type(*id);
                    sure &= self.is_the_one(*id);
                    let Ty::Class(_, args) = this else {
                        continue;
                    };
                    if let Some(found) = self.world.field(*id, &args, asked) {
                        let value = Value::of(self.world.opened(found.ty));
                        return Some(value.doubted(sure && found.sure));
                    }
                    let outside = &self.world.ancestry(*id).outside;
                    sure &= outside.is_empty();
                    unread.extend(outside.iter().cloned());
                }
            }
        }
        self.imported_field(name)
            .or_else(|| (!sure).then(|| Value::of(self.world.near(&unread)).doubted(false)))
    }

    /// A field that `import static` names (JLS §7.5.3, §7.5.4): a single import hides those on demand (§6.4.1).
    fn imported_field(&self, name: &str) -> Option<Value> {
        let imports = &self.world.imports[self.file as usize];
        let (Some(single), Some(on_demand)) = (imports.single(name), imports.on_demand()) else {
            return Some(Value::unknown());
        };
        let single = single.iter().filter(|it| it.is_static);
        for class in single.map(|it| self.world.paths.outer(it.path)) {
            let Some(id) = self.world.find_path(class, self.file) else {
                return Some(Value::unknown());
            };
            if let Some(found) = self.static_field(id, name) {
                return Some(found);
            }
        }
        let mut on_demand = on_demand.iter().filter(|it| it.is_static);
        on_demand.find_map(|it| {
            if !fuel::spend(fuel::OF_AN_IMPORT) {
                return Some(Value::unknown());
            }
            let id = self.world.find_path(it.path, self.file)?;
            self.static_field(id, name)
        })
    }

    /// An import names the static members that the file can reach, and no other.
    fn static_field(&self, class: ClassId, name: &str) -> Option<Value> {
        let asked = Asked::of_itself(name, self.class);
        let found = self.world.field(class, &std::sync::Arc::from([]), asked)?;
        let sure = found.sure && self.is_the_one(class);
        let value = Value::of(self.world.opened(found.ty)).doubted(sure);
        found.is_static.then_some(value)
    }

    /// The body of a lambda under its function type: the values that it gives, none for a body without any.
    pub(super) fn lambda(&mut self, it: &'a Lambda, function: Option<&Function>) -> Option<Value> {
        let mark = self.env.len();
        let (round, was_shared) = (self.round, self.is_shared);
        self.rounds += 1;
        self.round = self.rounds;
        for (i, (name, written)) in it.params.iter().enumerate() {
            let given = function.and_then(|it| it.params.get(i)).cloned();
            let (ty, sure) = match self.world.resolve(written, &self.at()) {
                it if !it.is_known() => {
                    let given = given.unwrap_or(Ty::Unknown);
                    self.is_shared |= given.any(&is_wildcard);
                    (given, function.is_none_or(|it| it.sure))
                }
                written => (written, true),
            };
            let ty = if ty == Ty::Free { Ty::Unknown } else { ty };
            let value = Value::of(self.world.opened(ty)).doubted(sure);
            let value = self.standalone(value);
            self.env.push(Slot::Var(name, value));
        }
        let want = function.map(|it| it.result.clone());
        let want = want.filter(|it| !it.is_void());
        let value = match it.body {
            LambdaBody::Expr(body) => {
                // JLS §15.27.3: under a function without result, the body is a statement.
                let is_read = want.as_ref().is_some_and(Ty::is_known);
                self.statement = (!is_read).then_some(body);
                Some(self.eval(body, want.as_ref()))
            }
            LambdaBody::Block(body) => {
                self.results.push(Results {
                    values: Vec::new(),
                    want,
                    is_switch: false,
                });
                self.stmt(body);
                let results = self.results.pop().map_or_else(Vec::new, |it| it.values);
                self.given(results)
            }
        };
        (self.round, self.is_shared) = (round, was_shared);
        self.env.truncate(mark);
        value
    }
}
