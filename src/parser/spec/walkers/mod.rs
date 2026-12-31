// parser::spec::walkers — the generic tree-sitter walkers (ADR-0055 §1).
//
// `walk_defs` / `walk_calls` / `walk_imports` / `walk_embedded` consume a
// `&LangSpec` (node-kind data) and a `&dyn LanguageConventions` (behavior) and
// produce the EXISTING, unchanged `ParseResult` / `ExtractedNode` /
// `ExtractedRef` contract. One implementation each, replacing the per-language
// hand-written walkers one language at a time behind the accuracy gate.
//
// The walker skeleton spans the structural patterns of the migrated languages,
// each pattern gated by (empty-for-non-applicable) spec data:
//   - Go   uses `method_node_kinds` (receiver-scoped), `type_decl_node_kinds`
//          (struct/interface/alias with fields), and a multi-name DFS constant
//          path. It leaves `class_node_kinds` / `decorated_def_kinds` empty.
//   - Python uses `class_node_kinds` (recurse into the body; in-class functions
//          become methods by enclosing scope), `decorated_def_kinds`, and a
//          field-based constant path. It leaves `method_node_kinds` /
//          `type_decl_node_kinds` empty.
// A node kind belongs to exactly one slice, so the dispatch is unambiguous and
// a language selects the arms it needs by populating (or emptying) its slices —
// OCP: adding a language is data, not a new walker (ADR-0055 §1.2).

mod calls;
mod clike;
mod clike_types;
mod constants;
mod cpp;
mod cpp_members;
mod csharp;
mod declarator;
mod defs;
mod embedded;
mod http_contract;
mod imports;
mod java_initializers;
mod java_owner;
mod objc;
mod rust;
mod rust_body;
mod rust_types;
mod type_uses;
mod types;
mod typescript;

pub(crate) use csharp::parse_csharp;
pub(crate) use defs::walk_defs;
pub(super) use types::collect_bases;

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};

use tree_sitter::{Node, Parser, Tree};

use super::lang_spec::LangSpec;
use super::py_receiver::PyReceiverScopes;
use super::rust_file::RustFile;
use super::ts_receiver::ReceiverScopes;
use crate::parser::value_reads::value_reads;
use crate::parser::{
    collect_error_ranges, count_parse_errors, parse_tree_too_deep, parse_with_timeout,
    ExtractedNode, ExtractedRef, IndexedParse, Language, ParseResult, MAX_TREE_DEPTH,
};

/// Mutable state threaded through a single file's walk. `next_seq` is the
/// per-file monotonic counter the conventions use to disambiguate overloads
/// (Go's `#seq` suffix) and to key call sites. `emitted_qns` backs the
/// def-QN collision dedup (Python's `@property`/`@setter` case); it is inert
/// for languages whose `def_qn` is already unique (Go's `#seq`).
pub(crate) struct WalkCtx<'a> {
    pub(super) source: &'a str,
    /// The file's repo-relative id — the outermost scope of the walk. Read by
    /// the `rust` walker, whose `impl` methods attach to `{file_path}::{Type}`
    /// regardless of the enclosing module (an `impl` inside `mod helpers` still
    /// scopes its methods to the file), so the scope alone cannot supply it.
    pub(super) file_path: &'a str,
    pub(super) nodes: Vec<ExtractedNode>,
    pub(super) refs: Vec<ExtractedRef>,
    pub(super) next_seq: u64,
    pub(super) emitted_qns: HashSet<String>,
    /// Issue #353. On the first walk of a Rust file that mentions `cfg`, the
    /// effective `#[cfg]` gate of every DEFINITION node, as (index in `nodes`,
    /// gate): call sites and other nodes are pushed by other walkers, so the
    /// index is what lines a gate up with its node. Used to find twins (one label
    /// and qualified name under distinct gates). `None` otherwise, so a file
    /// without `cfg` pays nothing.
    pub(super) cfg_gates: Option<Vec<(usize, String)>>,
    /// Issue #353. The (label, qualified name) pairs that have twins, each with
    /// the gates of its members, set only on the second walk of a file that has
    /// some: the emitters then append each twin's gate to its qualified name.
    /// Empty on every other walk.
    pub(super) twins: HashMap<(String, String), Vec<String>>,
    /// Issue #444. The binding tables the TS/JS constructed-receiver hint reads,
    /// built once per scope of THIS tree (node ids are per tree, so an embedded
    /// region's walk starts its own).
    pub(super) ts_receivers: ReceiverScopes,
    /// Issue #444. The same for the Python constructed-receiver hint.
    pub(super) py_receivers: PyReceiverScopes,
    /// What the file declares and binds, for a Rust file (ADR-0061).
    rust: Option<RustFile<'a>>,
    /// The package of a Java tree, read once.
    java_owners: java_owner::Packages,
    http_contracts: http_contract::HttpContracts,
    /// The ids given to the declarations and the call sites of a Java file that is being indexed.
    java_ids: Option<crate::java_unit::GraphIds>,
}

