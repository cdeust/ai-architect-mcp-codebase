//! The namespaces and types of a C# file, and its top-level statements (ADR-0069).

use std::collections::HashSet;

use tree_sitter::Node;

use super::text::{child, children, parameters, signature, type_parameters, type_text, Parameter};
use super::{Declaration, Walk};
use crate::parser::spec::csharp::{modifiers, written_visibility, CSHARP_SPEC};
use crate::parser::spec::walkers::{imports, line_of};
use crate::parser::{
    node_field_text, node_text, ExtractedNode, ExtractedRef, LABEL_ENUM, LABEL_FIELD,
    LABEL_FUNCTION, LABEL_MODULE, LABEL_STRUCT, LABEL_TRAIT, LABEL_TYPE_ALIAS,
};

/// The type a member belongs to.
pub(super) struct Owner<'o, 't> {
    pub(super) id: &'o str,
    /// The names of its methods and of those of the types around it.
    pub(super) methods: &'o HashSet<String>,
    pub(super) is_interface: bool,
    /// The parameters of its primary constructor, which its members can read.
    pub(super) primary: Option<Node<'t>>,
    /// The receiver of the `extension` block around the member.
    pub(super) extended: Option<Node<'t>>,
}

pub(super) fn property(name: &str, value: impl Into<String>) -> (String, String) {
    (name.to_string(), value.into())
}

impl<'a> Walk<'a> {
    /// The namespaces, usings and types directly under `parent`.
    pub(super) fn declarations(&mut self, parent: Node, scope: &str) {
        let mut cursor = parent.walk();
        let inner: Vec<Node> = parent.named_children(&mut cursor).collect();
        for node in inner {
            match node.kind() {
                "using_directive" => self.using(node, scope),
                "namespace_declaration" | "file_scoped_namespace_declaration" => {
                    let Some(id) = self.namespace(node, scope) else {
                        continue;
                    };
                    let body = node.child_by_field_name("body").unwrap_or(node);
                    self.declarations(body, &id);
                }
                _ => {
                    self.type_declaration(node, scope, &HashSet::new());
                }
            }
        }
    }

    fn using(&mut self, node: Node, scope: &str) {
        if self
            .declared
            .insert(node.start_byte(), String::new())
            .is_none()
        {
            imports::walk_imports(&CSHARP_SPEC, &mut self.ctx, node, scope);
        }
    }

    /// `{scope}::{A.B}`; a namespace inside another adds its name to it, so that an id always holds the full name.
    fn namespace(&mut self, node: Node, scope: &str) -> Option<String> {
        let name = node_text(self.source, node.child_by_field_name("name")?);
        let name: String = name.split_whitespace().collect();
        let id = match scope == self.ctx.file_path {
            true => format!("{scope}::{name}"),
            false => format!("{scope}.{name}"),
        };
        if self.ctx.emitted_qns.insert(id.clone()) {
            self.ctx.nodes.push(ExtractedNode {
                label: LABEL_MODULE.to_string(),
                name: id.rsplit("::").next().unwrap_or(&name).to_string(),
                qualified_name: id.clone(),
                start_line: line_of(node),
                end_line: super::end_line_of(node),
                visibility: String::new(),
                properties: Vec::new(),
            });
            self.ctx.refs.push(ExtractedRef {
                kind: "Defines".to_string(),
                from_qualified_name: self.ctx.file_path.to_string(),
                to_qualified_name: id.clone(),
            });
        }
        Some(id)
    }

    /// A class, structure, record, interface, enumeration or delegate; `false` for any other node.
    pub(super) fn type_declaration(
        &mut self,
        node: Node,
        scope: &str,
        around: &HashSet<String>,
    ) -> bool {
        let spec = &CSHARP_SPEC;
        let is = |kinds: &[&str]| kinds.contains(&node.kind());
        if is(spec.type_decl_node_kinds) {
            self.delegate(node, scope);
            return true;
        }
        let label = match () {
            () if is(spec.class_node_kinds) => LABEL_STRUCT,
            () if is(spec.interface_node_kinds) => LABEL_TRAIT,
            () if is(spec.enum_node_kinds) => LABEL_ENUM,
            () => return false,
        };
        let primary = child(node, "parameter_list");
        let given = primary
            .map(|it| parameters(self.source, it))
            .unwrap_or_default();
        let declaration = Declaration {
            label,
            visibility: written_visibility(self.source, node, silent_visibility(node)),
            properties: vec![
                property("bases", self.bases(node)),
                property("signature", self.type_signature(node, &given)),
            ],
        };
        let Some(id) = self.define(node, declaration, scope) else {
            return true;
        };
        let body = body_of(node);
        let methods = self.names_in_reach(around, body);
        let owner = Owner {
            id: &id,
            methods: &methods,
            is_interface: label == LABEL_TRAIT,
            primary,
            extended: None,
        };
        if node.kind() == "record_declaration" {
            self.record_properties(primary, &given, &owner);
        }
        self.primary_base(node, &owner);
        if let Some(body) = body {
            self.members(body, &owner);
        }
        true
    }

    /// The names that can stand for a method in the code of `body`.
    fn names_in_reach(&self, around: &HashSet<String>, body: Option<Node>) -> HashSet<String> {
        let own = body
            .into_iter()
            .flat_map(|it| method_names(self.source, it));
        let all = around.iter().chain(&self.local_functions).cloned();
        all.chain(own).collect()
    }

    fn type_signature(&self, node: Node, given: &[Parameter]) -> String {
        let mut words = modifiers(self.source, node);
        words.retain(|word| matches!(*word, "static" | "partial" | "abstract" | "sealed"));
        if child(node, "parameter_list").is_some() {
            words.push("primary");
        }
        if node.kind() == "struct_declaration" || child(node, "struct").is_some() {
            words.push("struct");
        }
        signature(&words, &type_parameters(self.source, node), given)
    }

