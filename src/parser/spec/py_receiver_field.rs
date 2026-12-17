//! Narrow Python field proof. An ordinary no-base wrapper initializes one
//! attribute in a trivial __init__; no other source-visible write may replace it.
//! Reflection and effects of external code are outside this source-only model.

use super::owner::is_mangled;
use super::{text, within, FileFacts, PyReceiverScopes, Span};
use tree_sitter::Node;

pub(super) struct FieldInit {
    name: String,
    target: String,
    write: usize,
}

fn only_child(node: Node<'_>) -> Option<Node<'_>> {
    let mut cursor = node.walk();
    let mut children = node
        .named_children(&mut cursor)
        .filter(|n| n.kind() != "comment");
    let child = children.next()?;
    children.next().is_none().then_some(child)
}

/// Ordinary explicit dictionary escape forms. Unknown owners mean a direct
/// escape can alias the initialized field; do not make a whole-program claim
/// about aliases of reflection functions or effects of external code.
/// source: Python built-in function reference (vars, getattr) and data model
/// section 3.2 (instance dictionaries).
pub(super) fn exposes_instance_dict(source: &str, call: Node<'_>) -> bool {
    let (Some(mut function), Some(args)) = (
        call.child_by_field_name("function"),
        call.child_by_field_name("arguments"),
    ) else {
        return false;
    };
    while function.kind() == "parenthesized_expression" {
        let Some(inner) = only_child(function) else {
            return false;
        };
        function = inner;
    }
    let identifier = match function.kind() {
        "identifier" => function,
        "attribute" => {
            let Some(name) = function.child_by_field_name("attribute") else {
                return false;
            };
            name
        }
        _ => return false,
    };
    let mut cursor = args.walk();
    let mut arguments = args
        .named_children(&mut cursor)
        .filter(|n| n.kind() != "comment");
    match text(source, identifier) {
        "vars" => arguments.next().is_some(),
        "getattr" | "setattr" | "delattr" => arguments
            .nth(1)
            .is_some_and(|name| is_dict_literal(source, name)),
        // Bound and unbound forms put the attribute in different slots.
        "__getattribute__" | "__setattr__" | "__delattr__" => {
            arguments.take(2).any(|name| is_dict_literal(source, name))
        }
        _ => false,
    }
}

fn is_dict_literal(source: &str, mut name: Node<'_>) -> bool {
    while name.kind() == "parenthesized_expression" {
        let Some(inner) = only_child(name) else {
            return false;
        };
        name = inner;
    }
    if name.kind() != "string" || name.named_child_count() != 3 {
        return false;
    }
    let mut cursor = name.walk();
    let content = name
        .named_children(&mut cursor)
        .find(|node| node.kind() == "string_content");
    content.is_some_and(|node| text(source, node) == "__dict__")
}

// source: tree-sitter-python 0.25.0 node-types.json, function_definition,
// assignment, attribute, call and their named fields.
pub(super) fn field_init(source: &str, class: Node<'_>) -> Option<FieldInit> {
    let body = class.child_by_field_name("body")?;
    let mut cursor = body.walk();
    let ctor = body.named_children(&mut cursor).find(|member| {
        member.kind() == "function_definition"
            && member
                .child_by_field_name("name")
                .is_some_and(|n| text(source, n) == "__init__")
    })?;
    let self_name = only_child(ctor.child_by_field_name("parameters")?)?;
    if self_name.kind() != "identifier" || ctor.child_by_field_name("return_type").is_some() {
        return None;
    }
    let statement = only_child(ctor.child_by_field_name("body")?)?;
    let assignment = only_child(statement)?;
    if statement.kind() != "expression_statement"
        || assignment.kind() != "assignment"
        || assignment.child_by_field_name("type").is_some()
    {
        return None;
    }
    let left = assignment.child_by_field_name("left")?;
    let right = assignment.child_by_field_name("right")?;
    if left.kind() != "attribute"
        || right.kind() != "call"
        || right.child_by_field_name("arguments")?.named_child_count() != 0
    {
        return None;
    }
    let object = left.child_by_field_name("object")?;
    let target = right.child_by_field_name("function")?;
    if object.kind() != "identifier"
        || text(source, object) != text(source, self_name)
        || target.kind() != "identifier"
        || text(source, target) == text(source, self_name)
        // The class context also applies inside this method body. The literal
        // identifier is not the global name Python will look up.
        || is_mangled(text(source, target))
    {
        return None;
    }
    Some(FieldInit {
        name: text(source, left.child_by_field_name("attribute")?).to_owned(),
        target: text(source, target).to_owned(),
        write: left.start_byte(),
    })
}

impl FileFacts {
    pub(super) fn proven_field_owner(
        &self,
        wrapper: &str,
        field: &str,
        method: &str,
        outer: Span,
    ) -> Option<String> {
        let class = self.sole_class(wrapper)?;
        let init = class.field.as_ref()?;
        if field.starts_with("__")
            || self.instance_dict_visible
            || class.decorated
            || !class.module_level
            || !class.bases.as_ref()?.is_empty()
            || init.name != field
            || self.unique_field_write.get(field).copied().flatten() != Some(init.write)
            || !self.is_the_file_class(wrapper, outer)
            || self.cached_method_owner(wrapper, "__init__").as_deref() != Some(wrapper)
            || !self.is_the_file_class(&init.target, outer)
            // Attribute writes are tracked by name, not proven owner, so any
            // source-visible installation of a construction or lookup hook
            // makes this field-chain proof ambiguous.
            || ["__setattr__", "__getattr__", "__getattribute__", "__new__"]
                .into_iter()
                .any(|name| self.attribute_writes.contains(name))
            || [field, "__slots__", "__setattr__", "__getattr__"]
                .into_iter()
                .any(|name| {
                    super::within(self.occurrences(name), class.span)
                        .iter()
                        .any(|o| o.member.is_some())
                })
        {
            return None;
        }
        self.cached_method_owner(&init.target, method)
    }
}

impl PyReceiverScopes {
    pub(crate) fn field_chain_properties(
        &mut self,
        source: &str,
        call: Node<'_>,
    ) -> Vec<(String, String)> {
        self.field_chain_owner(source, call)
            .map_or_else(Vec::new, |owner| {
                vec![
                    ("receiver_hint".to_owned(), owner),
                    (
                        "receiver_hint_via".to_owned(),
                        crate::graph_store::RECEIVER_HINT_VIA_PY_FIELD_CHAIN.to_owned(),
                    ),
                ]
            })
    }

    fn field_chain_owner(&mut self, source: &str, call: Node<'_>) -> Option<String> {
        let function = call.child_by_field_name("function")?;
        if function.kind() != "attribute" {
            return None;
        }
        let receiver = function.child_by_field_name("object")?;
        if receiver.kind() != "attribute" {
            return None;
        }
        let object = receiver.child_by_field_name("object")?;
        if object.kind() != "identifier" {
            return None;
        }
        let field = text(source, receiver.child_by_field_name("attribute")?);
        let method = text(source, function.child_by_field_name("attribute")?);
        let facts = self.facts(source, call);
        if facts.star_import {
            return None;
        }
        let &(inner, outer) = facts.calls.get(&call.id())?;
        let [binding] = within(facts.names.get(text(source, object))?, inner) else {
            return None;
        };
        facts.proven_field_owner(binding.constructor.as_deref()?, field, method, outer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn namespace_accesses_suppress_only_explicit_dict_escapes() {
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&tree_sitter_python::LANGUAGE.into())
            .unwrap();
        for (middle, proven) in [
            ("", true),
            (
                "    lookup = getattr\n    getattr(w, 'not_the_field', None)\n    vars()\n",
                true,
            ),
            ("    d = w.__dict__\n    d.update(base=Other())\n", false),
            ("    del w.__dict__['base']\n", false),
            (
                "    fields = (vars)(w)\n    fields['base'] = Other()\n",
                false,
            ),
            (
                "    fields = builtins.getattr(w, r'__dict__')\n    fields['base'] = Other()\n",
                false,
            ),
            (
                "    fields = w.__getattribute__('__dict__')\n    fields['base'] = Other()\n",
                false,
            ),
            (
                "    fields = object.__getattribute__(w, '__dict__')\n    fields['base'] = Other()\n",
                false,
            ),
            ("    Worker.__getattribute__ = redirect\n", false),
            ("    Worker.__getattr__ = redirect\n", false),
            ("    Worker.__new__ = factory\n", false),
        ] {
            let source = format!(
                "class Base:\n    def greet(self):\n        return 1\n\nclass Worker:\n    def __init__(self):\n        self.base = Base()\n\ndef go():\n    w = Worker()\n{middle}    return w.base.greet()\n"
            );
            let tree = parser.parse(&source, None).unwrap();
            assert!(!tree.root_node().has_error(), "{middle}");
            let call = tree
                .root_node()
                .descendant_for_byte_range(
                    source.len() - "w.base.greet()\n".len(),
                    source.len() - 1,
                )
                .unwrap();
            assert_eq!(call.kind(), "call");
            let hint = PyReceiverScopes::default().field_chain_properties(&source, call);
            assert_eq!(!hint.is_empty(), proven, "{middle}");
        }
    }
}
