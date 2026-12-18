// source: https://docs.spring.io/spring-framework/reference/web/webmvc/mvc-controller/ann-requestmapping.html
// A literal GET route on a RestController; deployment, competing framework
// mappings and component discovery are outside this source-level fact.
use super::{children, literal, path, path_join, root, text, HttpContracts};
use tree_sitter::Node;

const ANNOTATIONS: &str = "org.springframework.web.bind.annotation.";

pub(super) struct Controller {
    prefix: String,
    shadowed_mappings: u8,
}

pub(super) struct Imports {
    valid: bool,
    rest_controller: bool,
    request_mapping: bool,
    mappings: u8,
}

impl Imports {
    fn read(source: &str, program: Node<'_>) -> Self {
        let mut imports = Self {
            valid: !program.has_error(),
            rest_controller: false,
            request_mapping: false,
            mappings: 0,
        };
        if !imports.valid {
            return imports;
        }
        for item in children(program).filter(|node| node.kind() == "import_declaration") {
            let Some(name) = text(source, item)
                .strip_prefix("import")
                .and_then(|rest| rest.trim().strip_suffix(';'))
                .map(str::trim)
                .and_then(|name| name.strip_prefix(ANNOTATIONS))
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
        let (name, qualified) = spring_name(source, ann)?;
        if name == "RequestMapping" {
            return Some((ann, None, qualified));
        }
        mapping(name).map(|mapped| (ann, Some(mapped), qualified))
    });
    let (annotation, route, qualified) = routes.next()?;
    let (verb, flag) = route?;
    if routes.next().is_some() {
        return None;
    }
    let imports = state
        .spring_imports
        .get_or_insert_with(|| Imports::read(source, root(class)));
    let controller = state
        .spring_controllers
        .entry(class.id())
        .or_insert_with(|| controller(source, class, imports))
        .as_ref()?;
    if !qualified && (imports.mappings & flag == 0 || controller.shadowed_mappings & flag != 0) {
        return None;
    }
    let suffix = annotation_path(source, annotation)?;
    path_join(&controller.prefix, suffix).map(|route| format!("{verb} {route}"))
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

fn spring_name<'a>(source: &'a str, annotation: Node<'_>) -> Option<(&'a str, bool)> {
    let node = annotation.child_by_field_name("name")?;
    let raw = text(source, node);
    if node.kind() != "scoped_identifier" {
        return Some((raw, false));
    }
    let name = text(source, node.child_by_field_name("name")?);
    // Compare the Java identifier segments, not the intervening source trivia.
    let mut scope = node.child_by_field_name("scope")?;
    for component in ["annotation", "bind", "web", "springframework"] {
        if scope.kind() != "scoped_identifier"
            || text(source, scope.child_by_field_name("name")?) != component
        {
            return Some((raw, false));
        }
        scope = scope.child_by_field_name("scope")?;
    }
    Some(
        if scope.kind() == "identifier" && text(source, scope) == "org" {
            (name, true)
        } else {
            (raw, false)
        },
    )
}

fn controller(source: &str, class: Node<'_>, imports: &Imports) -> Option<Controller> {
    // Spring looks for type and method mappings on the hierarchy. Without
    // resolving it we cannot promise even the prefix of this declaration.
    if !imports.valid
        || class.child_by_field_name("superclass").is_some()
        || class.child_by_field_name("interfaces").is_some()
        || class.child_by_field_name("type_parameters").is_some()
    {
        return None;
    }
    let mut identified = false;
    let mut prefix = None;
    for ann in annotations(class) {
        let (name, qualified) = spring_name(source, ann)?;
        match name {
            "RestController" if !identified && (qualified || imports.rest_controller) => {
                identified = true
            }
            "RequestMapping" if (qualified || imports.request_mapping) && prefix.is_none() => {
                prefix = Some(annotation_path(source, ann)?)
            }
            "RestController" | "RequestMapping" => return None,
            _ => {}
        }
    }
    if !identified {
        return None;
    }
    // A type declared in the body shadows a simple imported type name there.
    let shadowed_mappings = children(class.child_by_field_name("body")?)
        .filter(|child| {
            matches!(
                child.kind(),
                "annotation_type_declaration"
                    | "class_declaration"
                    | "interface_declaration"
                    | "enum_declaration"
                    | "record_declaration"
            )
        })
        .filter_map(|child| {
            child
                .child_by_field_name("name")
                .and_then(|name| mapping(text(source, name)))
        })
        .fold(0, |flags, (_, flag)| flags | flag);
    Some(Controller {
        prefix: prefix.unwrap_or("").to_owned(),
        shadowed_mappings,
    })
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
