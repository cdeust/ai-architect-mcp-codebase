//! How C# types, parameters and signatures are written down for the resolver: one line of C# without spaces inside a
//! type, so that a reader of the graph can read it too.

use tree_sitter::Node;

use super::super::super::csharp::modifiers;
use crate::parser::node_text;

/// The type `node` names, on one line, without what changes no member lookup: `ref`, `scoped`,
/// the names of tuple elements and the alias of `global::`. Empty for `var` and for a shape no repository
/// type can have.
pub(super) fn type_text(source: &str, node: Node) -> String {
    let named = |i: usize| node.named_child(i as u32);
    let of_child = |field: &str| node.child_by_field_name(field).or_else(|| named(0));
    match node.kind() {
        "identifier" | "predefined_type" => node_text(source, node),
        "generic_name" => {
            let name = named(0).map(|it| node_text(source, it)).unwrap_or_default();
            format!("{name}{}", type_arguments(source, node))
        }
        "qualified_name" => {
            let part = |field| node.child_by_field_name(field);
            let text = |it: Option<Node>| it.map(|it| type_text(source, it)).unwrap_or_default();
            format!("{}.{}", text(part("qualifier")), text(part("name")))
        }
        "alias_qualified_name" => {
            let name = node.child_by_field_name("name");
            name.map(|it| type_text(source, it)).unwrap_or_default()
        }
        "nullable_type" => {
            let inner = of_child("type");
            let inner = inner
                .map(|it| type_text(source, it))
                .filter(|it| !it.is_empty());
            inner.map(|it| format!("{it}?")).unwrap_or_default()
        }
        "ref_type" | "scoped_type" => {
            let inner = of_child("type");
            inner.map(|it| type_text(source, it)).unwrap_or_default()
        }
        "array_type" => {
            let element = of_child("type");
            let element = element.map(|it| type_text(source, it)).unwrap_or_default();
            format!("{element}[]")
        }
        "tuple_type" => {
            let elements = children(node, "tuple_element").into_iter().map(|it| {
                let of = it.child_by_field_name("type");
                of.map(|it| type_text(source, it)).unwrap_or_default()
            });
            format!("({})", elements.collect::<Vec<_>>().join(","))
        }
        _ => String::new(),
    }
}

/// `<int,Foo>` for a `generic_name`, empty for any other name.
pub(super) fn type_arguments(source: &str, name: Node) -> String {
    let Some(list) = child(name, "type_argument_list") else {
        return String::new();
    };
    let mut cursor = list.walk();
    let of = list.named_children(&mut cursor);
    let types: Vec<String> = of.map(|it| type_text(source, it)).collect();
    format!("<{}>", types.join(","))
}

/// `<T:IFoo&class,U>`, the type parameters `node` declares, with what each must be; empty without any.
pub(super) fn type_parameters(source: &str, node: Node) -> String {
    let Some(list) = child(node, "type_parameter_list") else {
        return String::new();
    };
    let clauses = children(node, "type_parameter_constraints_clause");
    let names = children(list, "type_parameter").into_iter().map(|it| {
        let name = it.child_by_field_name("name");
        let name = name.map(|it| node_text(source, it)).unwrap_or_default();
        let of =
            |it: &&Node| child(**it, "identifier").is_some_and(|it| node_text(source, it) == name);
        let bounds: Vec<String> = clauses
            .iter()
            .filter(of)
            .flat_map(|it| constraints(source, *it))
            .collect();
        match bounds.is_empty() {
            true => name,
            false => format!("{name}:{}", bounds.join("&")),
        }
    });
    format!("<{}>", names.collect::<Vec<_>>().join(","))
}

/// The types of `where T : IFoo, new()`.
fn constraints(source: &str, clause: Node) -> Vec<String> {
    let all = children(clause, "type_parameter_constraint").into_iter();
    let texts = all.filter_map(|it| match it.child_by_field_name("type") {
        Some(of) => Some(type_text(source, of)),
        // The other words (`class`, `notnull`, `new()`) decide no call.
        None => Some(node_text(source, it)).filter(|it| it == "struct"),
    });
    texts.filter(|it| !it.is_empty()).collect()
}

/// One parameter: its name and what the signature says of it.
pub(super) struct Parameter {
    pub(super) name: String,
    pub(super) type_text: String,
    /// `this`, `params`, `ref`, `out`, `in`, in the order of the source.
    words: Vec<String>,
    optional: bool,
}

impl Parameter {
    /// `this IApp app`, `int count=`, `params string[] rest`.
    pub(super) fn text(&self) -> String {
        let mut text = String::new();
        for word in &self.words {
            text.push_str(word);
            text.push(' ');
        }
        let written = match self.type_text.is_empty() {
            true => "?",
            false => &self.type_text,
        };
        text.push_str(written);
        text.push(' ');
        text.push_str(&self.name);
        if self.optional {
            text.push('=');
        }
        text
    }
}

impl Parameter {
    /// The receiver of an `extension` block, as the `this` parameter it stands for.
    pub(super) fn into_receiver(mut self) -> Self {
        self.words.insert(0, "this".to_string());
        self
    }
}

/// The parameters of `list`. The grammar gives `params T[] rest` as a type and a name that lie in the list itself, and
/// an implicitly typed lambda parameter as a name alone.
pub(super) fn parameters(source: &str, list: Node) -> Vec<Parameter> {
    let mut found = Vec::new();
    let mut open_type: Option<String> = None;
    let mut cursor = list.walk();
    if !cursor.goto_first_child() {
        return found;
    }
    loop {
        let (node, field) = (cursor.node(), cursor.field_name());
        match (node.kind(), field) {
            ("parameter", _) => found.push(parameter(source, node)),
            (_, Some("type")) => open_type = Some(type_text(source, node)),
            ("identifier", Some("name")) => found.push(Parameter {
                name: node_text(source, node),
                type_text: open_type.take().unwrap_or_default(),
                words: vec!["params".to_string()],
                optional: false,
            }),
            _ => {}
        }
        if !cursor.goto_next_sibling() {
            return found;
        }
    }
}

pub(super) fn parameter(source: &str, node: Node) -> Parameter {
    let name = node.child_by_field_name("name");
    let of = node.child_by_field_name("type");
    let mut cursor = node.walk();
    // `= 3`: the grammar gives the default value no field.
    let optional = node.children(&mut cursor).any(|it| it.kind() == "=");
    Parameter {
        name: name.map(|it| node_text(source, it)).unwrap_or_default(),
        type_text: of.map(|it| type_text(source, it)).unwrap_or_default(),
        words: modifiers(source, node)
            .iter()
            .map(ToString::to_string)
            .collect(),
        optional,
    }
}

/// The signature column of a member: `static <T>(this T it, int count=)`.
pub(super) fn signature(words: &[&str], type_parameters: &str, parameters: &[Parameter]) -> String {
    let mut text = String::new();
    for word in words {
        text.push_str(word);
        text.push(' ');
    }
    let parameters: Vec<String> = parameters.iter().map(Parameter::text).collect();
    text.push_str(type_parameters);
    text.push('(');
    text.push_str(&parameters.join(", "));
    text.push(')');
    text
}

/// The first child of `node` of that kind.
pub(super) fn child<'t>(node: Node<'t>, kind: &str) -> Option<Node<'t>> {
    let mut cursor = node.walk();
    let found = node.children(&mut cursor).find(|it| it.kind() == kind);
    found
}

/// The children of `node` of that kind.
pub(super) fn children<'t>(node: Node<'t>, kind: &str) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    let found = node.children(&mut cursor).filter(|it| it.kind() == kind);
    found.collect()
}
