// parser::spec::java_hand_written — Java's conventions as they were before the declarative row (issue #220 phase 2):
// the rollback path, and the oracle that `java_declarative_parity_tests.rs` compares `JAVA_SPEC` with. The module is
// compiled for the tests alone.

use tree_sitter::Node;

use super::conventions::{CallEntry, ClassInheritance, ImportEntry, LanguageConventions};
use super::java::{JAVA_CALL_NAME_FIELD, JAVA_CALL_TYPE_FIELD, JAVA_MODIFIERS, JAVA_SPEC};
use super::java_inheritance::java_class_inheritance;
use super::lang_spec::LangSpec;
use crate::parser::{node_field_text, node_text, qual};

/// Java's ORIGINAL hand-written behavioral conventions (ADR-0055 phase 3).
/// Superseded in production by `JavaDeclarativeConventions` (`java.rs`, issue #220
/// phase 2) for every method except `class_inheritance` (reused via
/// `java_class_inheritance`, not duplicated). Gated `#[cfg(test)]`: its only
/// caller is `JAVA_SPEC_LEGACY` below, the `java_declarative_parity_tests.rs`
/// oracle. Kept, not deleted, per the ADR rollback discipline.
pub(super) struct JavaConventions;

impl JavaConventions {
    /// Visibility from a declaration node's `modifiers` child. Java's access is
    /// a keyword on the declaration (`public`/`private`/`protected`), not a
    /// property of the name, so it must read the node. Absent modifier ⇒
    /// package-private, Java's default. source: JLS §6.6 (access control).
    fn visibility_from_modifiers(source: &str, node: Node) -> String {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if child.kind() == JAVA_MODIFIERS {
                let t = node_text(source, child);
                if t.contains("public") {
                    return "public".to_string();
                }
                if t.contains("private") {
                    return "private".to_string();
                }
                if t.contains("protected") {
                    return "protected".to_string();
                }
            }
        }
        "package".to_string()
    }
}

impl LanguageConventions for JavaConventions {
    fn visibility_of(&self, _name: &str) -> String {
        // Java visibility is node-based (see `node_visibility`), so this
        // name-only entry is never reached for Java: every emitter that
        // computes a Java node's visibility goes through `node_visibility`, and
        // `constant_visibility` (the only other `visibility_of` caller) fires
        // only for `value_decl_node_kinds`, which Java leaves empty. The
        // package-private default is returned for the trait obligation.
        // mutation note (§12): a mutant of this return value is EQUIVALENT for
        // Java — no fixture can reach it (§9: no test for an unreachable path).
        "package".to_string()
    }

    fn receiver_type(&self, _receiver_text: &str) -> String {
        // Java methods scope by their enclosing type (context-based, via
        // `function_node_kinds` + `walk_defs`' `enclosing_class`), not by a
        // receiver node; `method_node_kinds` is empty, so `emit_method_recv` —
        // the only caller — never fires for Java.
        // mutation note (§12): EQUIVALENT for Java (unreachable path, §9).
        String::new()
    }

    fn def_qn(&self, scope: &str, name: &str, seq: u64) -> String {
        // Overloaded methods share `scope::name`; the per-file `#seq` suffix
        // makes each definition's primary key unique (matching the pre-migration
        // walker), so the collision dedup is a no-op.
        format!("{}#{seq}", qual(scope, name))
    }

    fn call_callee(&self, source: &str, call_node: Node) -> Option<String> {
        if let Some(callee) = super::java_callee::callee(source, call_node) {
            return Some(callee);
        }
        // `method_invocation` carries the callee in its `name` field; an
        // `object_creation_expression` (`new Foo()`) carries the class in its
        // `type` field instead. Prefer `name`, fall back to `type`.
        let name = node_field_text(source, call_node, JAVA_CALL_NAME_FIELD);
        let callee = if name.is_empty() {
            node_field_text(source, call_node, JAVA_CALL_TYPE_FIELD)
        } else {
            name
        };
        if callee.is_empty() {
            None
        } else {
            Some(callee)
        }
    }

    fn call_entry(
        &self,
        _source: &str,
        call_node: Node,
        caller_qn: &str,
        callee: &str,
        seq: u64,
    ) -> CallEntry {
        let line = call_node.start_position().row + 1;
        let col = call_node.start_position().column + 1;
        CallEntry {
            name: callee.to_string(),
            qualified_name: format!("{caller_qn}::call@{line}:{col}#{seq}"),
            visibility: "package".to_string(),
            properties: vec![
                ("callee_name".to_string(), callee.to_string()),
                // source: LSP 3.17 Base Protocol — positions are 0-based;
                // `col` above is 1-based, so `lsp_col` carries the raw
                // tree-sitter 0-based column separately. Read by
                // indexer::persist::node_columns::append_label_properties.
                (
                    "lsp_col".to_string(),
                    call_node.start_position().column.to_string(),
                ),
            ],
            start_line: call_node.start_position().row as u64 + 1,
            end_line: call_node.end_position().row as u64 + 1,
            ref_kind: "Calls",
            ref_to: callee.to_string(),
        }
    }

    fn imports_of(
        &self,
        source: &str,
        _spec: &LangSpec,
        import_stmt: Node,
        scope: &str,
    ) -> Vec<ImportEntry> {
        // `import a.b.C;` or `import static a.b.C.method;`. One statement is one
        // import; strip the keywords and trailing `;`, keep the dotted path
        // verbatim (the resolver keys on the last segment).
        let text = node_text(source, import_stmt);
        let cleaned = text
            .trim()
            .trim_start_matches("import")
            .trim()
            .trim_start_matches("static")
            .trim()
            .trim_end_matches(';')
            .trim()
            .to_string();
        if cleaned.is_empty() {
            return Vec::new();
        }
        let display_name = cleaned.rsplit('.').next().unwrap_or("").to_string();
        vec![ImportEntry {
            display_name,
            qualified_name: qual(scope, &format!("import:{cleaned}")),
            ref_to: cleaned.clone(),
            properties: vec![("path".to_string(), cleaned)],
            visibility: "package".to_string(),
            start_line: import_stmt.start_position().row as u64 + 1,
            end_line: import_stmt.end_position().row as u64 + 1,
        }]
    }

    fn node_visibility(&self, source: &str, node: Node, _name: &str) -> String {
        Self::visibility_from_modifiers(source, node)
    }

    fn class_inheritance(&self, source: &str, spec: &LangSpec, node: Node) -> ClassInheritance {
        // Shared with `JavaDeclarativeConventions` — see
        // `java_class_inheritance`'s doc comment.
        java_class_inheritance(source, spec, node)
    }
}

static JAVA_CONVENTIONS: JavaConventions = JavaConventions;

/// Test-only twin of `JAVA_SPEC` wired to the hand-written `JavaConventions`
/// instead of the declarative wrapper — the parity oracle
/// `java_declarative_parity_tests.rs` parses the same corpus through both and
/// asserts identical output. Every field but `conventions` is copied verbatim
/// from `JAVA_SPEC` (all `LangSpec` fields are `Copy` types, so `..JAVA_SPEC`
/// is a plain field copy, not a move out of a `static`).
pub(crate) static JAVA_SPEC_LEGACY: LangSpec = LangSpec {
    conventions: &JAVA_CONVENTIONS,
    ..JAVA_SPEC
};
