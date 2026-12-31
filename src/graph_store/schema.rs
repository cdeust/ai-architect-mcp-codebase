// graph_store::schema — node-label list, REL_TABLES registry, relationship
// predicates, and schema-membership queries.
//
// Extracted from graph_store.rs (Fowler "Move Function") to keep the file
// under the §4.1 cap. Node/edge label constants live directly in this file
// (moved from graph_store.rs in the same split that added `AstNode`/
// `FileContent` — schema.rs no longer needs `use super::*` for them).

// ---------------------------------------------------------------------------
// Node labels — source: stages/stage-3.md §schema (Shannon spec, 3a subset)
// ---------------------------------------------------------------------------

pub const NODE_DIRECTORY: &str = "Directory"; // source: stages/stage-3.md §schema
pub const NODE_FILE: &str = "File"; // source: stages/stage-3.md §schema
pub const NODE_MODULE: &str = "Module"; // source: stages/stage-3.md §schema
pub const NODE_FUNCTION: &str = "Function"; // source: stages/stage-3.md §schema
pub const NODE_METHOD: &str = "Method"; // source: stages/stage-3.md §schema
pub const NODE_STRUCT: &str = "Struct"; // source: stages/stage-3.md §schema
pub const NODE_ENUM: &str = "Enum"; // source: stages/stage-3.md §schema
pub const NODE_VARIANT: &str = "Variant"; // source: stages/stage-3.md §schema
pub const NODE_TRAIT: &str = "Trait"; // source: stages/stage-3.md §schema
pub const NODE_FIELD: &str = "Field"; // source: stages/stage-3.md §schema
pub const NODE_CONSTANT: &str = "Constant"; // source: stages/stage-3.md §schema
pub const NODE_TYPE_ALIAS: &str = "TypeAlias"; // source: stages/stage-3.md §schema
pub const NODE_IMPORT: &str = "Import"; // source: stages/stage-3.md §schema
pub const NODE_CALL_SITE: &str = "CallSite"; // source: stages/stage-3.md §schema
pub const NODE_COMMUNITY: &str = "Community"; // source: stages/stage-3c.md §4.1
pub const NODE_PROCESS: &str = "Process"; // source: stages/stage-3c.md §4.1
pub const NODE_STDLIB_SYMBOL: &str = "StdlibSymbol"; // source: stages/stage-3b-v2.md §5 Layer 5

// Issue #284 (lot 5) — attribution of an unresolvable `CallSite`. The value
// `CallSite.unresolved_reason` carries when the site's file sits outside every
// compiled Cargo target (written by the resolution passes, #393, and LSP pass)
// (`indexer::cargo_targets::TargetMap::is_outside_targets`): the language
// server's crate graph never includes that file, so a
// `textDocument/definition` request would always answer `[]`, indistinguishable
// from a genuine "not found" (probe C, `tasks/plan-issues-282-283-284.md`
// §0.2). `''` (the column's own DEFAULT) means "not attributed", not
// "resolved" — `CallSite.is_resolved` still carries that flag on its own.
// Shared by the writer (`lsp_resolver::pass`) and the reader
// (`clustering::impact_reasons`) so the string can never drift between them.
pub const CALLSITE_UNRESOLVED_REASON_OUTSIDE_TARGETS: &str = "outside_compiled_targets";

// History layer — temporal axis over the structural snapshot.
// source: second-brain history requirement — the graph must track not just
// the current state of an entity but its evolution: which commits touched it,
// and the chain of its successive versions. A `Commit` is a point in git
// history; a `Version` is one revision of an entity (a File or a symbol) as it
// stood at a particular commit. The structural graph remains the HEAD
// snapshot; the version spine hangs off it via VersionOf/ChangedIn edges so
// every entity stays traversable in both directions across time.
pub const NODE_COMMIT: &str = "Commit";
pub const NODE_VERSION: &str = "Version";

