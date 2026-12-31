//! The members of a C# type (ADR-0069).

use std::collections::HashSet;

use tree_sitter::Node;

use super::bodies::{taken, Body};
use super::declarations::{property, Owner};
use super::scope::Scope;
use super::text::{child, children, parameters, signature, type_parameters, type_text, Parameter};
use super::{Caller, Declaration, Walk};
use crate::parser::spec::csharp::{modifiers, written_visibility, CSHARP_SPEC};
use crate::parser::spec::walkers::line_of;
use crate::parser::{
    node_field_text, node_text, ExtractedNode, ExtractedRef, LABEL_FIELD, LABEL_METHOD,
    LABEL_VARIANT,
};

/// The attributes by which the three common test frameworks find a test method.
// source: xunit.net `[Fact]`, `[Theory]`; NUnit `[Test]`, `[TestCase]`, `[TestCaseSource]`, and the set-up and
// tear-down attributes; MSTest `[TestMethod]`, `[DataTestMethod]`, `[TestInitialize]`, `[TestCleanup]`.
const TEST_ATTRIBUTES: [&str; 14] = [
    "Fact",
    "Theory",
    "Test",
    "TestCase",
    "TestCaseSource",
    "SetUp",
    "TearDown",
    "OneTimeSetUp",
    "OneTimeTearDown",
    "TestMethod",
    "DataTestMethod",
    "TestInitialize",
    "TestCleanup",
    "ClassInitialize",
];

impl<'a> Walk<'a> {
    pub(super) fn members(&mut self, body: Node, owner: &Owner) {
        let mut cursor = body.walk();
        let inner: Vec<Node> = body.named_children(&mut cursor).collect();
        for node in inner {
            if self.type_declaration(node, owner.id, owner.methods) {
                continue;
            }
            match node.kind() {
                "field_declaration" | "event_field_declaration" => self.fields(node, owner),
                "enum_member_declaration" => {
                    let declaration = Declaration {
                        label: LABEL_VARIANT,
                        visibility: String::new(),
                        properties: Vec::new(),
                    };
                    self.define(node, declaration, owner.id);
                }
                "extension_declaration" => {
                    let Some(body) = child(node, "extension_body") else {
                        continue;
                    };
                    let block = Owner {
                        extended: Some(node),
                        ..*owner
                    };
                    self.members(body, &block);
                }
                _ => self.member(node, owner),
            }
        }
    }

    fn fields(&mut self, node: Node, owner: &Owner) {
        let Some(declared) = child(node, "variable_declaration") else {
            return;
        };
        let source = self.source;
        let of = declared.child_by_field_name("type");
        let of = of.map(|it| type_text(source, it)).unwrap_or_default();
        let of = if node.kind() == "event_field_declaration" {
            format!("event {of}")
        } else {
            of
        };
        let words = modifiers(source, node);
        for variable in children(declared, "variable_declarator") {
            let declaration = Declaration {
                label: LABEL_FIELD,
                visibility: self.member_visibility(node, owner),
                properties: vec![property("type_annotation", of.clone())],
            };
            self.define(variable, declaration, owner.id);
        }
        let is_static = words.contains(&"static") || words.contains(&"const");
        self.initialised(node, declared, owner, is_static);
    }

    /// The calls of the initial value of a field or a property: the initialisation of the type makes them.
    fn initialised(&mut self, node: Node, value: Node, owner: &Owner, is_static: bool) {
        if !may_call(self.source, value, owner.methods) {
            return;
        }
        if let Some(id) = self.initialisation(node, owner, is_static) {
            self.body(&id, owner, String::new()).visit(value);
        }
    }

