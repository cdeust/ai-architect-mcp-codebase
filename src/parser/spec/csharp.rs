// parser::spec::csharp — the C# LangSpec row (ADR-0069). Its walker is
// `walkers::csharp`: file-scoped namespaces, partial types, properties that hold
// code, local functions, field initialisers and conditional branches fit none of
// the generic arms, as for Rust, TypeScript and the C family.
//
// Every node kind and field below is real in tree-sitter-c-sharp's
// node-types.json (the spec guard and `csharp_kinds_are_real` assert it).
// source: tree-sitter/tree-sitter-c-sharp 0.25.2 src/node-types.json
// (pinned in Cargo.toml).

use tree_sitter::Node;

use super::conventions::{CallEntry, ImportEntry, LanguageConventions};
use super::lang_spec::LangSpec;
use crate::graph_store::RECEIVER_HINT_VIA_CSHARP;
use crate::parser::{node_field_text, node_text, qual, Language};

/// The visibility words of C#, the widest first: `protected internal` is read as
/// `protected`, the word that makes a member reachable from another assembly.
/// source: ECMA-334 §7.5.2 (declared accessibility).
const VISIBILITIES: [&str; 4] = ["public", "protected", "internal", "private"];

/// The words of the `modifier` children of a declaration.
pub(super) fn modifiers<'s>(source: &'s str, node: Node) -> Vec<&'s str> {
    let mut cursor = node.walk();
    let words = node
        .children(&mut cursor)
        .filter(|child| child.kind() == "modifier")
        .filter_map(|child| source.get(child.byte_range()));
    words.collect()
}

/// The visibility `node` writes, or `absent`.
pub(super) fn written_visibility(source: &str, node: Node, absent: &str) -> String {
    let written = modifiers(source, node);
    let found = VISIBILITIES.iter().find(|word| written.contains(word));
    found.map_or(absent, |word| *word).to_string()
}

pub(super) struct CsharpConventions;

impl LanguageConventions for CsharpConventions {
    /// A name carries no visibility in C#: the walker reads the modifiers.
    fn visibility_of(&self, _name: &str) -> String {
        "private".to_string()
    }

    fn node_visibility(&self, source: &str, node: Node, name: &str) -> String {
        written_visibility(source, node, &self.visibility_of(name))
    }

    /// A C# method has no receiver of its own: its type encloses it.
    fn receiver_type(&self, _receiver_text: &str) -> String {
        String::new()
    }

    /// `{scope}::{name}`; `WalkCtx`-style deduplication adds `@line` to a second
    /// overload, so the id of a method moves only when its file does.
    fn def_qn(&self, scope: &str, name: &str, _seq: u64) -> String {
        qual(scope, name)
    }

    /// The name a call spells: the last one, without type arguments.
    fn call_callee(&self, source: &str, call_node: Node) -> Option<String> {
        let name = called_name_node(call_node)?;
        let text = match name.kind() {
            "generic_name" => name.named_child(0).map(|it| node_text(source, it))?,
            _ => node_text(source, name),
        };
        (!text.is_empty()).then_some(text)
    }

    fn call_entry(
        &self,
        _source: &str,
        call_node: Node,
        caller_qn: &str,
        callee: &str,
        seq: u64,
    ) -> CallEntry {
        // The server of a language and a compiler both name a call by the position
        // of the called name: `a.F().G()` holds two calls that begin together.
        let at = called_name_node(call_node).unwrap_or(call_node);
        let (row, column) = (at.start_position().row, at.start_position().column);
        CallEntry {
            name: callee.to_string(),
            qualified_name: format!("{caller_qn}::call@{}:{}#{seq}", row + 1, column + 1),
            visibility: String::new(),
            properties: vec![
                ("callee_name".to_string(), callee.to_string()),
                ("lsp_col".to_string(), column.to_string()),
                (
                    "receiver_hint_via".to_string(),
                    RECEIVER_HINT_VIA_CSHARP.to_string(),
                ),
            ],
            start_line: row as u64 + 1,
            end_line: call_node.end_position().row as u64 + 1,
            ref_kind: "Defines",
            ref_to: String::new(),
        }
    }