// Infrastructure-as-code layer (issue #63) — deployment surface as first-class
// graph material, mirroring DeusData/codebase-memory-mcp's pass_k8s.c (Resource
// nodes per K8s kind, Module nodes per Kustomize overlay) and pass_infrascan.c
// (Dockerfile base image / stages / ports). AP adds these ALONGSIDE the existing
// File node for each manifest (the File already exists post-index); the IaC pass
// enriches, never replaces. source: issue #63 acceptance criteria 1-3.
//
// IacResource — one node per K8s manifest document (Deployment/Service/ConfigMap/
// …) AND per Dockerfile build target. `resource_kind` discriminates the concrete
// kind ("Deployment", "Dockerfile", …); `source` is "k8s" | "dockerfile". The id
// is `<file-rel>::<discriminator>` so the incremental pass's per-file symbol
// purge (`starts_with(id, "<rel>::")`) reclaims it on reparse with zero new purge
// code (issue #62 integration).
pub const NODE_IAC_RESOURCE: &str = "IacResource";
// IacModule — one node per Kustomize overlay (kustomization.yaml). Mirrors CBM's
// "Module" node; renamed to avoid colliding with the code `Module` label.
pub const NODE_IAC_MODULE: &str = "IacModule";
// IacImage — a container image reference (Dockerfile `FROM`, K8s container
// `image:`). Shared/deduplicated external-ref node (like StdlibSymbol): keyed by
// the normalized reference string, never per-file, so it is not purged per file.
pub const NODE_IAC_IMAGE: &str = "IacImage";

// Full-AST layer (opt-in via `full_ast`, #448) — every tree-sitter node of
// every parsed file, not just the spec walkers' symbols. source: full-AST
// persistence contract — "a parsed file is entirely indexed and queryable
// without tokens": the pre-existing schema above is a SEMANTIC projection
// (Function/Struct/... only), so any node the spec walkers don't recognize
// (a raw expression, a punctuation token, a comment) was silently dropped.
// `AstNode` is the lossless layer underneath it — one row per tree-sitter
// node, named AND anonymous, reconstructible into the exact original tree.
pub const NODE_AST_NODE: &str = "AstNode";
// `FileContent` carries one row per parsed file: the zstd-compressed source
// bytes, so any `AstNode`'s exact text is recoverable via
// decompress-then-byte-slice — no second file read, no re-parse, no LLM
// context spent reconstructing source the store already has.
pub const NODE_FILE_CONTENT: &str = "FileContent";

// ---------------------------------------------------------------------------
// Edge kinds — source: stages/stage-3.md §schema (Shannon spec, 3a subset)
// ---------------------------------------------------------------------------

#[allow(dead_code)] // used in stage 3b — resolution edge kind lookup
pub const EDGE_CONTAINS: &str = "Contains"; // source: stages/stage-3.md §schema
#[allow(dead_code)] // used in stage 3b — resolution edge kind lookup
pub const EDGE_DEFINES: &str = "Defines"; // source: stages/stage-3.md §schema
#[allow(dead_code)] // used in stage 3b — resolution edge kind lookup
pub const EDGE_HAS_METHOD: &str = "HasMethod"; // source: stages/stage-3.md §schema
#[allow(dead_code)] // used in stage 3b — resolution edge kind lookup
pub const EDGE_HAS_FIELD: &str = "HasField"; // source: stages/stage-3.md §schema
#[allow(dead_code)] // used in stage 3b — resolution edge kind lookup
pub const EDGE_HAS_VARIANT: &str = "HasVariant"; // source: stages/stage-3.md §schema

// ---------------------------------------------------------------------------
// Schema DDL generators
// ---------------------------------------------------------------------------

