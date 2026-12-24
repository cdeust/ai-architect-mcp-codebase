// indexer::persist::public_api — which symbols of a dependency's file belong to its public API surface, the only ones
// that the `public_api` tier stores (ADR-4253701 §Decision 1).

use crate::parser;

/// PublicApi-tier gate: true iff `node` belongs on the dependency's public
/// API surface. Only applied to files under dependency directories — see
/// `restrict_to_public_api` at the call site.
/// source: ADR-4253701 §Decision 1 ("public_api": only visibility==public
/// symbols persisted from dependency files).
pub(super) fn keep_under_public_api<'a>(
    node: &'a parser::ExtractedNode,
    language: &str,
    dropped_enums: &mut std::collections::HashSet<&'a str>,
) -> bool {
    if node.label == "Variant" {
        let Some((enum_qn, _)) = node.qualified_name.rsplit_once("::") else {
            return true;
        };
        return !dropped_enums.contains(enum_qn);
    }
    if !is_visibility_declaring_label(&node.label) {
        // Import, CallSite, Module, File, Directory: no declared-visibility
        // contract to filter on. Kept as-is — they are structural/navigation
        // nodes, not part of the "public API surface" the tier scopes.
        return true;
    }
    if is_public_symbol(language, &node.visibility) {
        true
    } else {
        if node.label == "Enum" {
            dropped_enums.insert(node.qualified_name.as_str());
        }
        false
    }
}

/// True for node labels whose `visibility` field is genuinely populated by
/// every parser via an explicit visibility/export check. `Variant` is
/// excluded — see `keep_under_public_api`.
/// source: src/parser/rust/extract/g2.rs,g3.rs (Function/Method/Struct/Enum/
/// Trait/Field/Constant/TypeAlias all call extract_visibility()) and
/// src/parser/typescript/extract/g1.rs:47,79 (export-keyword check).
fn is_visibility_declaring_label(label: &str) -> bool {
    matches!(
        label,
        "Function" | "Method" | "Struct" | "Enum" | "Trait" | "Field" | "Constant" | "TypeAlias"
    )
}

/// True when `visibility` denotes a publicly visible symbol for `language`.
///
/// Python's parser convention has the OPPOSITE polarity of every other
/// supported language: `python_visibility` (src/parser/python/mod.rs:105-116,
/// tested at lines 205-211) emits "" for a PUBLIC name and "private" for an
/// underscore-prefixed one. Rust/TypeScript/JVM/Go/Swift emit "" when no
/// visibility keyword is present (module-private by default) and a keyword
/// token ("pub"/"export"/"public"/"open") when the symbol is public.
/// Deliberately NOT reusing clustering::process::PUBLIC_VISIBILITY_VALUES:
/// that list's "public" entry for Python never matches python_visibility's
/// actual output ("" or "private"), which would silently exclude every
/// Python symbol from this filter — a Bug-5-class inconsistency this
/// function avoids rather than propagates.
/// source: src/parser/{rust,typescript}/mod.rs visibility tests
/// (rust/mod.rs:190 "pub", typescript/mod.rs:217 "pub"); python/mod.rs:205-211.
fn is_public_symbol(language: &str, visibility: &str) -> bool {
    if language == "python" {
        visibility != "private"
    } else {
        matches!(visibility, "pub" | "export" | "public" | "open")
    }
}
