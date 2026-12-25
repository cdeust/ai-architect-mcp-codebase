//! Same-file proof for a single ordinary readonly field with a direct initializer.
//! Explicit writes are checked across the file, including through aliases. This
//! source-only proof does not infer effects of arbitrary external calls.

use super::class_facts::Base;
use super::facts::{within, FileFacts};
use super::member_write::identifier_key;
use super::syntax::{text, Span};
use super::{declaration_reaches, ReceiverScopes};
use tree_sitter::Node;

pub(super) struct FieldInit {
    name: String,
    target: String,
}

// source: tree-sitter-typescript 0.23.2 node-types.json: public_field_definition
// name/value, new_expression constructor/arguments, class_body members.
pub(super) fn field_init(source: &str, body: Node, plain_class: bool) -> Option<FieldInit> {
    if !plain_class {
        return None;
    }
    let mut cursor = body.walk();
    let mut members = body
        .named_children(&mut cursor)
        .filter(|n| n.kind() != "comment");
    let field = members.next()?;
    if field.kind() != "public_field_definition" || members.next().is_some() {
        return None;
    }
    let mut tokens = field.walk();
    let mut readonly = false;
    for token in field.children(&mut tokens) {
        match token.kind() {
            "readonly" => readonly = true,
            "static" | "decorator" | "?" | "!" => return None,
            _ => {}
        }
    }
    if !readonly {
        return None;
    }
    let name = field.child_by_field_name("name")?;
    let value = field.child_by_field_name("value")?;
    let target = value.child_by_field_name("constructor")?;
    if name.kind() != "property_identifier"
        || value.kind() != "new_expression"
        || target.kind() != "identifier"
        || value.child_by_field_name("arguments")?.named_child_count() != 0
    {
        return None;
    }
    let name = text(source, name);
    let target = text(source, target);
    if name.contains('\\') || target.contains('\\') {
        return None;
    }
    Some(FieldInit {
        name: name.to_owned(),
        target: target.to_owned(),
    })
}

impl ReceiverScopes {
    /// Distinct from imported and ordinary local hints: this only recognizes
    /// a two-part member receiver with a definite same-file readonly field.
    pub(crate) fn field_chain_properties(
        &mut self,
        source: &str,
        call_node: Node<'_>,
    ) -> Vec<(String, String)> {
        self.field_chain_owner(source, call_node)
            .map_or_else(Vec::new, |owner| {
                vec![
                    ("receiver_hint".to_owned(), owner),
                    (
                        "receiver_hint_via".to_owned(),
                        crate::graph_store::RECEIVER_HINT_VIA_TS_FIELD_CHAIN.to_owned(),
                    ),
                ]
            })
    }

    fn field_chain_owner(&mut self, source: &str, call_node: Node<'_>) -> Option<String> {
        let function = call_node.child_by_field_name("function")?;
        let chain = function.child_by_field_name("object")?;
        if function.kind() != "member_expression"
            || chain.kind() != "member_expression"
            || function.child_by_field_name("optional_chain").is_some()
            || chain.child_by_field_name("optional_chain").is_some()
        {
            return None;
        }
        let receiver = chain.child_by_field_name("object")?;
        if receiver.kind() != "identifier" {
            return None;
        }
        let name = identifier_key(text(source, receiver))?;
        let field = text(source, chain.child_by_field_name("property")?);
        let method = text(source, function.child_by_field_name("property")?);
        let facts = self.facts(source, call_node);
        let &(inner, outer) = facts.calls.get(&call_node.id())?;
        let [only] = within(facts.names.get(name.as_ref())?, inner) else {
            return None;
        };
        let declared = only.declared.as_ref()?;
        if !declaration_reaches(declared, call_node) {
            return None;
        }
        facts.proven_field_owner(declared.constructor.as_deref()?, field, method, outer)
    }
}

impl FileFacts {
    pub(super) fn proven_field_owner(
        &self,
        wrapper: &str,
        field: &str,
        method: &str,
        outer: Span,
    ) -> Option<String> {
        if self.prototype_observed
            || self.unknown_field_write
            || self.written_field_keys.contains(field)
            || self.written_field_keys.contains(method)
            || self.rebound(wrapper, outer)
        {
            return None;
        }
        let [class] = self.classes.get(wrapper)?.as_slice() else {
            return None;
        };
        let init = class.field.as_ref()?;
        if !matches!(class.base, Base::None)
            || init.name != field
            || self.rebound(&init.target, outer)
        {
            return None;
        }
        let [target] = self.classes.get(&init.target)?.as_slice() else {
            return None;
        };
        (matches!(target.base, Base::None)
            && target.plain_for_inheritance
            // Inheritance uses a lexical key for escaped declarations.
            // A readonly field chain still needs the exact, plain graph name.
            && target.graph_name == init.target
            && !target.statics.contains(method)
            && target.methods.get(method) == Some(&true))
        .then(|| init.target.clone())
    }
}