pub(crate) const NODE_LABELS: &[&str] = &[
    NODE_DIRECTORY,
    NODE_FILE,
    NODE_MODULE,
    NODE_FUNCTION,
    NODE_METHOD,
    NODE_STRUCT,
    NODE_ENUM,
    NODE_VARIANT,
    NODE_TRAIT,
    NODE_FIELD,
    NODE_CONSTANT,
    NODE_TYPE_ALIAS,
    NODE_IMPORT,
    NODE_CALL_SITE,
    NODE_COMMUNITY,
    NODE_PROCESS,
    NODE_STDLIB_SYMBOL,
    NODE_COMMIT,
    NODE_VERSION,
    // Infrastructure-as-code layer (issue #63).
    NODE_IAC_RESOURCE,
    NODE_IAC_MODULE,
    NODE_IAC_IMAGE,
    // Full-AST layer.
    NODE_AST_NODE,
    NODE_FILE_CONTENT,
];

/// Single source of truth for all relationship tables: (name, from, to).
/// Used for DDL generation, endpoint lookup, and edge counting.
/// LadybugDB does not support REL TABLE GROUP in the lbug 0.15.x Rust crate
/// (no references in source). We create one rel table per (source, target) pair
/// with a naming convention: `{Kind}_{From}_{To}`.
pub const REL_TABLES: &[(&str, &str, &str)] = &[
    // Contains — source: stages/stage-3.md §schema
    ("Contains_Dir_File", NODE_DIRECTORY, NODE_FILE),
    ("Contains_Dir_Dir", NODE_DIRECTORY, NODE_DIRECTORY),
    ("Contains_File_Module", NODE_FILE, NODE_MODULE),
    // Defines — source: stages/stage-3.md §schema
    ("Defines_File_Function", NODE_FILE, NODE_FUNCTION),
    ("Defines_File_Struct", NODE_FILE, NODE_STRUCT),
    ("Defines_File_Enum", NODE_FILE, NODE_ENUM),
    ("Defines_File_Trait", NODE_FILE, NODE_TRAIT),
    ("Defines_File_Constant", NODE_FILE, NODE_CONSTANT),
    ("Defines_File_TypeAlias", NODE_FILE, NODE_TYPE_ALIAS),
    // source: B1 fix — Q9/Q14 expect File->Import edges, and resolver
    // also needs to walk a Module->Import parent for mod-nested uses.
    ("Defines_File_Import", NODE_FILE, NODE_IMPORT),
    ("Defines_Module_Import", NODE_MODULE, NODE_IMPORT),
    ("Defines_Module_Function", NODE_MODULE, NODE_FUNCTION),
    ("Defines_Module_Struct", NODE_MODULE, NODE_STRUCT),
    ("Defines_Module_Enum", NODE_MODULE, NODE_ENUM),
    ("Defines_Module_Trait", NODE_MODULE, NODE_TRAIT),
    ("Defines_Module_Constant", NODE_MODULE, NODE_CONSTANT),
    ("Defines_Module_TypeAlias", NODE_MODULE, NODE_TYPE_ALIAS),
    // HasMethod — source: stages/stage-3.md §schema
    ("HasMethod_Struct_Method", NODE_STRUCT, NODE_METHOD),
    ("HasMethod_Enum_Method", NODE_ENUM, NODE_METHOD),
    ("HasMethod_Trait_Method", NODE_TRAIT, NODE_METHOD),
    // HasField — source: stages/stage-3.md §schema
    ("HasField_Struct_Field", NODE_STRUCT, NODE_FIELD),
    ("HasField_Enum_Field", NODE_ENUM, NODE_FIELD),
    // HasVariant — source: stages/stage-3.md §schema
    ("HasVariant_Enum_Variant", NODE_ENUM, NODE_VARIANT),
    // Imports — source: stages/stage-3b.md §2, §3
    ("Imports_File_File", NODE_FILE, NODE_FILE),
    // References — all-file indexing: a non-code file (e.g. Markdown doc)
    // pointing at another file via a relative link `[text](./path)`. Distinct
    // from Imports (code dependency); this is documentation/reference cross-
    // linking so the graph connects docs to the files they describe.
    ("References_File_File", NODE_FILE, NODE_FILE),
    ("Imports_File_Module", NODE_FILE, NODE_MODULE),
    ("Imports_File_Function", NODE_FILE, NODE_FUNCTION),
    ("Imports_File_Method", NODE_FILE, NODE_METHOD),
    ("Imports_File_Struct", NODE_FILE, NODE_STRUCT),
    ("Imports_File_Enum", NODE_FILE, NODE_ENUM),
    ("Imports_File_Trait", NODE_FILE, NODE_TRAIT),
    ("Imports_File_Constant", NODE_FILE, NODE_CONSTANT),
    ("Imports_File_TypeAlias", NODE_FILE, NODE_TYPE_ALIAS),
    ("Imports_Module_Function", NODE_MODULE, NODE_FUNCTION),
    ("Imports_Module_Struct", NODE_MODULE, NODE_STRUCT),
    ("Imports_Module_Enum", NODE_MODULE, NODE_ENUM),
    ("Imports_Module_Trait", NODE_MODULE, NODE_TRAIT),
    ("Imports_Module_Constant", NODE_MODULE, NODE_CONSTANT),
    ("Imports_Module_TypeAlias", NODE_MODULE, NODE_TYPE_ALIAS),
    // Calls — source: stages/stage-3b.md §2, §3
    ("Calls_Function_Function", NODE_FUNCTION, NODE_FUNCTION),
    ("Calls_Function_Method", NODE_FUNCTION, NODE_METHOD),
    ("Calls_Method_Function", NODE_METHOD, NODE_FUNCTION),
    ("Calls_Method_Method", NODE_METHOD, NODE_METHOD),
    // source: Spike B' BUG #12 fix — the parser emits a Defines edge from
    // Function/Method to a CallSite (parser/python.rs:485) but no rel table
    // existed for it, so every insert silently dropped. CallSite nodes were
    // orphans in the graph. Adding these tables restores the linkage.
    ("Defines_Function_CallSite", NODE_FUNCTION, NODE_CALL_SITE),
    ("Defines_Method_CallSite", NODE_METHOD, NODE_CALL_SITE),
    // CallSite → callee — emitted by resolver when the callee resolves.
    ("Calls_CallSite_Function", NODE_CALL_SITE, NODE_FUNCTION),
    ("Calls_CallSite_Method", NODE_CALL_SITE, NODE_METHOD),
    (
        "Calls_CallSite_StdlibSymbol",
        NODE_CALL_SITE,
        NODE_STDLIB_SYMBOL,
    ),
    // A call naming a type (`Tier(1)`, a class instantiation) resolves to a
    // Struct; its symbol-level twin stays `Uses_*_Struct` (issue #356).
    ("Calls_CallSite_Struct", NODE_CALL_SITE, NODE_STRUCT),
    (CALLS_CALLSITE_ENUM, NODE_CALL_SITE, NODE_ENUM),
    // Implements — source: stages/stage-3b.md §2, §3
    ("Implements_Struct_Trait", NODE_STRUCT, NODE_TRAIT),
    ("Implements_Enum_Trait", NODE_ENUM, NODE_TRAIT),
    // Extends — source: stages/stage-3b.md §2, §3
    ("Extends_Trait_Trait", NODE_TRAIT, NODE_TRAIT),
    // source: Spike B' BUG #9 fix — Python class inheritance (Cortex uses
    // Struct label for Python classes); resolved by resolve_extends.
    ("Extends_Struct_Struct", NODE_STRUCT, NODE_STRUCT),
    ("Extends_Enum_Enum", NODE_ENUM, NODE_ENUM),
    // Uses — source: stages/stage-3b.md §2, §3
    ("Uses_Function_Struct", NODE_FUNCTION, NODE_STRUCT),
    ("Uses_Function_Enum", NODE_FUNCTION, NODE_ENUM),
    ("Uses_Function_Trait", NODE_FUNCTION, NODE_TRAIT),
    ("Uses_Function_TypeAlias", NODE_FUNCTION, NODE_TYPE_ALIAS),
    ("Uses_Method_Struct", NODE_METHOD, NODE_STRUCT),
    ("Uses_Method_Enum", NODE_METHOD, NODE_ENUM),
    ("Uses_Method_Trait", NODE_METHOD, NODE_TRAIT),
    ("Uses_Method_TypeAlias", NODE_METHOD, NODE_TYPE_ALIAS),
    ("Uses_Struct_Struct", NODE_STRUCT, NODE_STRUCT),
    ("Uses_Struct_Enum", NODE_STRUCT, NODE_ENUM),
    ("Uses_Struct_Trait", NODE_STRUCT, NODE_TRAIT),
    ("Uses_Field_Struct", NODE_FIELD, NODE_STRUCT),
    ("Uses_Field_Enum", NODE_FIELD, NODE_ENUM),
    ("Uses_Field_Trait", NODE_FIELD, NODE_TRAIT),
    ("Uses_Field_TypeAlias", NODE_FIELD, NODE_TYPE_ALIAS),
    // 3b-v2 Layer 5 (stdlib index) + Layer 4 (macro expansion) — source:
    // stages/stage-3b-v2.md §5. Stdlib targets carry resolution_method
    // = "stdlib-index" (confidence 0.95) or "macro-expansion" (0.85).
    (
        "Calls_Function_StdlibSymbol",
        NODE_FUNCTION,
        NODE_STDLIB_SYMBOL,
    ),
    ("Calls_Method_StdlibSymbol", NODE_METHOD, NODE_STDLIB_SYMBOL),
    (
        "Implements_Struct_StdlibSymbol",
        NODE_STRUCT,
        NODE_STDLIB_SYMBOL,
    ),
    (
        "Implements_Enum_StdlibSymbol",
        NODE_ENUM,
        NODE_STDLIB_SYMBOL,
    ),
    // 3c MemberOf — source: stages/stage-3c.md §4.2
    ("MemberOf_Function_Community", NODE_FUNCTION, NODE_COMMUNITY),
    ("MemberOf_Method_Community", NODE_METHOD, NODE_COMMUNITY),
    ("MemberOf_Struct_Community", NODE_STRUCT, NODE_COMMUNITY),
    ("MemberOf_Enum_Community", NODE_ENUM, NODE_COMMUNITY),
    ("MemberOf_Trait_Community", NODE_TRAIT, NODE_COMMUNITY),
    ("MemberOf_Constant_Community", NODE_CONSTANT, NODE_COMMUNITY),
    (
        "MemberOf_TypeAlias_Community",
        NODE_TYPE_ALIAS,
        NODE_COMMUNITY,
    ),
    ("MemberOf_Module_Community", NODE_MODULE, NODE_COMMUNITY),
    // 3c EntryPointOf — source: stages/stage-3c.md §4.2
    ("EntryPointOf_Function_Process", NODE_FUNCTION, NODE_PROCESS),
    ("EntryPointOf_Method_Process", NODE_METHOD, NODE_PROCESS),
    // 3c ParticipatesIn — source: stages/stage-3c.md §4.2
    (
        "ParticipatesIn_Function_Process",
        NODE_FUNCTION,
        NODE_PROCESS,
    ),
    ("ParticipatesIn_Method_Process", NODE_METHOD, NODE_PROCESS),
    // History layer — source: second-brain history requirement.
    // Commit lineage + per-entity version spine. Every edge is read in both
    // directions by the query surface, so a consumer can walk:
    //   entity  <-VersionOf-  Version  -ChangedIn->  Commit  -PreviousVersion->  Commit
    // and the reverse (a commit's changed entities, a version's successor).
    // PreviousVersion_Version_Version chains an entity's own revisions over
    // time; PreviousVersion_Commit_Commit is the commit ancestry (first parent).
    ("PreviousVersion_Commit_Commit", NODE_COMMIT, NODE_COMMIT),
    ("VersionOf_Version_File", NODE_VERSION, NODE_FILE),
    ("VersionOf_Version_Function", NODE_VERSION, NODE_FUNCTION),
    ("VersionOf_Version_Method", NODE_VERSION, NODE_METHOD),
    ("VersionOf_Version_Struct", NODE_VERSION, NODE_STRUCT),
    ("VersionOf_Version_Enum", NODE_VERSION, NODE_ENUM),
    ("VersionOf_Version_Trait", NODE_VERSION, NODE_TRAIT),
    ("ChangedIn_Version_Commit", NODE_VERSION, NODE_COMMIT),
    (
        "PreviousVersion_Version_Version",
        NODE_VERSION,
        NODE_VERSION,
    ),
    // Temporal coupling (issue #58) — Tornhill-style git co-change. One
    // File→File edge per pair that changed together often enough; properties
    // carry the coupling strength. source: Tornhill 2015 (temporal coupling),
    // thresholds from DeusData/codebase-memory-mcp pass_githistory.c.
    ("FILE_CHANGES_WITH", NODE_FILE, NODE_FILE),
    // Runtime-observed calls (issue #58) — ingest_traces creates these where a
    // runtime caller→callee has NO static Calls edge (the divergence signal:
    // runtime truth the static resolver missed). Symbol-level, so one table per
    // (Function|Method)×(Function|Method) callable pair.
    (
        "OBSERVED_CALLS_Function_Function",
        NODE_FUNCTION,
        NODE_FUNCTION,
    ),
    ("OBSERVED_CALLS_Function_Method", NODE_FUNCTION, NODE_METHOD),
    ("OBSERVED_CALLS_Method_Function", NODE_METHOD, NODE_FUNCTION),
    ("OBSERVED_CALLS_Method_Method", NODE_METHOD, NODE_METHOD),
    // Infrastructure-as-code layer (issue #63).
    //
    // Defines_File_Iac* are structural facts (the file literally contains this
    // manifest) — the `Defines_` prefix routes them through the structural-
    // provenance shape (confidence 1.0, "iac-direct"), exactly like File→symbol.
    ("Defines_File_IacResource", NODE_FILE, NODE_IAC_RESOURCE),
    ("Defines_File_IacModule", NODE_FILE, NODE_IAC_MODULE),
    // Imports_* are the reference edges. The `Imports_` prefix is deliberate:
    // `clustering::get_impact` reverse-traverses every `Imports_*` table, so a
    // manifest that references a File/image/base-overlay is reported as a
    // reverse-dependent with zero changes to the impact walker (issue #63
    // criterion 5). All carry (confidence, resolution_method): confidence < 1.0
    // marks the heuristic cross-file name/path resolutions (misses reported, not
    // faked — issue #63 criterion 3); `resolution_method` carries the provenance
    // (e.g. "iac-name-match:ConfigMap/app-config").
    (
        "Imports_IacResource_IacImage",
        NODE_IAC_RESOURCE,
        NODE_IAC_IMAGE,
    ),
    ("Imports_IacResource_File", NODE_IAC_RESOURCE, NODE_FILE),
    ("Imports_IacModule_File", NODE_IAC_MODULE, NODE_FILE),
    (
        "Imports_IacModule_IacModule",
        NODE_IAC_MODULE,
        NODE_IAC_MODULE,
    ),
    // Full-AST layer. `Defines_File_AstNode` (File -> the file's ROOT AstNode
    // only) reuses the existing `Defines_` structural-provenance shape — free
    // confidence/resolution_method, zero DDL special-casing. `AstChild_*` is
    // the parent->child edge that makes the tree traversable in the graph
    // itself (in addition to the `parent_id`/`child_index` node columns,
    // which make it reconstructible without any edge traversal at all).
    ("Defines_File_AstNode", NODE_FILE, NODE_AST_NODE),
    ("AstChild_AstNode_AstNode", NODE_AST_NODE, NODE_AST_NODE),
];

