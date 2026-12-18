// source: https://docs.spring.io/spring-framework/reference/web/webmvc/mvc-controller/ann-requestmapping.html
// A literal GET route on a RestController; deployment, competing framework
// mappings and component discovery are outside this source-level fact.
use super::{children, literal, path, path_join, root, text, HttpContracts};
use tree_sitter::Node;

pub(super) struct Imports {
    rest_controller: bool,
    request_mapping: bool,
    mappings: u8,
}

impl Imports {
    fn read(source: &str, program: Node<'_>) -> Self {
        let mut imports = Self {
            rest_controller: false,
            request_mapping: false,
            mappings: 0,
        };
        if program.has_error() {
            return imports;
        }
        for item in children(program).filter(|node| node.kind() == "import_declaration") {
            let Some(name) = text(source, item)
                .strip_prefix("import")
                .and_then(|rest| rest.trim().strip_suffix(';'))
                .map(str::trim)
                .and_then(|name| name.strip_prefix("org.springframework.web.bind.annotation."))
            else {
                continue;
            };
            match name {
                "RestController" => imports.rest_controller = true,
                "RequestMapping" => imports.request_mapping = true,
                _ => {
                    if let Some((_, flag)) = mapping(name) {
                        imports.mappings |= flag;
                    }
                }
            }
        }
        imports
    }
}

pub(super) fn inbound(state: &mut HttpContracts, source: &str, method: Node<'_>) -> Option<String> {
    if method.kind() != "method_declaration" || method.child_by_field_name("body").is_none() {
        return None;
    }
    let class = method.parent()?.parent()?;
    if class.kind() != "class_declaration" || class.parent()?.kind() != "program" {
        return None;
    }
    let mut routes = annotations(method).filter_map(|ann| {
        let name = annotation_name(source, ann)?;
        if name == "RequestMapping" {
            return Some((ann, None));
        }
        mapping(name).map(|mapped| (ann, Some(mapped)))
    });
    let (annotation, route) = routes.next()?;
    let (verb, flag) = route?;
    if routes.next().is_some() {
        return None;
    }
    let imports = state
        .spring_imports
        .get_or_insert_with(|| Imports::read(source, root(class)));
    if !imports.rest_controller || imports.mappings & flag == 0 {
        return None;
    }
    let prefix = state
        .spring_prefixes
        .entry(class.id())
        .or_insert_with(|| class_prefix(source, class, imports.request_mapping))
        .as_deref()?;
    let suffix = annotation_path(source, annotation)?;
    path_join(prefix, suffix).map(|route| format!("{verb} {route}"))
}

fn mapping(name: &str) -> Option<(&'static str, u8)> {
    match name {
        "GetMapping" => Some(("GET", 1)),
        "PostMapping" => Some(("POST", 2)),
        "PutMapping" => Some(("PUT", 4)),
        "PatchMapping" => Some(("PATCH", 8)),
        "DeleteMapping" => Some(("DELETE", 16)),
        _ => None,
    }
}

fn annotations(node: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    children(node)
        .find(|child| child.kind() == "modifiers")
        .into_iter()
        .flat_map(children)
        .filter(|child| matches!(child.kind(), "annotation" | "marker_annotation"))
}

fn annotation_name<'a>(source: &'a str, node: Node<'_>) -> Option<&'a str> {
    node.child_by_field_name("name")
        .map(|name| text(source, name))
}

fn class_prefix(source: &str, class: Node<'_>, imports_mapping: bool) -> Option<String> {
    let mut controller = false;
    let mut prefix = None;
    for ann in annotations(class) {
        match annotation_name(source, ann)? {
            "RestController" if !controller => controller = true,
            "RequestMapping" if imports_mapping && prefix.is_none() => {
                prefix = Some(annotation_path(source, ann)?)
            }
            "RestController" | "RequestMapping" => return None,
            _ => {}
        }
    }
    controller.then(|| prefix.unwrap_or("").to_owned())
}

fn annotation_path<'a>(source: &'a str, annotation: Node<'_>) -> Option<&'a str> {
    let Some(args) = annotation.child_by_field_name("arguments") else {
        return Some("");
    };
    let mut items = children(args);
    let Some(item) = items.next() else {
        return Some("");
    };
    if items.next().is_some() {
        return None;
    }
    let value = if item.kind() == "element_value_pair" {
        match text(source, item.child_by_field_name("key")?) {
            "path" | "value" => item.child_by_field_name("value")?,
            _ => return None,
        }
    } else {
        item
    };
    let written = literal(source, value)?;
    if written.is_empty() {
        Some("")
    } else {
        path(written)
    }
}