impl<'a> WalkCtx<'a> {
    /// A fresh walk of `source`. `cfg_gates` is `Some` on the first walk of a Rust
    /// file that mentions `cfg`; `twins` is non-empty only on the second walk.
    fn new(
        source: &'a str,
        file_path: &'a str,
        cfg_gates: Option<Vec<(usize, String)>>,
        twins: HashMap<(String, String), Vec<String>>,
    ) -> Self {
        WalkCtx {
            source,
            file_path,
            nodes: Vec::new(),
            refs: Vec::new(),
            next_seq: 0,
            emitted_qns: HashSet::new(),
            cfg_gates,
            twins,
            ts_receivers: ReceiverScopes::default(),
            py_receivers: PyReceiverScopes::default(),
            rust: None,
            java_owners: java_owner::Packages::default(),
            http_contracts: http_contract::HttpContracts::default(),
            java_ids: None,
        }
    }
}

impl WalkCtx<'_> {
    pub(super) fn next_seq(&mut self) -> u64 {
        self.next_seq += 1;
        self.next_seq
    }

    /// Notes the id of a declaration of a Java file that is being indexed.
    pub(super) fn note_java_declaration(&mut self, node: Node, qn: &str) {
        if let Some(ids) = &mut self.java_ids {
            ids.declarations.insert(node.id(), qn.into());
        }
    }

    /// Notes the number of a call site of a Java file that is being indexed.
    pub(super) fn note_java_site(&mut self, node: Node, seq: u64) {
        if let Some(ids) = &mut self.java_ids {
            ids.sites.insert(node.id(), seq as u32);
        }
    }

    /// Returns a unique QN: the input if unseen, else `qn@{start_line}` so every
    /// definition has a unique primary key while preserving the readable name
    /// for resolver name-based lookups. A no-op for `def_qn`s that are already
    /// unique (Go appends `#seq`), the mechanism for Python overload pairs.
    pub(super) fn dedup(&mut self, qn: String, start_line: u64) -> String {
        if self.emitted_qns.insert(qn.clone()) {
            return qn;
        }
        let unique = format!("{qn}@{start_line}");
        self.emitted_qns.insert(unique.clone());
        unique
    }
}

/// Parses `source` with `spec`'s grammar and extracts the uniform
/// `ParseResult`. This is the table-driven replacement for a language's
/// hand-written `parse_<lang>_file` entry point.
///
/// Preconditions: `spec.ts_language` is the grammar matching `source`'s
/// language; `file_path` is the file's repo-relative id (the top scope).
/// Postconditions: returns `Ok(ParseResult)` whose `nodes`/`refs` are exactly
/// what the generic walkers emit for `source`, plus the shared parse-error
/// signals; `Err` only on grammar-set or parse-timeout failure. Invariant:
/// the public `ExtractedNode`/`ExtractedRef` contract is unchanged.
pub(crate) fn parse_with_spec(
    spec: &LangSpec,
    source: &str,
    file_path: &str,
) -> Result<ParseResult, String> {
    parse_with_spec_mode(spec, source, file_path, ParseMode::Standard).map(|result| result.parsed)
}

