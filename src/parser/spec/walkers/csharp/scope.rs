//! What the names of a C# body stand for, as far as one file says it (ADR-0069).
//!
//! The value of an expression is written as a *chain*: where it comes from, then each step to it. The resolver, which
//! sees every file, follows it to a type. `resolver::csharp::values` reads what this module writes:
//!
//! | text | the value |
//! |---|---|
//! | `:List<Foo>` | of a type that the source writes |
//! | `this`, `base` | the object, and the object as its base class |
//! | `=name`, `=name(2)`, `=name<T>(λ1;?)` | a name that is no local one, and a call of it with two arguments |
//! | `…\\|.name`, `…\\|.name(2)` | a member of the value before, and a call of it |
//! | `…\\|in.0.F(λ1)`, `~\\|in.0.F(1)` | the first parameter of the method that such a call names, on a value or not |
//! | `…\\|λ0` | the first parameter of the function that a delegate holds |
//! | `…\|??`, `…\|many` | the value once it is not null, and an array of such values |
//! | `…\|[]`, `…\\|each`, `…\\|await` | an element by index, one of a `foreach`, the result of a task |

use std::collections::HashMap;

use tree_sitter::Node;

use super::targets::shapes;
use super::text::{child, type_arguments, type_text};
use crate::parser::node_text;

pub(super) const STEP: char = '|';

/// The longest chain kept. A longer one is an expression of its own kind (a fluent description of a model), which the
/// resolver would leave open at the first step it does not know.
// source: ADR-0069, a bound on the size of a graph row.
const LONGEST_CHAIN: usize = 400;

/// The local names in reach, the innermost block last.
#[derive(Default)]
pub(super) struct Scope {
    blocks: Vec<HashMap<String, Option<String>>>,
    /// The value that stands before the `?.` of the conditional accesses around, the innermost last.
    conditional: Vec<Option<String>>,
}

impl Scope {
    pub(super) fn enter(&mut self) {
        self.blocks.push(HashMap::new());
    }

    pub(super) fn leave(&mut self) {
        self.blocks.pop();
    }

    /// Declares `name`; `None` when the file does not say what it holds.
    pub(super) fn bind(&mut self, name: String, value: Option<String>) {
        if self.blocks.is_empty() {
            self.enter();
        }
        if let Some(block) = self.blocks.last_mut() {
            block.insert(name, value);
        }
    }

    pub(super) fn bind_type(&mut self, name: String, type_text: &str) {
        let value = (!type_text.is_empty()).then(|| format!(":{type_text}"));
        self.bind(name, value);
    }

    /// `None` for a name that is no local one.
    pub(super) fn local(&self, name: &str) -> Option<&Option<String>> {
        self.blocks.iter().rev().find_map(|block| block.get(name))
    }

    pub(super) fn enter_conditional(&mut self, value: Option<String>) {
        self.conditional.push(value);
    }

    pub(super) fn leave_conditional(&mut self) {
        self.conditional.pop();
    }

    /// The value before the nearest `?.`.
    pub(super) fn conditional_value(&self) -> Option<String> {
        self.conditional.last().cloned().flatten()
    }

    /// The chain of `node`, an expression; `None` when the file does not say what it is.
    pub(super) fn chain(&mut self, source: &str, node: Node) -> Option<String> {
        let chain = self.unbounded(source, node)?;
        (chain.len() <= LONGEST_CHAIN).then_some(chain)
    }

    fn unbounded(&mut self, source: &str, node: Node) -> Option<String> {
        let field = |name: &str| node.child_by_field_name(name);
        let of_type = |it: Node| Some(type_text(source, it)).filter(|it| !it.is_empty());
        match node.kind() {
            "this" | "base" => Some(node.kind().to_string()),
            "identifier" => {
                let name = node_text(source, node);
                match self.local(&name) {
                    Some(value) => value.clone(),
                    None => Some(format!("={name}")),
                }
            }
            "generic_name" | "alias_qualified_name" => of_type(node).map(|it| format!("={it}")),
            "predefined_type" => of_type(node).map(|it| format!("={it}")),
            "string_literal"
            | "interpolated_string_expression"
            | "verbatim_string_literal"
            | "raw_string_literal" => Some(":string".to_string()),
            "integer_literal" => Some(integer_type(&node_text(source, node))),
            "real_literal" => Some(real_type(&node_text(source, node))),
            "boolean_literal" => Some(":bool".to_string()),
            "character_literal" => Some(":char".to_string()),
            "parenthesized_expression" | "checked_expression" | "postfix_unary_expression" => {
                self.chain(source, node.named_child(0)?)
            }
            "await_expression" => self.step(source, node.named_child(0)?, "await"),
            "typeof_expression" => Some(":System.Type".to_string()),
            "object_creation_expression"
            | "cast_expression"
            | "default_expression"
            | "array_creation_expression" => of_type(field("type")?).map(|it| format!(":{it}")),
            "as_expression" => of_type(field("right")?).map(|it| format!(":{it}")),
            "assignment_expression" => self.chain(source, field("left")?),
            "element_access_expression" => self.step(source, field("expression")?, "[]"),
            "conditional_expression" => {
                let one = field("consequence").and_then(|it| self.chain(source, it));
                let other = field("alternative").and_then(|it| self.chain(source, it));
                same_owner(one, other)
            }
            "binary_expression" => self.binary(source, node),
            "implicit_array_creation_expression" => {
                let all = child(node, "initializer_expression")?;
                self.step(source, all.named_child(0)?, "many")
            }
            _ => self.accessed(source, node),
        }
    }

