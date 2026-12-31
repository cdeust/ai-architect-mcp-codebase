//! The calls of a C# body, and the local names on the way to them (ADR-0069).

use tree_sitter::Node;

use super::scope::{arguments, last_child, Scope, STEP};
use super::targets::function_shape;
use super::text::{child, parameter, parameters, type_arguments, type_text, Parameter};
use super::{Caller, Declaration, Walk};
use crate::parser::spec::csharp::modifiers;
use crate::parser::{node_field_text, node_text, LABEL_FUNCTION};

/// The longest text kept of one argument; past it the argument is unknown.
// source: ADR-0069, a bound on the size of a graph row, as `scope::LONGEST_CHAIN`.
const LONGEST_ARGUMENT: usize = 120;

/// What the file does not say of an argument.
const UNKNOWN: &str = "?";

/// One walk of one body.
pub(super) struct Body<'w, 'a> {
    pub(super) walk: &'w mut Walk<'a>,
    pub(super) caller: Caller<'w>,
    pub(super) scope: Scope,
    /// The written return type of the member, for `return new();`.
    pub(super) returns: String,
}

impl Body<'_, '_> {
    pub(super) fn bind_parameters(&mut self, parameters: &[Parameter]) {
        for it in parameters {
            self.scope.bind_type(it.name.clone(), &it.type_text);
        }
    }

    /// precondition: the tree is no deeper than `MAX_TREE_DEPTH`, which `parse_csharp` checks.
    pub(super) fn visit(&mut self, node: Node) {
        match node.kind() {
            "local_function_statement" => self.local_function(node),
            "lambda_expression" | "anonymous_method_expression" => self.lambda(node),
            "block"
            | "for_statement"
            | "using_statement"
            | "fixed_statement"
            | "switch_section"
            | "switch_expression_arm"
            | "catch_clause"
            | "query_expression"
            | "accessor_declaration" => {
                self.scope.enter();
                self.visit_children(node);
                self.scope.leave();
            }
            "foreach_statement" => self.foreach(node),
            "variable_declaration" => self.variables(node),
            "conditional_access_expression" => self.conditional_access(node),
            "invocation_expression" => self.invocation(node),
            "object_creation_expression" => {
                let created = node.child_by_field_name("type");
                let created = created.map(|it| type_text(self.walk.source, it));
                self.creation(
                    node,
                    created
                        .filter(|it| !it.is_empty())
                        .map(|it| format!(":{it}")),
                );
                self.visit_children(node);
            }
            "implicit_object_creation_expression" => {
                let target = self.asked_of(node);
                self.creation(node, target);
                self.visit_children(node);
            }
            _ => {
                self.visit_children(node);
                self.bind_name(node);
                self.method_by_name(node);
            }
        }
    }

    fn visit_children(&mut self, node: Node) {
        let mut cursor = node.walk();
        let inner: Vec<Node> = node.named_children(&mut cursor).collect();
        for it in inner {
            self.visit(it);
        }
    }

    /// A pattern, an `out` argument, the variable of a `catch` or of a query: a name with a type, or with none.
    fn bind_name(&mut self, node: Node) {
        let source = self.walk.source;
        let named = node
            .child_by_field_name("name")
            .filter(|it| it.kind() == "identifier");
        match (node.kind(), named) {
            (
                "declaration_pattern"
                | "declaration_expression"
                | "recursive_pattern"
                | "catch_declaration",
                Some(name),
            ) => {
                let of = node.child_by_field_name("type");
                let of = of.map(|it| type_text(source, it)).unwrap_or_default();
                // `out var it`: the parameter says the type.
                let around = node.parent().filter(|it| it.kind() == "argument");
                match around.filter(|_| of.is_empty()) {
                    Some(argument) => {
                        let asked = self.parameter_of(argument);
                        self.scope.bind(node_text(source, name), asked);
                    }
                    None => self.scope.bind_type(node_text(source, name), &of),
                }
            }
            ("var_pattern" | "let_clause" | "parenthesized_variable_designation", _) => {
                let mut cursor = node.walk();
                let names: Vec<Node> = node.named_children(&mut cursor).collect();
                for it in names.into_iter().filter(|it| it.kind() == "identifier") {
                    self.scope.bind(node_text(source, it), None);
                }
            }
            ("from_clause", Some(name)) => {
                let written = node
                    .child_by_field_name("type")
                    .map(|it| type_text(source, it));
                let of = last_child(node).and_then(|it| node.named_child(it));
                let element = of.and_then(|it| self.scope.chain(source, it));
                let value = match written.filter(|it| !it.is_empty()) {
                    Some(written) => Some(format!(":{written}")),
                    None => element.map(|it| format!("{it}|each")),
                };
                self.scope.bind(node_text(source, name), value);
            }
            _ => {}
        }
    }

