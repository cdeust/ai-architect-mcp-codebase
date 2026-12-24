//! What a file says of each class that it declares: its members, its base, and whether a constructor replaces `this`.

use std::collections::{HashMap, HashSet};

use tree_sitter::Node;

use super::field_chain;
use super::member_write::identifier_key;
use super::pass::Frame;
use super::syntax::{text, CLASS_KINDS, FUNCTION_KINDS};

#[derive(Default)]
pub(super) struct ClassFacts {
    /// Exact spelling in the graph's qualified name, not the lexical identity key.
    pub(super) graph_name: String,
    /// Names of the class's `static` methods and fields.
    pub(super) statics: HashSet<String>,
    /// Ordinary instance methods and whether their name is declared exactly once.
    pub(super) methods: HashMap<String, bool>,
    /// A declaration with no class/member feature that can replace an inherited member.
    pub(super) plain_for_inheritance: bool,
    /// A constructor of the class returns a value (it may replace `this`).
    pub(super) ctor_returns_value: bool,
    pub(super) base: Base,
    pub(super) field: Option<field_chain::FieldInit>,
}

#[derive(Default)]
pub(super) enum Base {
    #[default]
    None,
    /// `extends B` with `B` a plain identifier.
    Named(String),
    /// `extends <expression>`: a mixin call, a member access, ...
    Unknown,
}

/// Records the class `n` declares under its name: a class declaration or a
/// named class expression, and a `const T = class {..}` declarator.
pub(super) fn record_class(
    source: &str,
    frame: &Frame<'_>,
    classes: &mut HashMap<String, Vec<ClassFacts>>,
) {
    let n = frame.node;
    let (name, class) = if CLASS_KINDS.contains(&n.kind()) {
        (n.child_by_field_name("name"), n)
    } else if n.kind() == "variable_declarator" {
        match n.child_by_field_name("value") {
            Some(v) if v.kind() == "class" => (n.child_by_field_name("name"), v),
            _ => return,
        }
    } else {
        return;
    };
    let Some(name) = name else {
        return;
    };
    let at_module = frame.parent.is_some_and(|p| {
        p.kind() == "program"
            || (p.kind() == "export_statement"
                && frame.grandparent.is_some_and(|pp| pp.kind() == "program")
                && !p.children(&mut p.walk()).any(|t| t.kind() == "decorator"))
    });
    let graph_name = text(source, name);
    let Some(identity) = identifier_key(graph_name) else {
        return;
    };
    classes
        .entry(identity.into_owned())
        .or_default()
        .push(class_facts(source, class, at_module, graph_name));
}

fn class_facts(source: &str, class: Node, at_module: bool, graph_name: &str) -> ClassFacts {
    let mut facts = ClassFacts {
        graph_name: graph_name.to_owned(),
        ..ClassFacts::default()
    };
    let mut cursor = class.walk();
    facts.plain_for_inheritance = class.kind() == "class_declaration"
        && at_module
        && !class
            .named_children(&mut cursor)
            .any(|c| c.kind() == "decorator");
    for heritage in class
        .named_children(&mut cursor)
        .filter(|c| c.kind() == "class_heritage")
    {
        let mut inner = heritage.walk();
        for clause in heritage
            .named_children(&mut inner)
            .filter(|c| c.kind() == "extends_clause")
        {
            facts.base = match clause.child_by_field_name("value") {
                Some(v) if v.kind() == "identifier" => identifier_key(text(source, v))
                    .map_or(Base::Unknown, |name| Base::Named(name.into_owned())),
                _ => Base::Unknown,
            };
        }
    }
    let Some(body) = class.child_by_field_name("body") else {
        return facts;
    };
    // The field-chain proof keeps its existing plain declaration boundary;
    // escaped lexical class names are needed here only for inheritance.
    facts.field = field_chain::field_init(
        source,
        body,
        facts.plain_for_inheritance && !graph_name.contains('\\'),
    );
    let mut cursor = body.walk();
    for member in body.named_children(&mut cursor) {
        if !matches!(member.kind(), "method_definition" | "comment") {
            facts.plain_for_inheritance = false;
        }
        if !matches!(
            member.kind(),
            "method_definition" | "public_field_definition"
        ) {
            continue;
        }
        let Some(key) = member.child_by_field_name("name") else {
            continue;
        };
        let name = text(source, key);
        let plain_name = key.kind() == "property_identifier" && !name.contains('\\');
        let mut tokens = member.walk();
        let is_static = member.children(&mut tokens).any(|t| t.kind() == "static");
        if !plain_name
            || name == "constructor"
            || member.child_by_field_name("body").is_none()
            || member
                .children(&mut tokens)
                .any(|t| matches!(t.kind(), "get" | "set" | "decorator"))
        {
            facts.plain_for_inheritance = false;
        } else if !is_static && member.kind() == "method_definition" {
            facts
                .methods
                .entry(name.to_string())
                .and_modify(|unique| *unique = false)
                .or_insert(true);
        }
        if is_static {
            facts.statics.insert(name.to_string());
        } else if member.kind() == "method_definition" && may_name_constructor(source, key) {
            facts.ctor_returns_value |= member
                .child_by_field_name("body")
                .is_some_and(returns_value);
        }
    }
    facts
}

/// A non-computed instance method can be the constructor even when quoted.
/// Leave unproved string escapes conservative without treating computed keys as constructors.
fn may_name_constructor(source: &str, key: Node) -> bool {
    let name = text(source, key);
    match key.kind() {
        "property_identifier" => identifier_key(name).is_none_or(|name| name == "constructor"),
        "string" => name
            .get(1..name.len().saturating_sub(1))
            .is_none_or(|name| {
                !name.is_empty() && identifier_key(name).is_none_or(|name| name == "constructor")
            }),
        _ => false,
    }
}

/// True when a `return <value>;` of `body` itself (not of a nested function or
/// class) exists.
fn returns_value(body: Node) -> bool {
    let mut stack = vec![body];
    while let Some(n) = stack.pop() {
        if n.kind() == "return_statement" && n.named_child_count() > 0 {
            return true;
        }
        let mut cursor = n.walk();
        for c in n.children(&mut cursor) {
            if !FUNCTION_KINDS.contains(&c.kind()) && !CLASS_KINDS.contains(&c.kind()) {
                stack.push(c);
            }
        }
    }
    false
}