    /// A member of a value, or the result of a call.
    fn accessed(&mut self, source: &str, node: Node) -> Option<String> {
        let field = |name: &str| node.child_by_field_name(name);
        match node.kind() {
            "member_access_expression" => {
                let member = member_name(source, field("name")?)?;
                self.step(source, field("expression")?, &format!(".{member}"))
            }
            "member_binding_expression" => {
                let member = member_name(source, field("name")?)?;
                let before = self.conditional.last()?.clone()?;
                Some(format!("{before}{STEP}.{member}"))
            }
            "conditional_access_expression" => {
                let before = self.chain(source, field("condition")?);
                self.enter_conditional(before);
                let last = node.named_child(last_child(node)?);
                let value = last.and_then(|it| self.chain(source, it));
                self.leave_conditional();
                value
            }
            "invocation_expression" => {
                let called = self.chain(source, field("function")?)?;
                // A local that is called is a delegate, of which the chain says no result.
                let is_name = field("function").is_some_and(|it| it.kind() == "identifier");
                if is_name && !called.starts_with('=') {
                    return None;
                }
                if called == "=nameof" {
                    return Some(":string".to_string());
                }
                Some(format!("{called}({})", shapes(source, &arguments(node))))
            }
            _ => None,
        }
    }

    fn step(&mut self, source: &str, before: Node, step: &str) -> Option<String> {
        let before = self.chain(source, before)?;
        Some(format!("{before}{STEP}{step}"))
    }

    /// Text added to text is text, and `a ?? b` is `a`; the file does not say the type of other operators.
    fn binary(&mut self, source: &str, node: Node) -> Option<String> {
        let operator = node.child_by_field_name("operator")?;
        let left = self.chain(source, node.child_by_field_name("left")?);
        match operator.kind() {
            "??" => left.map(|it| format!("{it}{STEP}??")),
            "+" => {
                let right = self.chain(source, node.child_by_field_name("right")?);
                let is_text = |it: &Option<String>| it.as_deref() == Some(":string");
                (is_text(&left) || is_text(&right)).then(|| ":string".to_string())
            }
            "==" | "!=" | "<" | ">" | "<=" | ">=" | "&&" | "||" => Some(":bool".to_string()),
            _ => None,
        }
    }
}

/// The value of `c ? a : b`: the one value of both, or one of two members of the same type (`Color.Red`).
fn same_owner(one: Option<String>, other: Option<String>) -> Option<String> {
    let (one, other) = (one?, other?);
    let owner = |it: &str| it.rsplit_once(STEP).map(|(owner, _)| owner.to_string());
    let is_type = owner(&one)
        .is_some_and(|it| it.starts_with('=') && it[1..].starts_with(char::is_uppercase));
    (one == other || (is_type && owner(&one) == owner(&other))).then_some(one)
}

/// The index of the last named child.
pub(super) fn last_child(node: Node) -> Option<u32> {
    u32::try_from(node.named_child_count().checked_sub(1)?).ok()
}

/// `name` or `name<T>`.
fn member_name(source: &str, name: Node) -> Option<String> {
    match name.kind() {
        "generic_name" => {
            let plain = node_text(source, name.named_child(0)?);
            Some(format!("{plain}{}", type_arguments(source, name)))
        }
        _ => Some(node_text(source, name)),
    }
}

/// The argument nodes of a call or a creation.
pub(super) fn arguments(call: Node) -> Vec<Node> {
    let list = call.child_by_field_name("arguments");
    let list = list.or_else(|| super::text::child(call, "argument_list"));
    list.map(|it| super::text::children(it, "argument"))
        .unwrap_or_default()
}

/// source: ECMA-334 §6.4.5.3 (integer literals).
fn integer_type(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let is_hexadecimal = lower.starts_with("0x");
    let suffix: String = lower
        .chars()
        .rev()
        .take_while(|c| matches!(c, 'u' | 'l'))
        .collect();
    let digits = lower.trim_end_matches(['u', 'l']).replace('_', "");
    let value = match is_hexadecimal {
        true => i64::from_str_radix(digits.trim_start_matches("0x"), 16).ok(),
        false => digits.parse::<i64>().ok(),
    };
    let fits = value.is_some_and(|it| i32::try_from(it).is_ok());
    match (suffix.as_str(), fits) {
        ("", true) => ":int",
        ("l", _) => ":long",
        _ => ":number",
    }
    .to_string()
}

/// source: ECMA-334 §6.4.5.4 (real literals): `double` without a suffix.
fn real_type(text: &str) -> String {
    match text.chars().last() {
        Some('m' | 'M') => ":decimal",
        Some('f' | 'F') => ":float",
        _ => ":double",
    }
    .to_string()
}
