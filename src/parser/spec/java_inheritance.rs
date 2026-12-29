// parser::spec::java_inheritance — the `extends`/`implements` split of a Java class, the one `LanguageConventions`
// method that no `ConventionSpec` rule variant expresses (`java.rs`'s module doc says why). Both conventions of Java
// call it: the production ones (`java.rs`) and the parity oracle (`java_hand_written.rs`).

use tree_sitter::Node;

use super::conventions::ClassInheritance;
use super::lang_spec::LangSpec;
use crate::parser::node_text;

// Java-grammar node kinds / fields of an inheritance clause.
// source: tree-sitter-java 0.23.5 node-types.json.
const JAVA_SUPERCLASS_FIELD: &str = "superclass";
const JAVA_INTERFACES_FIELD: &str = "interfaces";
const JAVA_TYPE_IDENTIFIER: &str = "type_identifier";
const JAVA_SCOPED_TYPE_IDENTIFIER: &str = "scoped_type_identifier";
const JAVA_TYPE_LIST: &str = "type_list";

/// The `extends`/`implements` split-inheritance shape, shared verbatim
/// between the production `JavaDeclarativeConventions` and the test-only
/// parity-oracle `JavaConventions` — one implementation, not two
/// hand-kept-in-sync copies. Java splits inheritance in two: at most one
/// `extends` superclass (→ `bases` property + `Extends` ref) and any number
/// of `implements` interfaces (→ `implements` property + `Implements` refs).
/// A property is recorded only when its clause is present (matching the
/// pre-migration walker; Python, by contrast, always records `bases`). Ref
/// targets are kept verbatim (the resolver normalizes on lookup).
pub(super) fn java_class_inheritance(
    source: &str,
    _spec: &LangSpec,
    node: Node,
) -> ClassInheritance {
    let superclass = java_extract_superclass(source, node);
    let interfaces = java_extract_interfaces(source, node);

    let mut properties = Vec::new();
    if !superclass.is_empty() {
        properties.push(("bases".to_string(), superclass.clone()));
    }
    if !interfaces.is_empty() {
        properties.push(("implements".to_string(), interfaces.join(",")));
    }

    let mut refs: Vec<(&'static str, String)> = Vec::new();
    if !superclass.is_empty() {
        refs.push(("Extends", superclass));
    }
    for iface in interfaces {
        refs.push(("Implements", iface));
    }
    ClassInheritance { properties, refs }
}

/// The `extends` superclass name for a class (single; empty if none). The
/// `superclass` field text is `extends Foo`; strip the keyword.
fn java_extract_superclass(source: &str, node: Node) -> String {
    match node.child_by_field_name(JAVA_SUPERCLASS_FIELD) {
        Some(supers) => node_text(source, supers)
            .trim_start_matches("extends")
            .trim()
            .to_string(),
        None => String::new(),
    }
}

/// The implemented-interface names for a class (empty if none). The
/// `interfaces` field is a `super_interfaces` node holding the `implements`
/// keyword plus a `type_list`; the type names live one level down inside
/// that `type_list`, so descend into it.
fn java_extract_interfaces(source: &str, node: Node) -> Vec<String> {
    let ifaces = match node.child_by_field_name(JAVA_INTERFACES_FIELD) {
        Some(i) => i,
        None => return Vec::new(),
    };
    let mut names = Vec::new();
    java_collect_type_names(source, ifaces, &mut names);
    names
}

/// Collects `type_identifier`/`scoped_type_identifier` names directly under
/// `node`, descending one level through a `type_list` wrapper (the shape
/// tree-sitter-java uses for `implements`/`extends`-interfaces clauses).
fn java_collect_type_names(source: &str, node: Node, out: &mut Vec<String>) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        match child.kind() {
            JAVA_TYPE_IDENTIFIER | JAVA_SCOPED_TYPE_IDENTIFIER => {
                let nm = node_text(source, child);
                if !nm.is_empty() {
                    out.push(nm);
                }
            }
            JAVA_TYPE_LIST => java_collect_type_names(source, child, out),
            _ => {}
        }
    }
}