    /// The written base types, without arguments, `Base<T>,IFoo`.
    fn bases(&self, node: Node) -> String {
        let Some(list) = child(node, "base_list") else {
            return String::new();
        };
        let mut cursor = list.walk();
        let types = list.named_children(&mut cursor).map(|it| match it.kind() {
            "primary_constructor_base_type" => {
                let of = it.child_by_field_name("type").or_else(|| it.named_child(0));
                of.map(|it| type_text(self.source, it)).unwrap_or_default()
            }
            _ => type_text(self.source, it),
        });
        let types: Vec<String> = types.filter(|it| !it.is_empty()).collect();
        types.join(",")
    }

    fn delegate(&mut self, node: Node, scope: &str) {
        let returns = node
            .child_by_field_name("type")
            .or_else(|| node.child_by_field_name("returns"));
        let returns = returns
            .map(|it| type_text(self.source, it))
            .unwrap_or_default();
        let list = node
            .child_by_field_name("parameters")
            .or_else(|| child(node, "parameter_list"));
        let given = list
            .map(|it| parameters(self.source, it))
            .unwrap_or_default();
        let generics = type_parameters(self.source, node);
        let declaration = Declaration {
            label: LABEL_TYPE_ALIAS,
            visibility: String::new(),
            properties: vec![property(
                "target_type",
                format!("delegate {}{returns}", signature(&[], &generics, &given)),
            )],
        };
        self.define(node, declaration, scope);
    }

    /// Each parameter of a record is a public property too. source: ECMA-334 §15.16, C# 9 records.
    fn record_properties(&mut self, list: Option<Node>, given: &[Parameter], owner: &Owner) {
        let nodes = list.map(|it| children(it, "parameter")).unwrap_or_default();
        for (node, parameter) in nodes.into_iter().zip(given) {
            let declaration = Declaration {
                label: LABEL_FIELD,
                visibility: "public".to_string(),
                properties: vec![property("type_annotation", parameter.type_text.clone())],
            };
            self.define(node, declaration, owner.id);
        }
    }

    /// `class A(int x) : Base(x)`: the initialisation of `A` calls a constructor of `Base`.
    fn primary_base(&mut self, node: Node, owner: &Owner) {
        let Some(list) = child(node, "base_list") else {
            return;
        };
        let holder = child(list, "primary_constructor_base_type").unwrap_or(list);
        if child(holder, "argument_list").is_none() {
            return;
        }
        let source = self.source;
        let of = holder
            .child_by_field_name("type")
            .or_else(|| holder.named_child(0));
        let target = of.map(|it| format!(":{}", type_text(source, it)));
        let Some(id) = self.initialisation(list, owner, false) else {
            return;
        };
        let mut body = self.body(&id, owner, String::new());
        body.creation(holder, target);
        if let Some(arguments) = child(holder, "argument_list") {
            body.visit(arguments);
        }
    }

    /// The statements a file writes outside any type: the compiler puts them in one method, `<Main>$`.
    // source: C# 9 top-level statements, and the name Roslyn gives the entry point.
    pub(super) fn top_level_statements(&mut self, root: Node, file_path: &str) {
        let statements = children(root, "global_statement");
        let (Some(first), Some(last)) = (statements.first(), statements.last()) else {
            return;
        };
        let id = format!("{file_path}::<Main>$");
        if self.ctx.emitted_qns.insert(id.clone()) {
            self.ctx.nodes.push(ExtractedNode {
                label: LABEL_FUNCTION.to_string(),
                name: "<Main>$".to_string(),
                qualified_name: id.clone(),
                start_line: line_of(*first),
                end_line: super::end_line_of(*last),
                visibility: "public".to_string(),
                properties: vec![
                    property("is_async", "false"),
                    property("entry_kind", "main"),
                ],
            });
            self.ctx.refs.push(ExtractedRef {
                kind: "Defines".to_string(),
                from_qualified_name: file_path.to_string(),
                to_qualified_name: id.clone(),
            });
        }
        let methods = self.local_functions.clone();
        let owner = Owner {
            id: file_path,
            methods: &methods,
            is_interface: false,
            primary: None,
            extended: None,
        };
        let mut body = self.body(&id, &owner, String::new());
        for statement in statements {
            body.visit(statement);
        }
    }
}

/// The braces of a type, which `record Line(int Size);` has not.
fn body_of(node: Node) -> Option<Node> {
    child(node, "declaration_list").or_else(|| child(node, "enum_member_declaration_list"))
}

/// The names of the methods written directly in `body`, those of an `extension` block included.
fn method_names(source: &str, body: Node) -> Vec<String> {
    let mut names = Vec::new();
    let mut cursor = body.walk();
    for node in body.named_children(&mut cursor) {
        match node.kind() {
            "method_declaration" => names.push(node_field_text(source, node, "name")),
            "extension_declaration" => {
                let inner = child(node, "extension_body");
                names.extend(inner.into_iter().flat_map(|it| method_names(source, it)));
            }
            _ => {}
        }
    }
    names
}

/// Who can name a type that says nothing of it: its assembly, the type around it, or everyone inside an interface.
// source: ECMA-334 §7.5.2 (declared accessibility).
fn silent_visibility(node: Node) -> &'static str {
    let holder = node.parent().filter(|it| it.kind() == "declaration_list");
    match holder.and_then(|it| it.parent()).map(|it| it.kind()) {
        None | Some("namespace_declaration") => "internal",
        Some("interface_declaration") => "public",
        Some(_) => "private",
    }
}
