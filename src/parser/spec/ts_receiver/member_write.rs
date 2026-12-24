//! Explicit writes to a member of a plain local receiver in TS/JS.
//!
//! The single fact pass also records these writes: `const x = new T()`
//! fixes the binding, not `x.m` if a write may replace it. A write through an
//! unknown subscript cannot prove that any given member keeps its value.
//! As with rebinding, any write in the function is conservative evidence,
//! including writes in a nested closure. Aliases and effects of arbitrary
//! calls are not inferred by this syntactic check.
//!
//! source: tree-sitter-typescript 0.23.2 node-types.json, TypeScript and TSX:
//! member_expression.object/property; subscript_expression.object/index;
//! assignment_expression.left; augmented_assignment_expression.left;
//! update_expression.argument; unary_expression.argument/operator;
//! for_in_statement.left; assignment_pattern.left; pair_pattern.value.

use super::pass::Frame;
use super::syntax::{is_field_of, operand, text, Span, TARGET_WRAPPER_KINDS};
use std::{borrow::Cow, collections::HashMap};
use tree_sitter::Node;

#[derive(Default)]
pub(super) struct MemberWrites {
    by_receiver: HashMap<String, ReceiverWrites>,
    by_this_owner: HashMap<usize, ReceiverWrites>,
    unknown_receiver: Vec<usize>,
}

#[derive(Default)]
struct ReceiverWrites {
    by_member: HashMap<String, Vec<usize>>,
    unknown: Vec<usize>,
}

impl MemberWrites {
    pub(super) fn record(&mut self, source: &str, frame: &Frame<'_>) {
        let n = frame.node;
        if !matches!(n.kind(), "member_expression" | "subscript_expression") || !is_write(frame) {
            return;
        }
        let Some(object) = n.child_by_field_name("object").and_then(written_receiver) else {
            return;
        };
        let writes = if object.kind() == "this" {
            let Some(owner) = frame.this_owner else {
                return;
            };
            self.by_this_owner.entry(owner).or_default()
        } else {
            let Some(identity) = identifier_key(text(source, object)) else {
                self.unknown_receiver.push(n.start_byte());
                return;
            };
            self.by_receiver.entry(identity.into_owned()).or_default()
        };
        match member(source, n) {
            Some(m) => writes
                .by_member
                .entry(m.to_owned())
                .or_default()
                .push(n.start_byte()),
            None => writes.unknown.push(n.start_byte()),
        }
    }

    pub(super) fn sort(&mut self) {
        self.unknown_receiver.sort_unstable();
        for writes in self
            .by_receiver
            .values_mut()
            .chain(self.by_this_owner.values_mut())
        {
            writes.unknown.sort_unstable();
            for positions in writes.by_member.values_mut() {
                positions.sort_unstable();
            }
        }
    }

    pub(super) fn may_replace(&self, receiver: &str, member: &str, scope: Span) -> bool {
        let Some(member) = identifier_key(member) else {
            return true;
        };
        in_scope(&self.unknown_receiver, scope)
            || self.by_receiver.get(receiver).is_some_and(|writes| {
                in_scope(&writes.unknown, scope)
                    || writes
                        .by_member
                        .get(member.as_ref())
                        .is_some_and(|positions| in_scope(positions, scope))
            })
    }

    pub(super) fn class_may_replace(&self, owner: usize, member: &str) -> bool {
        let Some(member) = identifier_key(member) else {
            return true;
        };
        self.by_this_owner.get(&owner).is_some_and(|writes| {
            !writes.unknown.is_empty() || writes.by_member.contains_key(member.as_ref())
        })
    }
}

/// Distinguish a known property write, a dynamic write, and a non-write.
pub(super) fn write_key<'s>(source: &'s str, frame: &Frame<'_>) -> Option<Option<&'s str>> {
    let n = frame.node;
    (matches!(n.kind(), "member_expression" | "subscript_expression") && is_write(frame))
        .then(|| member(source, n))
}

