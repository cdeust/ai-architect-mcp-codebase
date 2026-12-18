// source: https://angular.dev/guide/http/making-requests
// The subset is a literal HttpClient call through a readonly constructor
// property or readonly Angular inject(HttpClient) initializer of the same class.
// Declared request only: providers/interceptors and destination are not inferred.
use super::{children, literal, path, root, text, HttpContracts, ReceiverScopes};
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;

const HTTP_PACKAGE: &str = "@angular/common/http";
const CORE_PACKAGE: &str = "@angular/core";

pub(super) struct Imports {
    client: bool,
    inject: bool,
    inject_decorator: bool,
}

pub(super) fn outbound(
    state: &mut HttpContracts,
    source: &str,
    call: Node<'_>,
    receivers: &mut ReceiverScopes,
) -> Option<String> {
    let callee = call.child_by_field_name("function")?;
    let receiver = callee.child_by_field_name("object")?;
    let (verb, arity) = match text(source, callee.child_by_field_name("property")?) {
        "get" => ("GET", 1),
        "delete" => ("DELETE", 1),
        "post" => ("POST", 2),
        "put" => ("PUT", 2),
        "patch" => ("PATCH", 2),
        _ => return None,
    };
    if callee.kind() != "member_expression"
        || receiver.kind() != "member_expression"
        || receiver.child_by_field_name("object")?.kind() != "this"
        || has_optional(callee)
        || has_optional(receiver)
        || has_optional(call)
    {
        return None;
    }
    let mut args = children(call.child_by_field_name("arguments")?);
    let route = path(literal(source, args.next()?)?)?;
    if arity == 2 && args.next().is_none_or(|arg| arg.kind() == "spread_element") {
        return None;
    }
    if args
        .next()
        .is_some_and(|options| !path_only_options(source, options))
        || args.next().is_some()
    {
        return None;
    }
    let name = text(source, receiver.child_by_field_name("property")?);
    let class = enclosing_class(call)?;
    let imports = state
        .angular_imports
        .get_or_insert_with(|| imports(source, root(class)));
    if class.has_error() || !imports.client {
        return None;
    }
    let fields = state
        .angular_fields
        .entry(class.id())
        .or_insert_with(|| injected_fields(source, class, imports));
    (fields.contains(name) && !receivers.this_member_may_be_written(source, class, name))
        .then(|| format!("{verb} {route}"))
}

// Only literal bags whose keys are independent of the declared path. Query
// parameters and response formatting do not prove Spring mapping qualifiers.
fn path_only_options(source: &str, options: Node<'_>) -> bool {
    if options.kind() != "object" || options.has_error() {
        return false;
    }
    let mut keys = HashSet::new();
    children(options).all(|pair| {
        if pair.kind() != "pair" {
            return false;
        }
        let Some(key) = pair.child_by_field_name("key").and_then(|node| {
            if node.kind() == "property_identifier" {
                Some(text(source, node))
            } else {
                literal(source, node)
            }
        }) else {
            return false;
        };
        if !keys.insert(key) {
            return false;
        }
        let Some(value) = pair.child_by_field_name("value") else {
            return false;
        };
        match key {
            "params" => true,
            "observe" => matches!(literal(source, value), Some("body" | "events" | "response")),
            "responseType" => matches!(
                literal(source, value),
                Some("json" | "text" | "blob" | "arraybuffer")
            ),
            _ => false,
        }
    })
}

fn has_optional(node: Node<'_>) -> bool {
    node.child_by_field_name("optional_chain").is_some()
        || children(node).any(|child| child.kind() == "optional_chain")
}