    /// The member that stands for the code a type runs before its written constructors: `.ctor` for its objects and
    /// `.cctor` for itself, as the metadata of an assembly names them.
    // source: ECMA-335 §II.10.5 (instance constructors, type initializers).
    pub(super) fn initialisation(
        &mut self,
        at: Node,
        owner: &Owner,
        is_static: bool,
    ) -> Option<String> {
        let name = if is_static { ".cctor" } else { ".ctor" };
        let id = format!("{}::{name}", owner.id);
        if !self.ctx.emitted_qns.insert(id.clone()) {
            return Some(id);
        }
        let words: &[&str] = if is_static {
            &["static", "implicit"]
        } else {
            &["implicit"]
        };
        self.ctx.nodes.push(ExtractedNode {
            label: LABEL_METHOD.to_string(),
            name: name.to_string(),
            qualified_name: id.clone(),
            start_line: line_of(at),
            end_line: super::end_line_of(at),
            // The runtime calls it, whoever can name the type.
            visibility: "public".to_string(),
            properties: vec![
                property("receiver_type", owner.id),
                property("is_async", "false"),
                property("signature", signature(words, "", &[])),
            ],
        });
        self.ctx.refs.push(ExtractedRef {
            kind: "HasMethod".to_string(),
            from_qualified_name: owner.id.to_string(),
            to_qualified_name: id.clone(),
        });
        Some(id)
    }

    /// The walk of the code of `id`, a member of `owner`, which reads the parameters of its primary constructor.
    pub(super) fn body<'w>(
        &'w mut self,
        id: &'w str,
        owner: &Owner<'w, '_>,
        returns: String,
    ) -> Body<'w, 'a> {
        let mut scope = Scope::default();
        scope.enter();
        let primary = owner.primary.map(|it| parameters(self.source, it));
        for it in primary.unwrap_or_default() {
            scope.bind_type(it.name.clone(), &it.type_text);
        }
        let caller = Caller {
            id,
            methods: owner.methods,
        };
        Body {
            walk: self,
            caller,
            scope,
            returns,
        }
    }

    /// `private` unless the source says otherwise, and `public` for the members of an interface and for those that
    /// implement one by its name. source: ECMA-334 §15.3.6 and §18.4.1.
    fn member_visibility(&self, node: Node, owner: &Owner) -> String {
        let is_explicit = child(node, "explicit_interface_specifier").is_some();
        let absent = if owner.is_interface || is_explicit {
            "public"
        } else {
            "private"
        };
        written_visibility(self.source, node, absent)
    }

    /// A method, a constructor, an operator, or a property, an indexer or an event.
    fn member(&mut self, node: Node, owner: &Owner) {
        let Some((at, name)) = member_name(self.source, node) else {
            return;
        };
        let source = self.source;
        let holds_code =
            !matches!(node.kind(), "property_declaration") || owner.is_interface || has_code(node);
        let returns = node
            .child_by_field_name("returns")
            .or_else(|| node.child_by_field_name("type"));
        let returns = returns.map(|it| type_text(source, it)).unwrap_or_default();
        let visibility = self.member_visibility(node, owner);
        let words = modifiers(source, node);
        if !holds_code {
            let declaration = Declaration {
                label: LABEL_FIELD,
                visibility,
                properties: vec![property("type_annotation", returns)],
            };
            self.define_as(node, (at, &name), declaration, owner.id);
            if let Some(value) = node.child_by_field_name("value") {
                self.initialised(node, value, owner, words.contains(&"static"));
            }
            return;
        }
        let given = taken(source, node, owner.extended);
        let declaration = Declaration {
            label: LABEL_METHOD,
            visibility,
            properties: self.method_properties(node, owner, (&returns, &given)),
        };
        let Some(id) = self.define_as(node, (at, &name), declaration, owner.id) else {
            return;
        };
        let mut body = self.body(&id, owner, returns);
        body.bind_parameters(&given);
        body.initializer(node);
        match node.child_by_field_name("body") {
            Some(code) => body.visit(code),
            None => body.accessors(node),
        }
    }

    fn method_properties(
        &self,
        node: Node,
        owner: &Owner,
        (returns, given): (&str, &[Parameter]),
    ) -> Vec<(String, String)> {
        let source = self.source;
        let is_async = modifiers(source, node).contains(&"async");
        let mut properties = vec![
            property("receiver_type", owner.id),
            property("is_async", is_async.to_string()),
            property("return_type", returns),
            property("signature", self.member_signature(node, owner, given)),
        ];
        let explicit = child(node, "explicit_interface_specifier").and_then(|it| it.named_child(0));
        if let Some(named) = explicit {
            properties.push(property("trait_name", type_text(source, named)));
        }
        if is_test(source, node) {
            properties.push(property("code_context", "test"));
        }
        properties
    }

    /// The signature of a member, with the words that change how a call finds it, and what it is when it is no method.
    fn member_signature(&self, node: Node, owner: &Owner, given: &[Parameter]) -> String {
        let written = modifiers(self.source, node);
        let mut words: Vec<&str> = Vec::new();
        words.extend(
            ["static", "override", "abstract", "virtual", "new"]
                .iter()
                .filter(|it| written.contains(*it)),
        );
        words.extend(match node.kind() {
            "constructor_declaration" => Some("constructor"),
            "destructor_declaration" => Some("destructor"),
            "operator_declaration" | "conversion_operator_declaration" => Some("operator"),
            "property_declaration" => Some("property"),
            "indexer_declaration" => Some("indexer"),
            "event_declaration" => Some("event"),
            _ => None,
        });
        let own = type_parameters(self.source, node);
        let around = owner
            .extended
            .map(|it| type_parameters(self.source, it))
            .unwrap_or_default();
        let generics = match (around.strip_suffix('>'), own.strip_prefix('<')) {
            (Some(around), Some(own)) => format!("{around},{own}"),
            _ => format!("{around}{own}"),
        };
        signature(&words, &generics, given)
    }
}

