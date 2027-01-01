//! parser::value_reads: the names a file reads as values, without calling them (ADR-0068).
//!
//! `T[i]()`, `f()` on a variable, `getattr(o, "m")()` and `m.invoke(o)` call a function that the call does not name, so
//! no call site tells which one. The function itself has to be handed over first, and the source spells its name there:
//! in a table (`{"x": handler}`), as an argument (`register(handler)`), in an assignment, behind a dot
//! (`self.on_close`), or as a string given to a function that looks a member up by its name. This module collects these
//! names, one set for each file. `get_impact` does not say `no-known-gap` of a function whose name is in one of them.
//! An alias that an import gives is the name that it stands for.
//!
//! A name bound inside the function that reads it (a parameter, a local variable) is not collected there: it is another
//! thing. A macro of Rust that the file defines may be expanded anywhere, so what its text names is read, called or
//! not. What stays out: the text of a macro of C, a name that the program computes or that a macro builds, and a name
//! that another file gives to an export. `docs/limits.md` tells it to the reader.
//!
//! The walk is the same for every language; `grammars` has one row of data for each.

mod c_family;
mod grammars;
mod lookups;
mod names;
mod renames;
mod ruby;
mod rust_tokens;
mod stand;

use std::collections::{BTreeSet, HashSet};

use stand::{Child, Stand};
use tree_sitter::Node;

use super::Language;
use grammars::ValueGrammar;
use lookups::is_named_by_its_labels;
use names::Name;
pub(crate) use names::SWIFT_ONLY;
use renames::Renames;
use rust_tokens::Tokens;

/// What a node is to the names in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    /// Its names are values.
    Read,
    /// It binds its names in the function around it.
    Bind,
    /// Nothing in it is a value: a type, an import, the name of a definition.
    Skip,
    /// What is defined or assigned. Its own name is no value; what a row of the grammar reads in it is.
    Name,
    /// The expression that a call calls.
    Callee,
    /// The name of a member (`b` of `a.b`), which is read unless the whole is called or assigned.
    Member,
    /// The name of a member that is read wherever it stands (`{ b } = a`).
    Taken,
    /// A string there is the name of a member (`a["b"]`).
    Named,
    /// Read before the names that its siblings bind, wherever it stands (the value of `let a = a`).
    Before,
    /// Read in the scope around the one that it stands in (the default of a parameter of Python).
    Outside,
    /// Read in a scope of its own, unless it is part of what is defined (the parameters of a type of function).
    Apart,
    /// Says that a name of the scope is that of the file (`global a`).
    Free,
    /// Says that a name of the scope is one that a function around it binds (`nonlocal a`).
    Around,
    /// A leaf of another kind that is read as a name is (`save` of `{ save: }` in Ruby).
    Word,
    /// What a template is given: a function that it calls (`run<save>()`), or a type that it builds (`make<Impl>()`).
    Given,
    /// A type: nothing in it is a value but what a call there is given (`Annotated[Session, Depends(get_session)]`).
    Type,
    /// The name of an element of markup, which is a function unless it starts in lower case (`<Page>`, `<div>`).
    Tag,
}

/// The names of `root` that are read as values, each as `Name::spelled` writes it.
pub(crate) fn value_reads(language: Language, source: &str, root: Node) -> BTreeSet<String> {
    let mut walk = Walk {
        source,
        grammar: grammars::grammar(language),
        scopes: Vec::new(),
        found: BTreeSet::new(),
        renames: Renames::default(),
        in_macro: false,
    };
    walk.renamed_before(root);
    walk.visit(Stand::root(root), Role::Read);
    walk.add_imported_names();
    let spelled = walk.found.into_iter().flat_map(Name::spelled);
    // One line for each name where the graph keeps them.
    let is_name = |name: &String| !name.is_empty() && !name.contains(char::is_whitespace);
    spelled.filter(is_name).collect()
}

/// What a function binds and reads. A class body binds nothing that a function in it sees by its bare name.
#[derive(Default)]
struct Scope {
    is_class: bool,
    /// Its functions name the methods of a class without an object.
    is_of_a_class: bool,
    /// The function sees no variable of the scopes around it.
    is_closed: bool,
    bound: HashSet<String>,
    free: HashSet<String>,
    around: HashSet<String>,
    /// Kept until the scope closes, where a name is bound in all of the scope that binds it.
    read: BTreeSet<Name>,
}