    fn foreach(&mut self, node: Node) {
        let source = self.walk.source;
        let field = |name: &str| node.child_by_field_name(name);
        self.scope.enter();
        if let Some(of) = field("right") {
            self.visit(of);
        }
        if let Some(left) = field("left") {
            let written = field("type").map(|it| type_text(source, it));
            let value = match written.filter(|it| !it.is_empty()) {
                Some(written) => Some(format!(":{written}")),
                None => {
                    let of = field("right").and_then(|it| self.scope.chain(source, it));
                    of.map(|it| format!("{it}|each"))
                }
            };
            match left.kind() {
                "identifier" => self.scope.bind(node_text(source, left), value),
                _ => self.visit(left),
            }
        }
        if let Some(body) = field("body") {
            self.visit(body);
        }
        self.scope.leave();
    }

    fn variables(&mut self, node: Node) {
        let source = self.walk.source;
        let written = node.child_by_field_name("type");
        let written = written.map(|it| type_text(source, it)).unwrap_or_default();
        for declared in super::text::children(node, "variable_declarator") {
            self.visit_children(declared);
            self.method_by_name(declared);
            let name = node_field_text(source, declared, "name");
            let first = last_child(declared).and_then(|it| declared.named_child(it));
            let value = match written.is_empty() {
                false => Some(format!(":{written}")),
                true => first.and_then(|it| self.scope.chain(source, it)),
            };
            self.scope.bind(name, value);
        }
    }

    fn lambda(&mut self, node: Node) {
        let source = self.walk.source;
        let asked = self.asked_of(node);
        let taken = |at: usize| asked.as_ref().map(|it| format!("{it}{STEP}λ{at}"));
        self.scope.enter();
        match node.child_by_field_name("parameters") {
            Some(list) if list.kind() == "parameter_list" => {
                for (at, it) in parameters(source, list).into_iter().enumerate() {
                    match it.type_text.is_empty() {
                        true => self.scope.bind(it.name, taken(at)),
                        false => self.scope.bind_type(it.name, &it.type_text),
                    }
                }
            }
            Some(one) => self.scope.bind(node_text(source, one), taken(0)),
            None => {}
        }
        // What a lambda returns is not what the member around it returns.
        let returns = std::mem::take(&mut self.returns);
        if let Some(body) = node.child_by_field_name("body") {
            self.visit(body);
        } else {
            self.visit_children(node);
        }
        self.returns = returns;
        self.scope.leave();
    }

    /// A local function is a function of its own, which only its body can call: its id lies under that of the member.
    fn local_function(&mut self, node: Node) {
        let source = self.walk.source;
        let list = node.child_by_field_name("parameters");
        let taken = list.map(|it| parameters(source, it)).unwrap_or_default();
        let returns = node.child_by_field_name("type");
        let returns = returns.map(|it| type_text(source, it)).unwrap_or_default();
        let is_async = modifiers(source, node).contains(&"async").to_string();
        let declaration = Declaration {
            label: LABEL_FUNCTION,
            visibility: "private".to_string(),
            properties: vec![
                ("return_type".to_string(), returns.clone()),
                ("is_async".to_string(), is_async),
            ],
        };
        let id = self.walk.define(node, declaration, self.caller.id);
        let Some(id) = id else {
            return;
        };
        self.scope.enter();
        self.bind_parameters(&taken);
        let outer = std::mem::replace(&mut self.returns, returns);
        let caller = Caller {
            id: &id,
            ..self.caller
        };
        let mut inner = Body {
            walk: &mut *self.walk,
            caller,
            scope: std::mem::take(&mut self.scope),
            returns: std::mem::take(&mut self.returns),
        };
        if let Some(body) = node.child_by_field_name("body") {
            inner.visit(body);
        }
        self.scope = std::mem::take(&mut inner.scope);
        self.returns = outer;
        self.scope.leave();
    }

    fn conditional_access(&mut self, node: Node) {
        let Some(condition) = node.child_by_field_name("condition") else {
            return self.visit_children(node);
        };
        self.visit(condition);
        let before = self.scope.chain(self.walk.source, condition);
        self.scope.enter_conditional(before);
        let mut cursor = node.walk();
        let inner: Vec<Node> = node.named_children(&mut cursor).collect();
        for it in inner.into_iter().filter(|it| *it != condition) {
            self.visit(it);
        }
        self.scope.leave_conditional();
    }