/// The same tree also supplies what the indexer keeps out of the public `ParseResult`.
pub(in crate::parser) fn parse_for_index(
    spec: &LangSpec,
    source: &str,
    file_path: &str,
) -> Result<IndexedParse, String> {
    parse_with_spec_mode(spec, source, file_path, ParseMode::Index)
}

/// `parse_with_spec` with the #353 twin identity switched off: the walk that
/// existed before it. Only the identity test uses it, to compare the two over
/// every Rust file of the repository.
#[cfg(test)]
pub(crate) fn parse_with_spec_no_twins(
    spec: &LangSpec,
    source: &str,
    file_path: &str,
) -> Result<ParseResult, String> {
    parse_with_spec_mode(spec, source, file_path, ParseMode::WithoutTwins)
        .map(|result| result.parsed)
}

enum ParseMode {
    Standard,
    Index,
    #[cfg(test)]
    WithoutTwins,
}

fn parse_with_spec_mode(
    spec: &LangSpec,
    source: &str,
    file_path: &str,
    mode: ParseMode,
) -> Result<IndexedParse, String> {
    // Most languages have one fixed grammar (`ts_language`); TypeScript selects
    // between its `typescript` and `tsx` grammars by file extension
    // (`ts_language_by_ext`), because JSX syntax is only in the tsx grammar.
    let lang: tree_sitter::Language = match spec.ts_language_by_ext {
        Some(select) => select(file_path),
        None => (spec.ts_language)(),
    };
    let mut parser = Parser::new();
    parser
        .set_language(&lang)
        .map_err(|e| format!("failed to set {:?} language: {e}", spec.language))?;
    let tree = parse_with_timeout(&mut parser, source)?;
    let (tree, rewritten) = cpp_rewrite(spec.language, &mut parser, source, tree);
    let source: &str = &walker_text(source, rewritten.as_deref());
    // Depth guard (issue #148): the definition walkers recurse one frame per tree
    // level, so a pathologically deep error-recovery tree would overflow the
    // stack or exhaust the heap. Reject before walking — a clean `Err` the
    // indexer maps to a Skipped file.
    if parse_tree_too_deep(tree.root_node(), MAX_TREE_DEPTH) {
        return Err(format!(
            "parse_tree_too_deep: exceeds {MAX_TREE_DEPTH} levels (adversarial or generated nesting)"
        ));
    }
    let track_gates = matches!(mode, ParseMode::Standard | ParseMode::Index)
        && spec.rust_family.is_some()
        && source.contains("cfg");
    let gates = track_gates.then(Vec::new);
    let mut ctx = WalkCtx::new(source, file_path, gates, HashMap::new());
    let rust = |_| RustFile::of(source, tree.root_node());
    ctx.rust = spec.rust_family.map(rust);
    let is_java = matches!(mode, ParseMode::Index) && spec.language == Language::Java;
    ctx.java_ids = is_java.then(Default::default);
    walk_defs(spec, &mut ctx, tree.root_node(), file_path, None);
    // Issue #353: a second walk only when the first found twins, so a file
    // without twins produces exactly the output it always did.
    if let Some(twins) = twin_keys(&ctx) {
        let rust = ctx.rust.take();
        ctx = WalkCtx::new(source, file_path, None, twins);
        ctx.rust = rust;
        walk_defs(spec, &mut ctx, tree.root_node(), file_path, None);
    }
    Ok(indexed_parse(ctx, tree.root_node(), spec.language, mode))
}