    /// `using N;`, `using static T;`, `using A = T;`, each with `global` or not. The
    /// path keeps the C# spelling, and the two words that change its meaning.
    fn imports_of(
        &self,
        source: &str,
        spec: &LangSpec,
        import_stmt: Node,
        scope: &str,
    ) -> Vec<ImportEntry> {
        let alias = node_field_text(source, import_stmt, spec.name_field);
        let mut cursor = import_stmt.walk();
        let words: Vec<Node> = import_stmt.children(&mut cursor).collect();
        let target = words.iter().rev().find(|it| {
            it.is_named() && !matches!(it.kind(), "comment") && !it.kind().starts_with("preproc")
        });
        let Some(target) = target else {
            return Vec::new();
        };
        let is = |word: &str| words.iter().any(|it| it.kind() == word);
        let path = node_text(source, *target)
            .split_whitespace()
            .collect::<String>();
        let path = path.trim_start_matches("global::").to_string();
        let kind = match (alias.is_empty(), is("static")) {
            (false, _) => "using-alias",
            (true, true) => "using-static",
            (true, false) => "using",
        };
        let line = import_stmt.start_position().row as u64 + 1;
        let everywhere = if is("global") { "global-" } else { "" };
        let qualified_name = format!("{scope}::{everywhere}{kind}@{line}:{path}");
        vec![ImportEntry {
            display_name: path.clone(),
            ref_to: qualified_name.clone(),
            qualified_name,
            properties: vec![
                ("path".to_string(), path),
                ("alias".to_string(), alias),
                ("is_glob".to_string(), (kind != "using-alias").to_string()),
            ],
            visibility: String::new(),
            start_line: line,
            end_line: import_stmt.end_position().row as u64 + 1,
        }]
    }

    fn import_ref_kind(&self, _import_stmt: Node) -> &'static str {
        "Defines"
    }
}

/// The node that spells the callee of `call`: the name of a member access, the type
/// of a creation, the word of a constructor initializer.
pub(super) fn called_name_node(call: Node) -> Option<Node> {
    let written = match call.kind() {
        "invocation_expression" => call.child_by_field_name("function")?,
        "object_creation_expression" => call.child_by_field_name("type")?,
        // Named by the type that stands around them, which the walker reads.
        "constructor_initializer" | "implicit_object_creation_expression" => return None,
        _ => call,
    };
    match written.kind() {
        "member_access_expression"
        | "member_binding_expression"
        | "qualified_name"
        | "alias_qualified_name" => written.child_by_field_name("name"),
        "identifier" | "generic_name" => Some(written),
        "conditional_access_expression" => {
            let last = written.named_child(
                u32::try_from(written.named_child_count())
                    .ok()?
                    .checked_sub(1)?,
            )?;
            called_name_node(last)
        }
        _ => None,
    }
}

/// The C# row. The empty slices belong to shapes C# does not have or that its
/// walker reads itself.
pub(crate) static CSHARP_SPEC: LangSpec = LangSpec {
    language: Language::CSharp,
    skip_node_kinds: &["comment", "extern_alias_directive", "global_attribute"],
    function_node_kinds: &[
        "method_declaration",
        "constructor_declaration",
        "destructor_declaration",
        "operator_declaration",
        "conversion_operator_declaration",
    ],
    method_node_kinds: &[
        "property_declaration",
        "indexer_declaration",
        "event_declaration",
    ],
    class_node_kinds: &[
        "class_declaration",
        "struct_declaration",
        "record_declaration",
    ],
    interface_node_kinds: &["interface_declaration"],
    enum_node_kinds: &["enum_declaration"],
    variant_node_kinds: &["enum_member_declaration"],
    member_constant_kinds: &[],
    decorated_def_kinds: &[],
    decorator_node_kind: None,
    base_node_kinds: &["base_list"],
    type_decl_node_kinds: &["delegate_declaration"],
    type_spec_node_kinds: &[],
    struct_type_kind: None,
    interface_type_kind: None,
    field_container_kinds: &[],
    field_node_kinds: &["field_declaration", "event_field_declaration"],
    variable_field_kinds: &[],
    body_wrapper_kinds: &["namespace_declaration", "file_scoped_namespace_declaration"],
    class_body_kinds: &["declaration_list", "enum_member_declaration_list"],
    function_body_kinds: &["block", "arrow_expression_clause"],
    value_decl_node_kinds: &[],
    value_spec_node_kinds: &[],
    value_name_kind: "identifier",
    variable_declarator_kind: Some("variable_declarator"),
    import_node_kinds: &["using_directive"],
    import_spec_kinds: &[],
    call_node_kinds: &[
        "invocation_expression",
        "object_creation_expression",
        "implicit_object_creation_expression",
        "constructor_initializer",
    ],
    type_construction_kinds: &[],
    name_field: "name",
    body_field: Some("body"),
    type_field: "type",
    receiver_field: None,
    import_path_field: None,
    extends_field: None,
    value_name_field: None,
    value_type_field: None,
    return_type_field: Some("returns"),
    construction_type_field: None,
    ts_language: || tree_sitter_c_sharp::LANGUAGE.into(),
    embedded: &[],
    conventions: &CsharpConventions,
    c_family: None,
    cpp_family: None,
    objc_family: None,
    ts_family: None,
    ts_language_by_ext: None,
    rust_family: None,
};