/// Where the name of a member stands, and the name: `operator +`, `implicit operator int`, `this[]`, `~Foo`.
fn member_name(source: &str, node: Node) -> Option<(usize, String)> {
    let field = |name: &str| node.child_by_field_name(name);
    let named = |it: Node| (it.start_byte(), node_text(source, it));
    match node.kind() {
        "method_declaration"
        | "constructor_declaration"
        | "property_declaration"
        | "event_declaration" => field("name").map(named),
        "destructor_declaration" => {
            let (at, name) = named(field("name")?);
            Some((at, format!("~{name}")))
        }
        "operator_declaration" => {
            let (at, sign) = named(field("operator")?);
            Some((at, format!("operator {sign}")))
        }
        "conversion_operator_declaration" => {
            let to = field("type")?;
            let how = if child(node, "explicit").is_some() {
                "explicit"
            } else {
                "implicit"
            };
            Some((
                to.start_byte(),
                format!("{how} operator {}", type_text(source, to)),
            ))
        }
        "indexer_declaration" => Some((child(node, "this")?.start_byte(), "this[]".to_string())),
        _ => None,
    }
}

/// Whether a property has an accessor with a body, or is `=> expression`.
fn has_code(property: Node) -> bool {
    let is_arrow = child(property, "arrow_expression_clause").is_some();
    let accessors = property.child_by_field_name("accessors");
    let accessors = accessors
        .map(|it| children(it, "accessor_declaration"))
        .unwrap_or_default();
    is_arrow
        || accessors
            .iter()
            .any(|it| it.child_by_field_name("body").is_some())
}

fn is_test(source: &str, node: Node) -> bool {
    let attributes = children(node, "attribute_list")
        .into_iter()
        .flat_map(|it| children(it, "attribute"));
    let mut names = attributes.map(|it| node_field_text(source, it, "name"));
    names.any(|name| {
        let simple = name.rsplit('.').next().unwrap_or(&name);
        TEST_ATTRIBUTES.contains(&simple.trim_end_matches("Attribute"))
    })
}

/// Whether `value` holds a call, a creation, or the name of a method.
fn may_call(source: &str, value: Node, methods: &HashSet<String>) -> bool {
    let mut stack = vec![value];
    while let Some(node) = stack.pop() {
        let is_method = node.kind() == "identifier" && methods.contains(&node_text(source, node));
        if is_method || CSHARP_SPEC.call_node_kinds.contains(&node.kind()) {
            return true;
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    false
}