fn indexed_parse(
    ctx: WalkCtx<'_>,
    root: Node<'_>,
    language: Language,
    mode: ParseMode,
) -> IndexedParse {
    let is_index = matches!(mode, ParseMode::Index);
    let java_unit = ctx.java_ids.as_ref();
    IndexedParse {
        java_unit: java_unit.map(|ids| crate::java_unit::lower(ctx.source, root, ids)),
        parsed: ParseResult {
            nodes: ctx.nodes,
            refs: ctx.refs,
            parse_errors: count_parse_errors(root),
            error_ranges: collect_error_ranges(root),
        },
        ts_module_imports: if is_index
            && language == Language::TypeScript
            && Language::has_extension(ctx.file_path, "ts")
        {
            crate::parser::ts_module_init::sibling_imports(ctx.source, root)
        } else {
            None
        },
        value_reads: if is_index {
            value_reads(language, ctx.source, root)
        } else {
            BTreeSet::new()
        },
    }
}

/// Issue #410: unknown specifier macros turn a C++ header into ERROR nodes. A retry
/// with them blanked (same length) replaces the parse only when it has fewer errors,
/// so a file that parses cleanly, or that is not C++, keeps its parse. Returns the
/// tree kept and, when a retry won, the rewritten text it parsed.
fn cpp_rewrite(
    language: Language,
    parser: &mut Parser,
    source: &str,
    tree: Tree,
) -> (Tree, Option<String>) {
    if language != Language::Cpp {
        return (tree, None);
    }
    let mut best = count_parse_errors(tree.root_node());
    if best == 0 {
        return (tree, None);
    }
    let defined = count_type_definitions(tree.root_node());
    let (mut tree, mut rewritten) = (tree, None);
    for variant in super::cpp_macro_mask::variants(source) {
        let Ok(retry) = parse_with_timeout(parser, &variant) else {
            continue;
        };
        let errors = count_parse_errors(retry.root_node());
        let kept = count_type_definitions(retry.root_node());
        if keeps_rewrite((best, defined), (errors, kept)) {
            best = errors;
            rewritten = Some(variant);
            tree = retry;
        }
    }
    (tree, rewritten)
}

/// The text the walkers read: `source`, or the rewritten text with the bytes the
/// rewrite erased marked (same length, same offsets as the tree). The guard of a
/// catch parameter looks for the mark: an erased macro may have declared the name.
fn walker_text<'a>(source: &'a str, rewritten: Option<&str>) -> Cow<'a, str> {
    match rewritten {
        Some(blanked) => Cow::Owned(super::cpp_unreadable::mark_erased(source, blanked)),
        None => Cow::Borrowed(source),
    }
}

/// The (label, qualified name) pairs of `ctx`'s nodes that more than one item
/// emitted under DISTINCT gates, or `None` when there are none. Duplicates under
/// the SAME gate are not twins: they keep today's behaviour (the persistence
/// layer keeps the first).
fn twin_keys(ctx: &WalkCtx) -> Option<HashMap<(String, String), Vec<String>>> {
    let gates = ctx.cfg_gates.as_ref()?;
    let mut seen: HashMap<(&str, &str), HashSet<&str>> = HashMap::new();
    for (index, gate) in gates {
        let node = ctx.nodes.get(*index)?;
        seen.entry((node.label.as_str(), node.qualified_name.as_str()))
            .or_default()
            .insert(gate.as_str());
    }
    let twins: HashMap<(String, String), Vec<String>> = seen
        .into_iter()
        .filter(|(_, gates)| gates.len() > 1)
        .map(|((label, qn), gates)| {
            let mut gates: Vec<String> = gates.into_iter().map(str::to_string).collect();
            gates.sort_unstable();
            ((label.to_string(), qn.to_string()), gates)
        })
        .collect();
    (!twins.is_empty()).then_some(twins)
}

/// Whether a rewritten parse replaces the best one so far, each given as
/// (errors, type definitions). Fewer errors is not enough: a rewrite that loses
/// a class or a namespace the plain parse had is worse than the errors it removes.
fn keeps_rewrite(best: (u32, usize), rewritten: (u32, usize)) -> bool {
    rewritten.0 < best.0 && rewritten.1 >= best.1
}