/// 3b resolution edge tables carry confidence + resolution_method properties.
/// source: stages/stage-3b.md §2 "Edge properties"
pub(crate) fn is_resolution_rel(name: &str) -> bool {
    name.starts_with("Imports_")
        || name.starts_with("Calls_")
        || name.starts_with("Implements_")
        || name.starts_with("Extends_")
        || name.starts_with("Uses_")
        || name.starts_with("References_")
}

/// Structural edges from the parser (Defines, HasMethod, HasField,
/// HasVariant) are ground-truth AST facts. After Spike B' BUG #4 fix
/// they also carry confidence + resolution_method so downstream
/// consumers see uniform provenance across all edge kinds — structural
/// edges default to (1.0, "direct-ast") at insert time.
///
/// source: Spike B' BUG #4 — audited ap_graph.json had confidence/reason
/// = None on all 67,427 edges including structural ones. Adding the
/// columns + populating defaults at emit time fixes that uniformly.
pub(crate) fn is_structural_provenance_rel(name: &str) -> bool {
    name.starts_with("Defines_")
        || name.starts_with("HasMethod_")
        || name.starts_with("HasField_")
        || name.starts_with("HasVariant_")
}

pub(crate) fn is_entrypoint_rel(name: &str) -> bool {
    name.starts_with("EntryPointOf_")
}