    fn invocation(&mut self, node: Node) {
        let source = self.walk.source;
        let Some(called) = node.child_by_field_name("function") else {
            return self.visit_children(node);
        };
        // `nameof(x)` calls nothing. source: ECMA-334 §12.8.23.
        if called.kind() == "identifier" && node_text(source, called) == "nameof" {
            return;
        }
        let (shape, receiver) = match called.kind() {
            "identifier" => match self.scope.local(&node_text(source, called)) {
                // A delegate in a local variable: no method has that name here.
                Some(_) => return self.visit_children(node),
                None => ("direct", None),
            },
            "generic_name" => ("direct", None),
            "member_access_expression" | "alias_qualified_name" => {
                let before = called.child_by_field_name("expression");
                ("member", before.and_then(|it| self.scope.chain(source, it)))
            }
            // `a?.F()`: the value before `?.` is that of the access around.
            "member_binding_expression" => ("member", self.scope.conditional_value()),
            _ => return self.visit_children(node),
        };
        let name = called.child_by_field_name("name").unwrap_or(called);
        let generics = match name.kind() {
            "generic_name" => type_arguments(source, name),
            _ => String::new(),
        };
        let shape = format!("{shape}{generics}({})", self.argument_texts(node));
        self.walk.call(node, &self.caller, receiver, shape);
        self.visit_children(node);
    }

    pub(super) fn creation(&mut self, node: Node, target: Option<String>) {
        let shape = format!("new({})", self.argument_texts(node));
        self.walk.call(node, &self.caller, target, shape);
    }

    /// `:int;name~=x;λ1`: what is known of each argument, in order.
    pub(super) fn argument_texts(&mut self, call: Node) -> String {
        let texts: Vec<String> = arguments(call)
            .into_iter()
            .map(|it| self.argument(it))
            .collect();
        texts.join(";")
    }

    fn argument(&mut self, node: Node) -> String {
        let source = self.walk.source;
        let name = node_field_text(source, node, "name");
        let value = last_child(node).and_then(|it| node.named_child(it));
        let text = value.and_then(|value| match value.kind() {
            "lambda_expression" | "anonymous_method_expression" => function_shape(source, value),
            "declaration_expression" => {
                let of = value
                    .child_by_field_name("type")
                    .map(|it| type_text(source, it));
                of.filter(|it| !it.is_empty()).map(|it| format!(":{it}"))
            }
            "null_literal" => Some("null".to_string()),
            _ => self.scope.chain(source, value),
        });
        let text = text.filter(|it| it.len() <= LONGEST_ARGUMENT);
        let text = text.unwrap_or_else(|| UNKNOWN.to_string());
        match name.is_empty() {
            true => text,
            false => format!("{name}~{text}"),
        }
    }

    /// A method given by its name (`list.Select(Parse)`, `Changed += OnChanged`): the delegate calls it later. Only a
    /// name of the type itself, which the file declares, is told from a field.
    fn method_by_name(&mut self, node: Node) {
        let value = match node.kind() {
            "argument" | "variable_declarator" | "return_statement" | "arrow_expression_clause" => {
                last_child(node).and_then(|it| node.named_child(it))
            }
            "assignment_expression" => node.child_by_field_name("right"),
            _ => return,
        };
        let Some(value) = value else {
            return;
        };
        let name = match value.kind() {
            "identifier" => value,
            "member_access_expression" => {
                let of = value.child_by_field_name("expression");
                match (of.map(|it| it.kind()), value.child_by_field_name("name")) {
                    (Some("this"), Some(name)) => name,
                    _ => return,
                }
            }
            _ => return,
        };
        let text = node_text(self.walk.source, name);
        if name.kind() != "identifier"
            || Some(value) == node.child_by_field_name("name")
            || !self.caller.methods.contains(&text)
            || (value.kind() == "identifier" && self.scope.local(&text).is_some())
        {
            return;
        }
        self.walk
            .call(name, &self.caller, None, "group".to_string());
    }

    /// The accessors, or the one expression, of a property or an indexer.
    pub(super) fn accessors(&mut self, node: Node) {
        let returns = self.returns.clone();
        self.scope.bind_type("value".to_string(), &returns);
        for part in ["accessors", "value"] {
            if let Some(it) = node.child_by_field_name(part) {
                self.visit(it);
            }
        }
    }

    /// `: this(1)` and `: base(1)` of a constructor.
    pub(super) fn initializer(&mut self, constructor: Node) {
        let Some(node) = child(constructor, "constructor_initializer") else {
            return;
        };
        let to_base = child(node, "base").is_some();
        let target = if to_base { "base" } else { "this" };
        self.creation(node, Some(target.to_string()));
        self.visit_children(node);
    }
}

/// The parameters of `node`, with the receiver of the `extension` block around it first.
pub(super) fn taken(source: &str, node: Node, block: Option<Node>) -> Vec<Parameter> {
    let list = node.child_by_field_name("parameters");
    let receiver = block.and_then(|it| child(it, "receiver_parameter"));
    let mut all = Vec::new();
    all.extend(receiver.map(|it| parameter(source, it).into_receiver()));
    all.extend(list.map(|it| parameters(source, it)).unwrap_or_default());
    all
}
