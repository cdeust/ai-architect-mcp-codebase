//! The walk over the bodies of one file: what is in scope at each place, and what each call site binds to.
use super::functions::Function;
use super::members::Asked;
use super::names::At;
use super::types::{ClassId, MethodId, Ty};
use super::world::World;
use crate::java_unit::{ExprId, Lambda, LambdaBody, Mods, Unit};
use std::collections::HashMap;

/// The value of an expression.
#[derive(Debug, Clone)]
pub(super) struct Value {
    pub(super) ty: Ty,
    /// False when a supertype that no source shows could give the name another meaning.
    pub(super) sure: bool,
    /// The type arguments still depend on the target (JLS §15.2).
    pub(super) poly: bool,
}

impl Value {
    pub(super) fn of(ty: Ty) -> Self {
        Value {
            ty,
            sure: true,
            poly: false,
        }
    }

    pub(super) fn unknown() -> Self {
        Value::of(Ty::Unknown)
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
    /// The declaration that a compiler binds the site to, and no other: every candidate was read.
    pub(super) sure: bool,
}

/// What the walk of one file finds.
#[derive(Debug, Default)]
pub(super) struct Found {
    pub(super) bound: Vec<Bound>,
    /// The methods that the compiler calls without a call in the source (JLS §14.14.2, §14.20.3).
    pub(super) inserted: Vec<MethodId>,
}

pub(super) enum Slot<'a> {
    Var(&'a str, Value),
    Class(ClassId),
}

/// The body whose results are gathered: a method, a lambda, or a switch.
pub(super) struct Results {
    pub(super) values: Vec<Value>,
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
    /// The types already read, by expression and by round: the body of a lambda has a round for each type of its
    /// parameters.
    pub(super) memo: HashMap<(ExprId, u32), Value>,
    pub(super) round: u32,
    /// The expression that a statement reads for its effect alone (JLS §14.8).
    pub(super) statement: Option<ExprId>,
    pub(super) rounds: u32,
    pub(super) broken: bool,
    /// What is left of the work that one body may cost.
    pub(super) budget: u32,
    pub(super) found: Found,
}

/// The expressions that the walk of one member may read, those read again included. A policy value: beyond it the sites
/// are left undecided, so that no source, however nested, holds the index.
/// source: the largest member of commons-lang and of twelve public applications reads 7,839 (`ArrayUtilsTest`,
/// 31 December 2026).
const BUDGET: u32 = 1_000_000;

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
        memo: HashMap::new(),
        round: 0,
        statement: None,
        rounds: 0,
        broken: false,
        budget: BUDGET,
        found: Found::default(),
    };
    for (index, decl) in unit.types.iter().enumerate() {
        if decl.parent.is_none() {
            walk.class_body(ClassId(start + index as u32));
        }
    }
    walk.found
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
        for (index, inner) in self.unit.types.iter().enumerate() {
            if inner.parent == Some(id.0 - start) && !inner.is_local {
                self.class_body(ClassId(start + index as u32));
            }
        }
        self.env.truncate(mark);
        (self.class, self.method, self.broken) = before;
        self.results = results;
    }

    /// Starts a member: nothing read before is read again.
    fn fresh(&mut self) {
        if self.results.is_empty() && self.env.iter().all(|it| matches!(it, Slot::Class(_))) {
            self.budget = BUDGET;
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
        for ((name, _), ty) in method.params.iter().zip(&signature.params) {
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

    pub(super) fn at(&self) -> At {
        At {
            file: Some(self.file),
            class: Some(self.class),
            method: self.method,
            header_of: None,
        }
    }

    /// The answer for a member of `ty`, a type without source: proved outside of the project when no build of the project
    /// can generate the type.
    pub(super) fn outside(&self, ty: &Ty) -> (Target, bool) {
        match ty {
            Ty::Outside(name, _) => (Target::Outside, self.world.is_foreign(name)),
            Ty::Class(..) | Ty::Array(_) | Ty::Var(_) | Ty::All(_) => (Target::Outside, false),
            _ => (Target::Unknown, false),
        }
    }

    pub(super) fn bind(&mut self, site: Option<u32>, target: Target, sure: bool) {
        let Some(site) = site.filter(|_| self.quiet == 0) else {
            return;
        };
        self.found.bound.push(Bound {
            site,
            file: self.file,
            target,
            sure: sure && !self.broken,
        });
    }

    /// Notes a method without parameters that a statement calls by itself, and gives the type of its result.
    pub(super) fn insert(&mut self, on: &Ty, name: &str) -> Ty {
        let asked = Asked {
            name,
            from: self.class,
        };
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
        let (mut sure, mut unread) = (true, Vec::new());
        for slot in self.env.iter().rev() {
            match slot {
                Slot::Var(it, value) if *it == name => return Some(value.clone().doubted(sure)),
                Slot::Var(..) => {}
                Slot::Class(id) => {
                    let this = self.world.this_type(*id);
                    let Ty::Class(_, args) = this else {
                        continue;
                    };
                    if let Some(found) = self.world.field(*id, &args, name) {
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

    /// A field that `import static` names (JLS §7.5.3, §7.5.4).
    fn imported_field(&self, name: &str) -> Option<Value> {
        for it in self.unit.imports.iter().filter(|it| it.is_static) {
            let class = if it.on_demand {
                it.path.as_ref()
            } else {
                match it.path.rsplit_once('.') {
                    Some((class, member)) if member == name => class,
                    _ => continue,
                }
            };
            let Some(id) = self.world.find_path(class, self.file) else {
                if it.on_demand {
                    continue;
                }
                return Some(Value::unknown());
            };
            let none = std::sync::Arc::new([]);
            if let Some(found) = self.world.field(id, &(none as _), name) {
                return Some(Value::of(self.world.opened(found.ty)).doubted(found.sure));
            }
        }
        None
    }

    /// The body of a lambda under its function type: the values that it gives, none for a body without any.
    pub(super) fn lambda(&mut self, it: &'a Lambda, function: Option<&Function>) -> Option<Value> {
        let mark = self.env.len();
        let round = self.round;
        self.rounds += 1;
        self.round = self.rounds;
        for (i, (name, written)) in it.params.iter().enumerate() {
            let given = function.and_then(|it| it.params.get(i)).cloned();
            let (ty, sure) = match self.world.resolve(written, &self.at()) {
                it if !it.is_known() => (
                    given.unwrap_or(Ty::Unknown),
                    function.is_none_or(|it| it.sure),
                ),
                written => (written, true),
            };
            let ty = if ty == Ty::Free { Ty::Unknown } else { ty };
            let value = Value::of(self.world.opened(ty)).doubted(sure);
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
                self.joined(results)
            }
        };
        self.round = round;
        self.env.truncate(mark);
        value
    }

    /// The type of several values that one expression may give.
    pub(super) fn joined(&self, values: Vec<Value>) -> Option<Value> {
        let sure = values.iter().all(|it| it.sure);
        let poly = values.iter().any(|it| it.poly);
        let mut types: Vec<Ty> = values.into_iter().map(|it| it.ty).collect();
        types.retain(|it| *it != Ty::Null);
        let ty = match types.len() {
            0 => return None,
            1 => types.pop()?,
            _ => self.unified(&types),
        };
        Some(Value { ty, sure, poly })
    }

    /// The type of a conditional or of a switch expression (JLS §15.25, §15.28.1).
    fn unified(&self, types: &[Ty]) -> Ty {
        if types.iter().all(|it| *it == types[0]) {
            return types[0].clone();
        }
        let relation = super::relate::Relation::new(self.world);
        let prims: Vec<_> = types.iter().filter_map(|it| relation.unboxed(it)).collect();
        if prims.len() == types.len() {
            let mut rest = prims.iter();
            let first = rest.next().copied().unwrap_or(crate::java_unit::Prim::Int);
            return Ty::Prim(rest.fold(first, |a, b| {
                if a == *b {
                    a
                } else {
                    super::types::promoted(a, *b)
                }
            }));
        }
        let boxed: Vec<Ty> = types
            .iter()
            .filter(|it| **it != Ty::Free)
            .map(|it| match it {
                Ty::Prim(prim) => relation.boxed(*prim),
                it => it.clone(),
            })
            .collect();
        self.world.least_upper(&boxed)
    }
}
