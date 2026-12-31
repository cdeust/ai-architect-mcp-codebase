//! The type that a place of the source asks for (ADR-0069): what `new()` creates there, and what the parameters of a
//! function written there are.

use tree_sitter::Node;

use super::bodies::Body;
use super::scope::{arguments, last_child, STEP};
use super::text::{children, type_arguments, type_text};
use crate::parser::spec::csharp::modifiers;
use crate::parser::{node_field_text, node_text};

impl Body<'_, '_> {
    /// The chain of the type that the place of `node` asks for.
    pub(super) fn asked_of(&mut self, node: Node) -> Option<String> {
        let source = self.walk.source;
        let holder = node.parent()?;
        let written = |it: Node| {
            Some(type_text(source, it))
                .filter(|it| !it.is_empty())
                .map(|it| format!(":{it}"))
        };
        match holder.kind() {
            "argument" => self.parameter_of(holder),
            "conditional_expression" | "parenthesized_expression" => self.asked_of(holder),
            "variable_declarator" => written(holder.parent()?.child_by_field_name("type")?),
            "property_declaration" => written(holder.child_by_field_name("type")?),
            "assignment_expression" => self.assigned(holder),
            "initializer_expression" => self.filled(node, holder.parent()?),
            "return_statement" | "arrow_expression_clause" if !self.returns.is_empty() => {
                Some(format!(":{}", self.returns))
            }
            _ => None,
        }
    }

    /// The type of an element between the braces of what `maker` creates: `new List<Foo> { new(1) }` calls `Add`, and
    /// an array takes its elements. source: ECMA-334 §12.8.16.4 (collection initializers), §17.7 (array initializers).
    fn filled(&mut self, element: Node, maker: Node) -> Option<String> {
        let made = self.made(maker)?;
        if made.starts_with(':') && made.ends_with("[]") {
            return Some(format!("{made}{STEP}each"));
        }
        let shape = function_shape(self.walk.source, element).unwrap_or_else(|| "1".to_string());
        Some(format!("{made}{STEP}in.0.Add({shape})"))
    }

    /// The value on the left of an assignment; `new Foo { Bar = … }` assigns a member of what it creates.
    fn assigned(&mut self, assignment: Node) -> Option<String> {
        let source = self.walk.source;
        let left = assignment.child_by_field_name("left")?;
        let around = assignment
            .parent()
            .filter(|it| it.kind() == "initializer_expression");
        match around.filter(|_| left.kind() == "identifier") {
            Some(around) => {
                let made = self.made(around.parent()?)?;
                Some(format!("{made}{STEP}.{}", node_text(source, left)))
            }
            None => self.scope.chain(source, left),
        }
    }

    /// The type of what an initialiser fills.
    fn made(&mut self, node: Node) -> Option<String> {
        match node.kind() {
            "object_creation_expression" | "array_creation_expression" => {
                self.scope.chain(self.walk.source, node)
            }
            "implicit_object_creation_expression" => self.asked_of(node),
            "variable_declarator" => {
                let of = node.parent()?.child_by_field_name("type")?;
                Some(format!(":{}", type_text(self.walk.source, of)))
            }
            _ => None,
        }
    }

    /// The parameter that takes `argument`: `{the value}|in.0.F(λ1)`, and `~|in.0.F(1)` for a call without a value.
    pub(super) fn parameter_of(&mut self, argument: Node) -> Option<String> {
        let source = self.walk.source;
        let call = argument.parent()?.parent()?;
        let given = arguments(call);
        let place = given.iter().position(|it| *it == argument)?.to_string();
        let name = node_field_text(source, argument, "name");
        let at = if name.is_empty() { place } else { name };
        let (on, called) = match call.kind() {
            "invocation_expression" => self.called_on(call)?,
            "object_creation_expression" => (self.scope.chain(source, call)?, "new".to_string()),
            "implicit_object_creation_expression" => (self.asked_of(call)?, "new".to_string()),
            "constructor_initializer" => {
                let is_base = super::text::child(call, "base").is_some();
                (
                    if is_base { "base" } else { "this" }.to_string(),
                    "new".to_string(),
                )
            }
            _ => return None,
        };
        Some(format!(
            "{on}{STEP}in.{at}.{called}({})",
            shapes(source, &given)
        ))
    }

