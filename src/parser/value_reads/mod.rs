//! parser::value_reads: the names a file reads as values, without calling them (ADR-0068).
//!
//! `T[i]()`, `f()` on a variable, `getattr(o, "m")()` and `m.invoke(o)` call a function that the call does not name, so
//! no call site tells which one. The function itself has to be handed over first, and the source spells its name there:
//! in a table (`{"x": handler}`), as an argument (`register(handler)`), in an assignment, behind a dot
//! (`self.on_close`), or as a string given to a function that looks a member up by its name. This module collects these
//! names, one set for each file. `get_impact` does not say `exact` of a function whose name is in one of them.
//!
//! A name bound inside the function that reads it (a parameter, a local variable) is not collected there: it is another
//! thing. What stays out: the text of a macro definition, a name that the program computes, and a name that only a
//! macro which nobody expands turns into a call. `docs/limits.md` tells it to the reader.
//!
//! The walk is the same for every language; `grammars` has one row of data for each.

mod grammars;
mod rust_tokens;

use std::collections::{BTreeSet, HashSet};

use tree_sitter::Node;

use super::Language;
use grammars::{ValueGrammar, Where};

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
    };
    walk.visit(root, Role::Read);
    let spelled = walk.found.into_iter().flat_map(Name::spelled);
    // One line for each name where the graph keeps them.
    let is_name = |name: &String| !name.is_empty() && !name.contains(char::is_whitespace);
    spelled.filter(is_name).collect()
}

/// A name that is read, by how it is written.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Name {
    /// Alone: a function, or what the scope binds.
    Bare(String),
    /// Alone, where a method can be named without its object.
    BareOrMember(String),
    /// Behind the dot of a value or of a module.
    Member(String),
    /// After the segment of a path.
    Path(String, String),
}

impl Name {
    fn spelled(self) -> Vec<String> {
        match self {
            Name::Bare(name) => vec![name],
            Name::BareOrMember(name) => vec![format!(".{name}"), name],
            Name::Member(name) => vec![format!(".{name}")],
            Name::Path(owner, name) => vec![format!("{owner}::{name}")],
        }
    }

    fn is_bound_in(&self, scope: &Scope) -> bool {
        match self {
            Name::Bare(name) | Name::BareOrMember(name) => scope.bound.contains(name),
            Name::Member(_) | Name::Path(..) => false,
        }
    }
}

/// What a function binds and reads. A class body binds nothing that a function in it sees by its bare name.
#[derive(Default)]
struct Scope {
    is_class: bool,
    bound: HashSet<String>,
    read: BTreeSet<Name>,
}

struct Walk<'a> {
    source: &'a str,
    grammar: &'static ValueGrammar,
    scopes: Vec<Scope>,
    found: BTreeSet<Name>,
}