impl Scope {
    /// Takes out the reads of `name` where it stands alone, as that of a variable does.
    fn take(&mut self, name: &str) -> Vec<Name> {
        let alone = [Name::Bare, Name::BareOrMember].map(|kind| kind(name.to_string()));
        let taken = alone.into_iter().filter(|name| self.read.remove(name));
        taken.collect()
    }
}

struct Walk<'a> {
    source: &'a str,
    grammar: &'static ValueGrammar,
    scopes: Vec<Scope>,
    found: BTreeSet<Name>,
    renames: Renames,
    /// The walk stands in the definition of a macro of Rust.
    in_macro: bool,
}

impl<'a> Walk<'a> {
    fn text(&self, node: Node) -> &'a str {
        &self.source[node.byte_range()]
    }

    /// Records what the node of `stand` reads, as `role` says. One frame for each level of the tree, which
    /// `MAX_TREE_DEPTH` bounds for every walk of the parser. No step looks for the parent or the siblings of a node: the
    /// tree finds them by a walk of its own, and a file with one long list would take a quadratic time.
    fn visit(&mut self, stand: Stand, role: Role) {
        let node = stand.node;
        let kind = node.kind();
        if role == Role::Skip {
            return;
        }
        let role = match self.grammar.types.contains(&kind) {
            true => Role::Type,
            false => role,
        };
        if self.grammar.skipped.contains(&kind) {
            return self.renamed_in(node);
        }
        if self.grammar.symbols.contains(&kind) {
            return self.symbol(node);
        }
        if node.child_count() == 0 {
            return self.leaf(stand, role);
        }
        if kind == rust_tokens::TOKEN_TREE {
            let given_to = match (stand.is_in("attribute"), self.in_macro) {
                (true, _) => Tokens::Attribute,
                (false, true) => Tokens::Definition,
                (false, false) => Tokens::Invocation,
            };
            return self.tokens(node, given_to);
        }
        if self.grammar.references.contains(&kind) {
            self.constructor(node);
        }
        if kind == rust_tokens::MACRO_DEFINITION {
            self.in_macro = true;
            self.children(stand, role);
            self.in_macro = false;
            return;
        }
        let is_class = self.grammar.classes.contains(&kind);
        let is_scope = is_class || self.grammar.scopes.contains(&kind);
        if is_scope {
            self.scopes.push(Scope {
                is_class,
                is_of_a_class: is_class || self.is_defined_outside(node),
                is_closed: self.grammar.closed_scopes.contains(&kind),
                ..Scope::default()
            });
        }
        self.looked_up_by_name(node);
        self.built_from(node);
        self.children(stand, role);
        if is_scope {
            self.close_scope();
        }
    }

    fn children(&mut self, parent: Stand, role: Role) {
        let children = stand::children_of(parent.node);
        self.decorated(&children);
        let (before, after): (Vec<_>, Vec<_>) = children
            .into_iter()
            .map(|child| (child.stand, self.role_of(parent, &child, role)))
            .partition(|(_, role)| *role == Role::Before);
        for (child, _) in before {
            self.visit(child, Role::Read);
        }
        for (child, role) in after {
            match role {
                Role::Outside => {
                    let inner = self.scopes.pop();
                    self.visit(child, Role::Read);
                    self.scopes.extend(inner);
                }
                Role::Apart => {
                    self.scopes.push(Scope::default());
                    self.visit(child, Role::Read);
                    self.close_scope();
                }
                role => self.visit(child, role),
            }
        }
    }

    /// The role of `child` in `parent`, whose own role is `role`.
    fn role_of(&self, parent: Stand, child: &Child, role: Role) -> Role {
        let (of, node) = (parent.node, child.stand.node);
        let is_expression = self.grammar.expressions.contains(&of.kind());
        if role == Role::Type && !is_expression {
            return Role::Type;
        }
        let mut rows = self.grammar.roles.iter().copied().flatten();
        let row = rows.find(|(kind, place, _)| *kind == of.kind() && child.is_at(*place, parent));
        match (row.map(|(_, _, told)| *told), role) {
            // `ns::run<f>()` calls `run` and reads `f`.
            (Some(Role::Member), Role::Callee) if node.child_count() > 0 => Role::Callee,
            // A name that is called or assigned is not read. What it is a member of still is.
            (Some(Role::Member), Role::Callee | Role::Bind | Role::Name) => Role::Skip,
            (Some(Role::Bind), _) if self.names_a_function(of) => Role::Skip,
            (Some(Role::Callee), _) if self.grammar.labels_name && is_named_by_its_labels(of) => {
                Role::Read
            }
            (Some(Role::Apart), Role::Name) => Role::Read,
            (Some(told), _) => told,
            (None, Role::Bind | Role::Name) if !is_expression => role,
            (None, Role::Named) if self.grammar.strings.contains(&node.kind()) => Role::Named,
            (None, Role::Callee) if self.grammar.transparent.contains(&of.kind()) => Role::Callee,
            (None, _) => Role::Read,
        }
    }

    /// `const f = () => ..`: the name is that of a function, which the graph holds, and not of a variable.
    fn names_a_function(&self, declarator: Node) -> bool {
        if self.grammar.function_values.is_empty() {
            return false;
        }
        let value = declarator.child_by_field_name("value");
        value.is_some_and(|value| self.grammar.function_values.contains(&value.kind()))
    }

    fn leaf(&mut self, stand: Stand, role: Role) {
        let node = stand.node;
        let is_name = self.grammar.names.contains(&node.kind());
        let is_string = self.grammar.strings.contains(&node.kind());
        let text = self.text(node);
        match role {
            Role::Bind => {
                if self.grammar.taken_when_bound.contains(&node.kind()) {
                    self.record(Name::Member(text.to_string()));
                }
                if let Some(scope) = self.scopes.last_mut() {
                    scope.bound.insert(text.to_string());
                }
            }
            Role::Free | Role::Around => {
                if let Some(scope) = self.scopes.last_mut() {
                    let names = match role {
                        Role::Free => &mut scope.free,
                        _ => &mut scope.around,
                    };
                    names.insert(text.to_string());
                }
            }
            Role::Read | Role::Named if is_name && self.grammar.reads_bare_names => self.bare(text),
            Role::Member | Role::Taken if !is_string => self.member(stand),
            Role::Word => self.bare(text),
            Role::Given if !self.is_bound_here(&Name::Bare(text.to_string())) => self.both(text),
            Role::Tag if is_name && !text.starts_with(char::is_lowercase) => self.bare(text),
            Role::Named if is_string => self.record(Name::Member(text.to_string())),
            _ => {}
        }
    }

    fn member(&mut self, stand: Stand) {
        let name = self.text(stand.node).to_string();
        let owner = stand.parent.and_then(|path| self.path_before(path));
        self.record(match owner {
            Some(owner) => Name::Path(owner.to_string(), name),
            None => Name::Member(name),
        });
    }

    /// A name alone. In the body of a class, or where a method is called without its object, it can be a method too.
    fn bare(&mut self, name: &str) {
        let in_class = match self.grammar.class_names_its_methods {
            true => self.scopes.iter().any(|scope| scope.is_of_a_class),
            false => self.scopes.last().is_some_and(|scope| scope.is_class),
        };
        self.record(match self.grammar.bare_is_member || in_class {
            true => Name::BareOrMember(name.to_string()),
            false => Name::Bare(name.to_string()),
        });
    }

    /// `void K::run() { .. }`: a function of a class whose body stands elsewhere.
    fn is_defined_outside(&self, node: Node) -> bool {
        let declarator = node.child_by_field_name("declarator");
        self.grammar.class_names_its_methods
            && declarator.is_some_and(|d| {
                let name = self.text(d).split('(').next();
                name.is_some_and(|name| name.contains("::"))
            })
    }

    /// A name that is itself a value: `:save` in Ruby, `@selector(save:)` in Objective-C.
    fn symbol(&mut self, node: Node) {
        let text = self.text(node);
        if let Some(selector) = text.strip_prefix("@selector(") {
            return self.looked_up(selector.trim_end_matches(')'));
        }
        let name = text;
        let is_part = |c: char| c == '_' || c.is_alphanumeric();
        let name = name.trim_start_matches(|c| !is_part(c));
        let end = name.find(|c| !is_part(c) && !matches!(c, '?' | '!' | '='));
        self.both(&name[..end.unwrap_or(name.len())]);
    }

    /// `Box<A>::new`: a constructor has the name of its type.
    fn constructor(&mut self, reference: Node) {
        let last = reference.child(reference.child_count().saturating_sub(1));
        let (Some(last), Some(of)) = (last, reference.named_child(0)) else {
            return;
        };
        if last.kind() != "new" {
            return;
        }
        let path = self.text(of);
        let path = path.split('<').next().unwrap_or(path);
        let name = path.rsplit('.').next().unwrap_or(path);
        self.record(Name::Member(name.to_string()));
    }

    /// `@app.route("/")`: a decorator is a function that is given the one it stands on, the last of `children`.
    fn decorated(&mut self, children: &[Child]) {
        let kinds = self.grammar.decorators;
        let mut decorators = children.iter().map(|child| child.stand.node);
        if !decorators.any(|d| kinds.contains(&d.kind()) && !self.is_inert(d)) {
            return;
        }
        let definition = children.last().map(|child| child.stand.node);
        if let Some(name) = definition.and_then(|d| d.child_by_field_name("name")) {
            self.bare(self.text(name));
        }
    }

    /// Whether a decorator hands its function to nobody.
    fn is_inert(&self, decorator: Node) -> bool {
        let text = self.text(decorator);
        let called = text.split('(').next().unwrap_or(text);
        let mut path = called.rsplit(['.', '@']).map(str::trim);
        let (name, owner) = (path.next(), path.next());
        name.is_some_and(|name| self.grammar.inert_decorators.contains(&name))
            || owner.is_some_and(|owner| self.grammar.marks == Some(owner))
    }

    /// The segment before the last one of a Rust path: the type or the module that holds the name.
    fn path_before(&self, whole: Node) -> Option<&'a str> {
        let path = whole.child_by_field_name("path")?;
        let owner = path.child_by_field_name("name").unwrap_or(path);
        let owner = self.text(owner.child_by_field_name("type").unwrap_or(owner));
        // `<T as Shape>::area` names no single type: any `area` can be it.
        let is_name = |c: char| c == '_' || c.is_alphanumeric();
        owner.chars().all(is_name).then_some(owner)
    }

    /// A name given as a string or a symbol, that of a function or of a method.
    fn both(&mut self, name: &str) {
        self.record(Name::Bare(name.to_string()));
        self.record(Name::Member(name.to_string()));
    }

    fn record(&mut self, name: Name) {
        if matches!(&name, Name::Member(member) if self.grammar.no_member == Some(member.as_str()))
        {
            return;
        }
        if self.grammar.binds_in_order {
            if !self.is_bound_here(&name) {
                self.found.insert(name);
            }
            return;
        }
        match self.scopes.last_mut() {
            Some(scope) => scope.read.insert(name),
            None => self.found.insert(name),
        };
    }

    /// Whether a variable of the name is already bound where the walk stands.
    fn is_bound_here(&self, name: &Name) -> bool {
        for scope in self.scopes.iter().rev() {
            if name.is_bound_in(scope) {
                return true;
            }
            if scope.is_closed {
                return false;
            }
        }
        false
    }

    /// Hands what a scope reads to the one around it, without the names that it binds itself. The smaller of the two sets
    /// goes into the other: in functions nested deep, a name is not moved once for each of them.
    fn close_scope(&mut self) {
        let Some(mut scope) = self.scopes.pop() else {
            return;
        };
        for name in std::mem::take(&mut scope.free) {
            self.found.extend(scope.take(&name));
        }
        if !scope.is_class {
            for name in std::mem::take(&mut scope.bound) {
                if !scope.around.contains(&name) {
                    scope.take(&name);
                }
            }
        }
        let outer = match self.scopes.last_mut() {
            Some(outer) => &mut outer.read,
            None => &mut self.found,
        };
        if outer.len() < scope.read.len() {
            std::mem::swap(outer, &mut scope.read);
        }
        outer.extend(scope.read);
    }
}

#[cfg(test)]
mod cost_tests;
#[cfg(test)]
mod handed_over_tests;
#[cfg(test)]
mod tests;