pub(crate) fn is_participates_rel(name: &str) -> bool {
    name.starts_with("ParticipatesIn_")
}

/// Temporal-coupling edge (issue #58): File→File git co-change.
pub(crate) fn is_cochange_rel(name: &str) -> bool {
    name == "FILE_CHANGES_WITH"
}

/// Runtime-observed call edge (issue #58): ingest_traces divergence signal.
pub(crate) fn is_observed_calls_rel(name: &str) -> bool {
    name.starts_with("OBSERVED_CALLS_")
}

/// Full-AST parent->child edge: carries `child_index` + `field_name` so a
/// graph-side traversal (not just the mirrored node columns) can reconstruct
/// sibling order and the field a child occupies in its parent, without a
/// second lookup per node.
pub(crate) fn is_ast_child_rel(name: &str) -> bool {
    name == "AstChild_AstNode_AstNode"
}

/// Symbol-level static Calls tables that ingest_traces annotates with an
/// `observed_count` (the runtime weight on a statically-known call). Excludes
/// the CallSite-level Calls tables — traces are symbol→symbol, not call-site.
pub fn is_observable_static_calls_rel(name: &str) -> bool {
    matches!(
        name,
        "Calls_Function_Function"
            | "Calls_Function_Method"
            | "Calls_Method_Function"
            | "Calls_Method_Method"
    )
}