    /// The value a call is made on, `~` without one, and the name it calls.
    fn called_on(&mut self, call: Node) -> Option<(String, String)> {
        let source = self.walk.source;
        let function = call.child_by_field_name("function")?;
        let name = function.child_by_field_name("name").unwrap_or(function);
        let text = match name.kind() {
            "generic_name" => {
                let plain = node_text(source, name.named_child(0)?);
                format!("{plain}{}", type_arguments(source, name))
            }
            "identifier" => node_text(source, name),
            _ => return None,
        };
        let on = match function.kind() {
            "identifier" if self.scope.local(&text).is_some() => return None,
            "identifier" | "generic_name" => "~".to_string(),
            "member_access_expression" => {
                let before = function.child_by_field_name("expression")?;
                self.scope.chain(source, before)?
            }
            "member_binding_expression" => self.scope.conditional_value()?,
            _ => return None,
        };
        Some((on, text))
    }
}

/// The arguments of a call inside a chain: how many they are, or `λ1;?` when one is a function written in place and
/// each stands where its parameter does.
pub(super) fn shapes(source: &str, arguments: &[Node]) -> String {
    let functions: Vec<Option<String>> = arguments
        .iter()
        .map(|it| {
            last_child(*it)
                .and_then(|at| it.named_child(at))
                .and_then(|it| function_shape(source, it))
        })
        .collect();
    let is_named = |it: &Node| !node_field_text(source, *it, "name").is_empty();
    match functions.iter().any(Option::is_some) && !arguments.iter().any(is_named) {
        false => arguments.len().to_string(),
        true => {
            let all = functions
                .into_iter()
                .map(|it| it.unwrap_or_else(|| "?".to_string()));
            all.collect::<Vec<_>>().join(";")
        }
    }
}

/// `λ2`, a function written in place that has two parameters: `λ2=` when it gives a value, `λ2!` when it gives none.
/// `None` for any other expression.
pub(super) fn function_shape(source: &str, node: Node) -> Option<String> {
    if !matches!(
        node.kind(),
        "lambda_expression" | "anonymous_method_expression"
    ) {
        return None;
    }
    let count = match node.child_by_field_name("parameters") {
        Some(list) if list.kind() == "parameter_list" => {
            super::text::parameters(source, list).len().to_string()
        }
        Some(_) => "1".to_string(),
        // `delegate { … }` fits any list of parameters.
        None => String::new(),
    };
    let body = node
        .child_by_field_name("body")
        .or_else(|| super::text::child(node, "block"));
    let gives = match body {
        Some(body) if body.kind() == "block" => {
            match (returns_a_value(body), ends_by_throwing(body)) {
                (true, _) => "=",
                (false, true) => "",
                // `async () => { … }` gives a task, or nothing.
                (false, false) if modifiers(source, node).contains(&"async") => "",
                (false, false) => "!",
            }
        }
        Some(body) if can_stand_alone(body) => "",
        Some(_) => "=",
        None => "",
    };
    Some(format!("λ{count}{gives}"))
}

/// Whether an expression can be a statement, and so the body of a function that gives nothing.
// source: ECMA-334 §13.7 (expression statements).
fn can_stand_alone(expression: Node) -> bool {
    matches!(
        expression.kind(),
        "invocation_expression"
            | "assignment_expression"
            | "await_expression"
            | "object_creation_expression"
            | "implicit_object_creation_expression"
            | "conditional_access_expression"
            | "postfix_unary_expression"
            | "prefix_unary_expression"
            | "throw_expression"
    )
}

fn returns_a_value(body: Node) -> bool {
    let mut stack = vec![body];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "return_statement" if node.named_child_count() > 0 => return true,
            "lambda_expression" | "anonymous_method_expression" | "local_function_statement" => {
                continue
            }
            _ => {}
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    false
}

fn ends_by_throwing(body: Node) -> bool {
    last_child(body)
        .and_then(|at| body.named_child(at))
        .is_some_and(|it| it.kind() == "throw_statement")
        && children(body, "return_statement").is_empty()
}