fn enclosing_class(mut node: Node<'_>) -> Option<Node<'_>> {
    while let Some(parent) = node.parent() {
        match parent.kind() {
            "method_definition" => {
                if has_token(parent, "static") {
                    return None;
                }
                let body = parent.parent()?;
                let class = body.parent()?;
                if body.kind() != "class_body" || class.kind() != "class_declaration" {
                    return None;
                }
                let outer = class.parent()?;
                let top_level = outer.kind() == "program"
                    || (outer.kind() == "export_statement" && outer.parent()?.kind() == "program");
                return top_level.then_some(class);
            }
            "function_expression"
            | "function_declaration"
            | "generator_function"
            | "generator_function_declaration"
            | "class_body" => return None,
            // Arrows inherit the surrounding `this`. Ordinary functions do not.
            "arrow_function" => node = parent,
            _ => node = parent,
        }
    }
    None
}

fn has_token(node: Node<'_>, token: &str) -> bool {
    let mut cursor = node.walk();
    let present = node
        .children(&mut cursor)
        .any(|child| child.kind() == token);
    present
}

fn imports(source: &str, program: Node<'_>) -> Imports {
    let (mut client, mut inject, mut inject_decorator) = (0, 0, 0);
    if program.has_error() {
        return Imports {
            client: false,
            inject: false,
            inject_decorator: false,
        };
    }
    for stmt in children(program).filter(|node| node.kind() == "import_statement") {
        if has_token(stmt, "type") {
            continue;
        }
        let from = stmt
            .child_by_field_name("source")
            .and_then(|node| literal(source, node));
        for clause in children(stmt).filter(|node| node.kind() == "import_clause") {
            for imports in children(clause).filter(|node| node.kind() == "named_imports") {
                for spec in children(imports) {
                    if spec.kind() != "import_specifier"
                        || has_token(spec, "type")
                        || spec.child_by_field_name("alias").is_some()
                    {
                        continue;
                    }
                    match (
                        from,
                        spec.child_by_field_name("name").map(|n| text(source, n)),
                    ) {
                        (Some(HTTP_PACKAGE), Some("HttpClient")) => client += 1,
                        (Some(CORE_PACKAGE), Some("inject")) => inject += 1,
                        (Some(CORE_PACKAGE), Some("Inject")) => inject_decorator += 1,
                        _ => {}
                    }
                }
            }
        }
    }
    Imports {
        client: client == 1,
        inject: inject == 1,
        inject_decorator: inject_decorator == 1,
    }
}

fn injected_fields(source: &str, class: Node<'_>, imports: &Imports) -> HashSet<String> {
    let Some(body) = class.child_by_field_name("body") else {
        return HashSet::new();
    };
    let mut ctors = children(body).filter(|node| {
        node.kind() == "method_definition"
            && node
                .child_by_field_name("name")
                .is_some_and(|name| text(source, name) == "constructor")
    });
    let params = ctors
        .next()
        .and_then(|ctor| ctor.child_by_field_name("parameters"));
    if ctors.next().is_some() || class.child_by_field_name("type_parameters").is_some() {
        return HashSet::new();
    }
    let mut fields: HashSet<_> = params
        .into_iter()
        .flat_map(children)
        .filter_map(|param| field_name(source, param, imports.inject_decorator).map(str::to_owned))
        .collect();
    let mut declarations = HashMap::new();
    for member in children(body) {
        if let Some(name) = member.child_by_field_name("name") {
            declarations
                .entry(text(source, name))
                .and_modify(|candidate| *candidate = None)
                .or_insert(Some((member, name)));
        }
    }
    for (name_text, declaration) in declarations {
        let clashes = fields.remove(name_text);
        if imports.inject
            && !clashes
            && declaration.is_some_and(|(member, name)| is_inject_initializer(source, member, name))
        {
            fields.insert(name_text.to_owned());
        }
    }
    fields
}

fn is_inject_initializer(source: &str, field: Node<'_>, name: Node<'_>) -> bool {
    if field.kind() != "public_field_definition"
        || name.kind() != "property_identifier"
        || !has_token(field, "readonly")
        || has_token(field, "static")
    {
        return false;
    }
    field
        .child_by_field_name("value")
        .is_some_and(|call| is_http_token_call(source, call, "inject"))
}

fn is_http_token_call(source: &str, call: Node<'_>, function: &str) -> bool {
    if call.kind() != "call_expression" {
        return false;
    }
    if has_optional(call)
        || !call
            .child_by_field_name("function")
            .is_some_and(|f| f.kind() == "identifier" && text(source, f) == function)
    {
        return false;
    }
    let Some(args) = call.child_by_field_name("arguments") else {
        return false;
    };
    let mut args = children(args);
    args.next()
        .is_some_and(|arg| arg.kind() == "identifier" && text(source, arg) == "HttpClient")
        && args.next().is_none()
}

fn field_name<'a>(source: &'a str, param: Node<'_>, has_inject_decorator: bool) -> Option<&'a str> {
    if param.kind() != "required_parameter" || !has_token(param, "readonly") {
        return None;
    }
    let mut decorators = children(param).filter(|child| child.kind() == "decorator");
    if let Some(decorator) = decorators.next() {
        if !has_inject_decorator
            || decorators.next().is_some()
            || !children(decorator)
                .next()
                .is_some_and(|call| is_http_token_call(source, call, "Inject"))
        {
            return None;
        }
    }
    let binding = param
        .child_by_field_name("pattern")
        .or_else(|| param.child_by_field_name("name"))?;
    let annotation = param.child_by_field_name("type")?;
    let ty = children(annotation).next()?;
    (binding.kind() == "identifier"
        && ty.kind() == "type_identifier"
        && text(source, ty) == "HttpClient")
        .then(|| text(source, binding))
}
