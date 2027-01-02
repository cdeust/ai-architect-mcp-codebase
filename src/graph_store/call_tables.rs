//! The tables of [`super::REL_TABLES`] that a resolved call goes to.
use super::{NODE_FUNCTION, NODE_METHOD, NODE_STDLIB_SYMBOL, NODE_STRUCT};

/// Which relationship table a resolved caller→definition label pair belongs
/// in, for the two passes that turn a call reference into an edge: the static
/// resolver (`resolver::calls`) and the LSP fallback (`lsp_resolver::edges`).
///
/// `Calls` is `Function|Method -> Function|Method`. A target that is a type
/// (`Struct`/`Enum`/`Trait`/`TypeAlias`) is a tuple-struct constructor, an
/// enum-variant call or a type use; it degrades to `Uses` so the dependency
/// edge survives instead of being dropped — dropping it would hide a real
/// dependency from `get_impact`/`navigate`. Any other pair has no table and
/// yields `None`.
///
/// Every name this returns is present in [`super::REL_TABLES`], so the caller's
/// `is_known_rel_table` guard is a defence against a future schema edit
/// rather than a live filter.
///
/// source: stages/stage-3b.md §2. One home for a rule the two passes each
/// spelled out separately.
pub fn call_rel_table(caller_label: &str, target_label: &str) -> Option<String> {
    match (caller_label, target_label) {
        ("Function" | "Method", "Function" | "Method") => {
            Some(format!("Calls_{caller_label}_{target_label}"))
        }
        ("Function" | "Method", "Struct" | "Enum" | "Trait" | "TypeAlias") => {
            Some(format!("Uses_{caller_label}_{target_label}"))
        }
        _ => None,
    }
}

/// The row of a site that builds an enum without written constructor: its constants (ADR-0067).
pub(crate) const CALLS_CALLSITE_ENUM: &str = "Calls_CallSite_Enum";

/// The per-site twin of a resolved call's `Calls_*` edge: the table holding
/// one row from the `CallSite` itself to the same target (issue #335). `None`
/// for a target no such table is declared for (an Enum, Trait or TypeAlias).
pub fn call_site_rel_table(target_label: &str) -> Option<&'static str> {
    match target_label {
        NODE_FUNCTION => Some("Calls_CallSite_Function"),
        NODE_METHOD => Some("Calls_CallSite_Method"),
        NODE_STDLIB_SYMBOL => Some("Calls_CallSite_StdlibSymbol"),
        NODE_STRUCT => Some("Calls_CallSite_Struct"),
        _ => None,
    }
}