fn in_scope(positions: &[usize], (start, end): Span) -> bool {
    positions
        .get(positions.partition_point(|&p| p < start))
        .is_some_and(|&p| p < end)
}

/// `Frame.target` already propagates the outermost assignment-preserving
/// wrapper (e.g. `(x.m)` and `x.m!`) during the canonical pass.
fn is_write(frame: &Frame<'_>) -> bool {
    let Some((parent, target)) = frame.target else {
        return false;
    };
    let is_field = |field| is_field_of(parent, field, target);
    match parent.kind() {
        "assignment_expression"
        | "augmented_assignment_expression"
        | "assignment_pattern"
        | "for_in_statement" => is_field("left"),
        "update_expression" => is_field("argument"),
        "unary_expression" => {
            is_field("argument")
                && parent
                    .child_by_field_name("operator")
                    .is_some_and(|op| op.kind() == "delete")
        }
        "pair_pattern" => is_field("value"),
        "array_pattern" | "rest_pattern" => true,
        _ => false,
    }
}

/// Resolve an assignment's receiver through the same identity-preserving
/// wrappers already recognized for its target: e.g. `(x).m` and `x!.m`.
fn written_receiver(mut object: Node<'_>) -> Option<Node<'_>> {
    while TARGET_WRAPPER_KINDS.contains(&object.kind()) {
        object = operand(object)?;
    }
    matches!(object.kind(), "identifier" | "this").then_some(object)
}

fn member<'s>(source: &'s str, node: Node) -> Option<&'s str> {
    let key = if node.kind() == "member_expression" {
        text(source, node.child_by_field_name("property")?)
    } else {
        let index = node.child_by_field_name("index")?;
        if index.kind() != "string" {
            return None;
        }
        let literal = text(source, index);
        let quote = literal.chars().next()?;
        if !matches!(quote, '\'' | '"') {
            return None;
        }
        literal.strip_prefix(quote)?.strip_suffix(quote)?
    };
    // Escape syntax is legal in both dot names and string keys, e.g.
    // `x.r\u0075n`. Do not treat the raw spelling as another member. A key
    // we do not decode is recorded as unknown, just like a dynamic subscript.
    (!key.contains('\\')).then_some(key)
}

/// Compare receiver identifiers by their scalar values, not by whether the
/// source spelled a scalar with an escape. The common unescaped path borrows.
/// Invalid spellings in a recovered tree have no decoded key.
/// source: ECMA-262 https://tc39.es/ecma262/#sec-identifier-names
pub(super) fn identifier_key(raw: &str) -> Option<Cow<'_, str>> {
    if raw.is_empty() {
        None
    } else if raw.contains('\\') {
        decode_identifier(raw).map(Cow::Owned)
    } else {
        Some(Cow::Borrowed(raw))
    }
}

fn decode_identifier(mut rest: &str) -> Option<String> {
    let mut decoded = String::new();
    while let Some((head, sequence)) = rest.split_once('\\') {
        decoded.push_str(head);
        let hex = sequence.strip_prefix('u')?;
        let (digits, suffix) = if let Some(braced) = hex.strip_prefix('{') {
            braced.split_once('}')?
        } else {
            (hex.get(..4)?, hex.get(4..)?)
        };
        if !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return None;
        }
        decoded.push(char::from_u32(u32::from_str_radix(digits, 16).ok()?)?);
        rest = suffix;
    }
    decoded.push_str(rest);
    Some(decoded)
}

#[cfg(test)]
mod tests {
    use super::identifier_key;

    #[test]
    fn identifier_keys_decode_scalars_but_never_normalize() {
        assert_eq!(
            identifier_key(r"Ch\u006fsen"),
            identifier_key(r"Ch\u{6f}sen")
        );
        assert_eq!(identifier_key(r"Ch\u006fsen"), identifier_key("Chosen"));
        assert_ne!(identifier_key(r"\u212A"), identifier_key("K"));
        assert_eq!(identifier_key(r"\uD800"), None);
    }
}