impl<'a> Walk<'a> {
    fn text(&self, node: Node) -> &'a str {
        &self.source[node.byte_range()]
    }

    /// Records what `node` reads, as `role` says. One frame for each level of the tree, which `MAX_TREE_DEPTH` bounds
    /// for every walk of the parser.
    fn visit(&mut self, node: Node, role: Role) {
        let kind = node.kind();
        if role == Role::Skip || self.grammar.skipped.contains(&kind) {
            return;
        }
        if self.grammar.decorators.contains(&kind) {
            self.decorated(node);
        }
        if self.grammar.symbols.contains(&kind) {
            return self.symbol(node);
        }
        if node.child_count() == 0 {
            return self.leaf(node, role);
        }
        if kind == rust_tokens::TOKEN_TREE {
            return self.tokens(node);
        }
        if self.grammar.references.contains(&kind) {
            self.constructor(node);
        }
        let is_class = self.grammar.classes.contains(&kind);
        let is_scope = is_class || self.grammar.scopes.contains(&kind);
        if is_scope {
            self.scopes.push(Scope {
                is_class,
                ..Scope::default()
            });
        }
        self.looked_up_by_name(node);
        let mut cursor = node.walk();
        for (index, child) in node.children(&mut cursor).enumerate() {
            if child.is_named() {
                self.visit(child, self.role_of(node, (index, child), role));
            }
        }
        if is_scope {
            self.close_scope();
        }
    }

    /// The role of the child at `index` of `parent`, whose own role is `role`.
    fn role_of(&self, parent: Node, (index, child): (usize, Node), role: Role) -> Role {
        let field = parent.field_name_for_child(index as u32);
        let is_there = |place: &Where| match *place {
            Where::Any => true,
            Where::Field(name) => field == Some(name),
            Where::Leaf => child.child_count() == 0,
            Where::First => parent.named_child(0).is_some_and(|c| c.id() == child.id()),
            Where::After(token) => child.prev_sibling().is_some_and(|c| c.kind() == token),
        };
        let mut rows = self.grammar.roles.iter().copied().flatten();
        let row = rows.find(|(kind, place, _)| *kind == parent.kind() && is_there(place));
        match (row.map(|(_, _, told)| *told), role) {
            // A name that is called or assigned is not read. What it is a member of still is.
            (Some(Role::Member), Role::Callee | Role::Bind | Role::Name) => Role::Skip,
            (Some(Role::Bind), _) if self.names_a_function(parent) => Role::Skip,
            (Some(told), _) => told,
            (None, Role::Bind | Role::Name) => role,
            (None, Role::Named) if self.grammar.strings.contains(&child.kind()) => Role::Named,
            (None, Role::Callee) if self.grammar.transparent.contains(&parent.kind()) => {
                Role::Callee
            }
            (None, _) => Role::Read,
        }
    }

    /// `const f = () => ..`: the name is that of a function, which the graph holds, and not of a variable.
    fn names_a_function(&self, declarator: Node) -> bool {
        let value = declarator.child_by_field_name("value");
        value.is_some_and(|value| self.grammar.function_values.contains(&value.kind()))
    }

    fn leaf(&mut self, node: Node, role: Role) {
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
            Role::Read | Role::Named if is_name && self.grammar.reads_bare_names => self.bare(text),
            Role::Member | Role::Taken if !is_string => self.member(node),
            Role::Tag if is_name && !text.starts_with(char::is_lowercase) => self.bare(text),
            Role::Named if is_string => self.record(Name::Member(text.to_string())),
            _ => {}
        }
    }

    fn member(&mut self, node: Node) {
        let name = self.text(node).to_string();
        self.record(match self.path_before(node) {
            Some(owner) => Name::Path(owner.to_string(), name),
            None => Name::Member(name),
        });
    }

    /// A name alone. In the body of a class, or where a method is called without its object, it can be a method too.
    fn bare(&mut self, name: &str) {
        let in_class = self.scopes.last().is_some_and(|scope| scope.is_class);
        self.record(match self.grammar.bare_is_member || in_class {
            true => Name::BareOrMember(name.to_string()),
            false => Name::Bare(name.to_string()),
        });
    }

    /// A name that is itself a value: `:save` in Ruby, `@selector(save:)` in Objective-C.
    fn symbol(&mut self, node: Node) {
        let text = self.text(node);
        let name = text.strip_prefix("@selector(").unwrap_or(text);
        let is_part = |c: char| c == '_' || c.is_alphanumeric();
        let name = name.trim_start_matches(|c| !is_part(c));
        let end = name.find(|c| !is_part(c) && !matches!(c, '?' | '!' | '='));
        self.both(&name[..end.unwrap_or(name.len())]);
    }

    /// `Box<A>::new`: a constructor has the name of its type.
    fn constructor(&mut self, reference: Node) {
        let Some(path) = self.text(reference).strip_suffix("::new") else {
            return;
        };
        let path = path.split('<').next().unwrap_or(path);
        let name = path.rsplit('.').next().unwrap_or(path);
        self.record(Name::Member(name.to_string()));
    }

    /// `@app.route("/")`: a decorator is a function that is given the one it stands on.
    fn decorated(&mut self, decorator: Node) {
        let text = self.text(decorator);
        let called = text.split('(').next().unwrap_or(text);
        let mut path = called.rsplit(['.', '@']).map(str::trim);
        let is_inert = path
            .next()
            .is_some_and(|name| self.grammar.inert_decorators.contains(&name));
        if is_inert
            || path
                .next()
                .is_some_and(|name| self.grammar.marks == Some(name))
        {
            return;
        }
        let mut next = decorator.next_named_sibling();
        while let Some(node) = next {
            if let Some(name) = node.child_by_field_name("name") {
                return self.bare(self.text(name));
            }
            next = node.next_named_sibling();
        }
    }

    /// The segment before the last one of a Rust path: the type or the module that holds the name.
    fn path_before(&self, name: Node) -> Option<&'a str> {
        let path = name.parent()?.child_by_field_name("path")?;
        let owner = path.child_by_field_name("name").unwrap_or(path);
        let owner = self.text(owner.child_by_field_name("type").unwrap_or(owner));
        // `<T as Shape>::area` names no single type: any `area` can be it.
        let is_name = |c: char| c == '_' || c.is_alphanumeric();
        owner.chars().all(is_name).then_some(owner)
    }

    /// `getattr(o, "m")`: the strings given to a function that finds a member by its name.
    fn looked_up_by_name(&mut self, call: Node) {
        if self.grammar.finders.is_empty() {
            return;
        }
        let rows = self.grammar.roles.iter().copied().flatten();
        let mut callee = rows.filter_map(|(kind, place, role)| match place {
            Where::Field(field) if *kind == call.kind() && *role == Role::Callee => {
                call.child_by_field_name(field)
            }
            Where::First if *kind == call.kind() && *role == Role::Callee => call.named_child(0),
            _ => None,
        });
        let Some(callee) = callee.next() else {
            return;
        };
        let spelled = self.text(callee);
        let name = spelled.rsplit(|c: char| c != '_' && !c.is_alphanumeric());
        if !name
            .take(1)
            .any(|name| self.grammar.finders.contains(&name))
        {
            return;
        }
        let mut cursor = call.walk();
        for part in call.children(&mut cursor).filter(|c| *c != callee) {
            // The arguments, then an argument, then the parts of its string.
            self.strings_below(part, 3);
        }
    }

    fn strings_below(&mut self, node: Node, levels: usize) {
        if self.grammar.strings.contains(&node.kind()) {
            return self.both(self.text(node));
        }
        if levels == 0 {
            return;
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            self.strings_below(child, levels - 1);
        }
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
        match self.scopes.last_mut() {
            Some(scope) => scope.read.insert(name),
            None => self.found.insert(name),
        };
    }

    /// Hands what a scope reads to the one around it, without the names that it binds itself.
    fn close_scope(&mut self) {
        let Some(mut scope) = self.scopes.pop() else {
            return;
        };
        let read = std::mem::take(&mut scope.read);
        for name in read {
            if scope.is_class || !name.is_bound_in(&scope) {
                self.record(name);
            }
        }
    }
}

#[cfg(test)]
mod tests;