/// Class, struct, union, enum and namespace definitions anywhere in the tree.
fn count_type_definitions(root: Node) -> usize {
    let mut count = 0;
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if matches!(
            node.kind(),
            "class_specifier"
                | "struct_specifier"
                | "union_specifier"
                | "enum_specifier"
                | "namespace_definition"
        ) {
            count += 1;
        }
        let mut cursor = node.walk();
        stack.extend(node.children(&mut cursor));
    }
    count
}

pub(super) fn kind_in(kinds: &[&str], k: &str) -> bool {
    kinds.contains(&k)
}

/// First direct child of `node` whose kind is in `kinds`, or `None`. The
/// cursor temporary is bound before the return so it drops before the cursor
/// (E0597), matching the hand-written parsers' `child_of_kind` helper.
fn first_child_in<'t>(node: Node<'t>, kinds: &[&str]) -> Option<Node<'t>> {
    let mut cursor = node.walk();
    let found = node
        .children(&mut cursor)
        .find(|c| kind_in(kinds, c.kind()));
    found
}

/// The class-like body to recurse into: the first `class_body_kinds` child when
/// the grammar exposes bodies as child nodes (Kotlin), else the `body_field`
/// child (Go/Python/Java). `None` when neither is present (bodiless class).
pub(super) fn class_body_of<'t>(spec: &LangSpec, node: Node<'t>) -> Option<Node<'t>> {
    if !spec.class_body_kinds.is_empty() {
        return first_child_in(node, spec.class_body_kinds);
    }
    spec.body_field.and_then(|f| node.child_by_field_name(f))
}

/// The node to scan for calls in a function/method, selected by whether the
/// grammar names a body field:
///   - `body_field` set (Go/Python/Java/Swift): use the named body child; if the
///     grammar omits it on this node (Swift `subscript_declaration`, which has no
///     `body` field), fall back to the first `function_body_kinds` child (Swift
///     `computed_property`) — and to nothing when neither is present (a bodiless
///     abstract method), so no unrelated sub-expression is scanned.
///   - `body_field` unset (Kotlin): the body IS a child node
///     (`function_body_kinds`); an expression-bodied `fun f() = g()` has no such
///     child, so the whole declaration node is the fallback scan target.
///
/// This split keeps the risky whole-node fallback confined to grammars with no
/// named body field (Kotlin), where it is the only way to reach an expression
/// body; a named-field grammar (Swift) never scans a whole declaration, so a
/// call inside a parameter default value is not spuriously collected.
pub(super) fn call_scan_of<'t>(spec: &LangSpec, node: Node<'t>) -> Option<Node<'t>> {
    if let Some(field) = spec.body_field {
        if let Some(body) = node.child_by_field_name(field) {
            return Some(body);
        }
        return first_child_in(node, spec.function_body_kinds);
    }
    if !spec.function_body_kinds.is_empty() {
        return first_child_in(node, spec.function_body_kinds).or(Some(node));
    }
    None
}

pub(super) fn line_of(node: Node) -> u64 {
    node.start_position().row as u64 + 1
}

pub(super) fn end_line_of(node: Node) -> u64 {
    node.end_position().row as u64 + 1
}

#[cfg(test)]
mod rewrite_tests {
    use super::keeps_rewrite;

    #[test]
    fn a_rewrite_is_kept_only_with_fewer_errors_and_no_lost_type() {
        // (errors, type definitions): the plain parse has 3 errors and 2 types.
        assert!(keeps_rewrite((3, 2), (1, 2)), "fewer errors, same types");
        assert!(keeps_rewrite((3, 2), (0, 5)), "fewer errors, more types");
        assert!(
            !keeps_rewrite((3, 2), (1, 1)),
            "fewer errors but a class lost"
        );
        assert!(!keeps_rewrite((3, 2), (3, 2)), "no fewer errors");
        assert!(!keeps_rewrite((3, 2), (4, 9)), "more errors");
    }
}