/// Public schema check — single source of truth for "is this a valid rel
/// table name?" Producers that dynamically format edge type names should
/// validate against this before insertion to avoid schema-mismatch aborts.
pub fn is_known_rel_table(name: &str) -> bool {
    REL_TABLES.iter().any(|(n, _, _)| *n == name)
}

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
/// Every name this returns is present in [`REL_TABLES`], so the caller's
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

/// Single source of truth for "does this node label declare a `qualified_name`
/// column?" — mirrors `node_column_types`. A read-side traversal that binds
/// `n.qualified_name` MUST gate on this: lbug raises a hard Binder exception
/// (not a NULL) when a query references a property the matched label's table
/// does not declare, which silently drops the whole query's results. Labels
/// without it (File/Directory/Field/Import/CallSite/Community/Process/
/// StdlibSymbol/Commit/IacImage) are matched by `id` alone.
// source: node_table_ddl() — these are exactly the labels whose DDL lists a
// `qualified_name STRING` column.
pub fn label_has_qualified_name(label: &str) -> bool {
    matches!(
        label,
        NODE_MODULE
            | NODE_FUNCTION
            | NODE_METHOD
            | NODE_STRUCT
            | NODE_ENUM
            | NODE_VARIANT
            | NODE_TRAIT
            | NODE_CONSTANT
            | NODE_TYPE_ALIAS
            | NODE_VERSION
            | NODE_IAC_RESOURCE
            | NODE_IAC_MODULE
    )
}
