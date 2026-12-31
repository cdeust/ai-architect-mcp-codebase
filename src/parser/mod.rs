// parser — Multi-language tree-sitter parser module.
//
// Dispatches per language: all ten core languages
// (Go/Python/Java/Kotlin/Swift/C/C++/ObjC/TypeScript/Rust) now route through the
// table-driven spec walkers (`spec`, ADR-0055) — the strangler-fig migration is
// complete and no hand-written per-language module remains. All paths produce
// the same ParseResult/ExtractedNode/ExtractedRef types, so the indexer calls
// `parse_file_for_index(source, file_path, language)` and gets a uniform result
// regardless of language.

// Table-driven extraction (ADR-0055). Migrated languages route through the
// generic spec walkers; the rest stay on the hand-written modules above.
pub(crate) mod cfg_compact;
pub(crate) mod cfg_expr;
mod cfg_lex;
pub(crate) mod cobol;
pub(crate) mod generic_args;
pub(crate) mod python_initializer;
pub(crate) mod rust_item_gates;
mod spec;
pub(crate) mod ts_module_init;
mod value_reads;
pub(crate) use spec::grammar_for;
#[cfg(test)]
pub(crate) use spec::rust_cfg_gate::TWIN_MARK as CFG_TWIN_MARK;

// source: H2 fix — per-file tree-sitter parse timeout. 5 seconds is ~100x
// the typical parse time for a 1 MB source file on an M-series Mac (measured
// ~50 ms in practice) and matches the default suggested in the tree-sitter
// CLI (`--time-limit 5`). Parser::parse returns None when this is exceeded.
pub(crate) const PARSE_TIMEOUT_MICROS: u64 = 5_000_000;

/// Per-parse byte cap enforced at the `parse_file` boundary — the tool's only
/// untrusted-input entry point (the indexer hands it every file it walks; the
/// fuzz harness hands it arbitrary bytes). Inputs above this are rejected with a
/// clean `Err` BEFORE tree-sitter runs.
///
/// **Why a byte cap and not only the parse timeout (issue #148).** The 5 s
/// timeout above bounds a single parse's *time*, and with it a single parse's
/// RSS (~20 MB even for a 2.6 MB adversarial input — measured, see the
/// `oversized_input_is_rejected_before_the_expensive_parse` regression). It does
/// NOT bound the *accumulation* the scheduled 900 s libFuzzer search hits: with
/// no size cap, libFuzzer grows inputs without bound, each large adversarial
/// unit costs up to the full 5 s in tree-sitter's superlinear error recovery,
/// and libFuzzer retains it in its in-memory corpus (the `std::vector` the OOM
/// heap dump attributed 78 % of live heap to) until RSS crosses the 4096 MB
/// limit. Rejecting oversized inputs before the parse converges every oversized
/// mutant onto one early-return path — no tree-sitter work, no new coverage to
/// reward input growth, bounded corpus-unit size — so the search stays flat.
///
/// This is the same 1 MiB bound the indexer already applies on its file-read
/// path (`indexer::persist`); moving the canonical constant here puts it at the
/// true parse boundary so a *direct* caller of `parse_file` gets the same
/// defense-in-depth, and the indexer now references this constant rather than
/// duplicating it.
///
/// source: measured — the largest real source file in the eval corpus is
/// `tests/fixtures/graph_accuracy/server-transport/http_standalone_graph.py` at
/// 47 641 bytes; 1 MiB is a 22× margin over it, so no real file is dropped. The
/// upper bound matches the pre-existing indexer rationale (sqlite3.c ~7 MB, the
/// largest realistic hand-written file, is intentionally excluded — files above
/// 1 MiB are generated/minified and bring no graph value).
pub const MAX_PARSE_BYTES: u64 = 1_048_576;

/// Maximum tree-sitter parse-tree depth the recursive definition walkers will
/// descend. A tree deeper than this is rejected at the parse boundary with a
/// clean `Err` (mapped to a Skipped file by the indexer) BEFORE any walker runs.
///
/// **Why this is the load-bearing fix for issue #148.** The definition walkers
/// (`walk_defs`, `walk_c_defs`, `walk_cpp_defs`, `walk_ts_defs`, …) recurse one
/// stack frame per tree level. tree-sitter's error recovery on adversarial input
/// produces pathologically deep trees — a 1 KiB run of unbalanced C punctuation
/// parses to depth 853, a 4 KiB run to 3403 (measured) — so an unbounded walk
/// either overflows the stack (a SIGSEGV/abort `catch_unwind` cannot trap; this
/// is what a local ASAN fuzz run hits in `walk_c_defs` at a 4 KiB input) or, on a
/// larger stack, recurses far enough to exhaust the heap one frame at a time
/// (node-text `String`s, growing node/ref vecs) — the 4 GB libFuzzer OOM the
/// scheduled `parse_file_utf8` job reported. The pre-existing 5 s parse timeout
/// bounds a single parse's *time*, and the `MAX_PARSE_BYTES` cap bounds its
/// *size*, but neither bounds *depth*: the offending inputs are small (≤ 4 KiB,
/// libFuzzer's input ceiling) and parse in well under 5 s. Rejecting a too-deep
/// tree before the walk is the bound the reproducer actually needs.
///
/// source: measured — the deepest real source file in the eval corpus (a 47 KB
/// Python module) is depth 26; real code ceilings there. 512 is a ~20× margin
/// over real code (covering deeply-nested generated data-in-code) while sitting
/// far below the depth at which the recursive walkers exhaust the smallest
/// production thread stack (a 2 MiB tokio worker: ~512 frames ≈ 0.5 MiB) and far
/// below the pathological depths the fuzzer reaches at its 4 KiB size ceiling.
pub const MAX_TREE_DEPTH: usize = 512;

use std::ops::ControlFlow;
use std::time::{Duration, Instant};

use tree_sitter::{Node, ParseOptions, ParseState, Parser, Tree};

pub mod ast_capture;
pub(crate) mod header_dialect;
mod language;
pub use language::Language;
pub(crate) use value_reads::SWIFT_ONLY;

// ---------------------------------------------------------------------------
// Output labels — match graph_store NODE_* constants by value, not by import.
// ---------------------------------------------------------------------------

pub const LABEL_FUNCTION: &str = "Function";
pub const LABEL_METHOD: &str = "Method";
pub const LABEL_STRUCT: &str = "Struct";
pub const LABEL_ENUM: &str = "Enum";
pub const LABEL_VARIANT: &str = "Variant";
pub const LABEL_TRAIT: &str = "Trait";
pub const LABEL_FIELD: &str = "Field";
pub const LABEL_CONSTANT: &str = "Constant";
pub const LABEL_TYPE_ALIAS: &str = "TypeAlias";
pub const LABEL_IMPORT: &str = "Import";
pub const LABEL_MODULE: &str = "Module";
pub const LABEL_CALL_SITE: &str = "CallSite";

// ---------------------------------------------------------------------------
// Public types — shared contract for all language parsers
// ---------------------------------------------------------------------------

pub struct ParseResult {
    pub nodes: Vec<ExtractedNode>,
    pub refs: Vec<ExtractedRef>,
    // source: stages/stage-3.md §6.1 (parse_errors on the parser-port output)
    // and §10.5 ("Parse errors per file ... dropping it hides broken parses
    // behind clean node counts"). Count of tree-sitter ERROR/MISSING nodes in
    // the parsed tree — tree-sitter recovers from bad syntax into ERROR/MISSING
    // nodes rather than failing, so a non-fatal parse can still be degraded.
    // Cross-ref: GitNexus safe-parse.ts detects `root.hasError || root.isMissing`.
    pub parse_errors: u32,
    // 1-based inclusive (start_line, end_line) spans of the ERROR/MISSING regions
    // in the parse tree — the coverage-honesty signal (issue #57): constructs
    // inside these lines may be missing from the graph, so an agent should grep
    // them. Empty when the parse is clean. Capped (see `collect_error_ranges`) so
    // a pathologically broken file cannot bloat the coverage sidecar.
    // source: DeusData/codebase-memory-mcp index_coverage table — `parse_partial`
    // rows store 1-based line ranges as their `detail`.
    pub error_ranges: Vec<(u32, u32)>,
}

/// An indexer's parse, with evidence kept out of the public ParseResult.
pub(crate) struct IndexedParse {
    pub(crate) parsed: ParseResult,
    /// A clean .ts module with no unproved local initialization; entries are its evaluated sibling imports.
    pub(crate) ts_module_imports: Option<Vec<String>>,
    /// The names that the file reads as values (`value_reads`).
    pub(crate) value_reads: std::collections::BTreeSet<String>,
    /// What the Java type resolver reads of a Java file (ADR-0067).
    pub(crate) java_unit: Option<crate::java_unit::Unit>,
}

pub struct ExtractedNode {
    pub label: String,
    pub name: String,
    pub qualified_name: String,
    pub start_line: u64,
    pub end_line: u64,
    pub visibility: String,
    pub properties: Vec<(String, String)>,
}

pub struct ExtractedRef {
    pub kind: String,
    pub from_qualified_name: String,
    pub to_qualified_name: String,
}

// ---------------------------------------------------------------------------
// Unified entry point
// ---------------------------------------------------------------------------

/// Parses a source file and extracts typed symbols and relationships.
/// Dispatches to the appropriate language-specific parser.
///
/// # Contract
/// - **pre:** `source` is UTF-8 (guaranteed by `&str`); `lang` is a supported
///   language.
/// - **post:** returns `Ok(ParseResult)` with the extracted symbols/refs and the
///   parse-error signals, OR a clean `Err` — never panics. Two `Err` cases:
///   `source` exceeds `MAX_PARSE_BYTES` (rejected before tree-sitter runs), or
///   the parse was cancelled by the per-file timeout / rejected by tree-sitter.
/// - **invariant (issue #148):** the work done is bounded independently of how
///   adversarial `source` is — by `MAX_PARSE_BYTES` in size (checked here) and
///   `PARSE_TIMEOUT_MICROS` in time (checked in `parse_with_deadline`).
pub fn parse_file(source: &str, file_path: &str, lang: Language) -> Result<ParseResult, String> {
    check_parse_size(source)?;
    match lang {
        // All migrated to the table-driven spec walkers (ADR-0055).
        // Go: phase 1 (#85). Python: phase 2 (#89). Java: phase 3 (#91).
        // Kotlin: phase 4 (#95). Swift: phase 5 (#102). C: phase 6 (#109).
        // C++: phase 7 (#125). ObjC, TypeScript, and Rust: phase 8 (#60).
        Language::Rust => spec::parse_with_spec(&spec::RUST_SPEC, source, file_path),
        Language::TypeScript => spec::parse_with_spec(&spec::TS_SPEC, source, file_path),
        Language::ObjC => spec::parse_with_spec(&spec::OBJC_SPEC, source, file_path),
        Language::Go => spec::parse_with_spec(&spec::GO_SPEC, source, file_path),
        Language::Python => spec::parse_with_spec(&spec::PYTHON_SPEC, source, file_path),
        Language::Java => spec::parse_with_spec(&spec::JAVA_SPEC, source, file_path),
        Language::Kotlin => spec::parse_with_spec(&spec::KOTLIN_SPEC, source, file_path),
        Language::Swift => spec::parse_with_spec(&spec::SWIFT_SPEC, source, file_path),
        Language::C => spec::parse_with_spec(&spec::C_SPEC, source, file_path),
        Language::Cpp => spec::parse_with_spec(&spec::CPP_SPEC, source, file_path),
        // Shallow path (ADR-0056): a node-kind row only. Emits definitions,
        // calls and the Defines/HasMethod structure, with no visibility and no
        // inheritance — see `spec::shallow` for what that deliberately omits.
        Language::Ruby => spec::parse_shallow(&spec::RUBY_SPEC, source, file_path),
        Language::Cobol => Ok(cobol::parse(source, file_path).parsed),
        // Its own walker over several readings of the file (ADR-0069).
        Language::CSharp => spec::parse_csharp(source, file_path),
    }
}

/// The indexer's parse: the symbols, and what else it needs of the same tree.
pub(crate) fn parse_file_for_index(
    source: &str,
    file_path: &str,
    lang: Language,
) -> Result<IndexedParse, String> {
    check_parse_size(source)?;
    match (lang, spec::lang_spec(lang)) {
        (Language::Cobol, _) => Ok(cobol::parse(source, file_path)),
        // Its own walker, as in `parse_file`.
        (Language::CSharp, _) => Ok(IndexedParse {
            parsed: spec::parse_csharp(source, file_path)?,
            ts_module_imports: None,
            value_reads: Default::default(),
            java_unit: None,
        }),
        (_, Some(spec)) => spec::parse_for_index(spec, source, file_path),
        (_, None) => spec::parse_shallow_for_index(&spec::RUBY_SPEC, source, file_path),
    }
}

fn check_parse_size(source: &str) -> Result<(), String> {
    // Reject oversized input before allocating a tree (issue #148), with the
    // same diagnostic from both parser entry points.
    if source.len() as u64 > MAX_PARSE_BYTES {
        return Err(format!(
            "oversized: {} bytes > MAX_PARSE_BYTES {}",
            source.len(),
            MAX_PARSE_BYTES
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Shared helpers used by all language parsers
// ---------------------------------------------------------------------------

/// Extracts the full text of a node from source.
pub(crate) fn node_text(source: &str, node: Node) -> String {
    source[node.byte_range()].to_string()
}

/// Extracts text from a named field of a node. Returns empty string if absent.
pub(crate) fn node_field_text(source: &str, node: Node, field: &str) -> String {
    node.child_by_field_name(field)
        .map(|n| node_text(source, n))
        .unwrap_or_default()
}

/// Builds a qualified name with `::` separator (normalized form).
pub(crate) fn qual(scope: &str, name: &str) -> String {
    format!("{scope}::{name}")
}

/// Counts tree-sitter ERROR and MISSING nodes anywhere in the tree.
///
/// tree-sitter never throws on malformed input — it recovers into ERROR
/// (unparseable span) and MISSING (inserted-to-recover) nodes and returns a
/// tree anyway. A clean `Ok(ParseResult)` with zero symbols can therefore mean
/// either "empty file" or "the parser is keyed to the wrong grammar and every
/// construct became an ERROR node". This count is the quality signal that
/// distinguishes the two. source: stages/stage-3.md §10.5.
pub(crate) fn count_parse_errors(root: Node) -> u32 {
    let mut errors: u32 = 0;
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.is_error() || node.is_missing() {
            errors += 1;
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            stack.push(child);
        }
    }
    errors
}

/// Collects the 1-based inclusive line spans of ERROR/MISSING nodes, merging
/// adjacent/overlapping spans so a run of sibling error tokens on the same lines
/// becomes one range. The ranges are sorted by start line, and a file has fewer of
/// them than lines. Empty for a clean parse. This is the coverage-honesty detail (#57):
/// the graph may be missing constructs inside these lines.
pub(crate) fn collect_error_ranges(root: Node) -> Vec<(u32, u32)> {
    let mut spans: Vec<(u32, u32)> = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.is_error() || node.is_missing() {
            let start = node.start_position().row as u32 + 1;
            let end = node.end_position().row as u32 + 1;
            spans.push((start, end.max(start)));
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            stack.push(child);
        }
    }
    merged_ranges(spans)
}

/// The ranges of lines in order, the overlapping and adjacent ones (gap of 0 lines) merged.
fn merged_ranges(mut spans: Vec<(u32, u32)>) -> Vec<(u32, u32)> {
    spans.sort_unstable();
    let mut merged: Vec<(u32, u32)> = Vec::new();
    for (start, end) in spans {
        match merged.last_mut() {
            Some(last) if start <= last.1 + 1 => last.1 = last.1.max(end),
            _ => merged.push((start, end)),
        }
    }
    merged
}

/// Returns `true` as soon as any root-to-node path in the tree rooted at `root`
/// is deeper than `limit` levels (root itself is level 1). The traversal is an
/// explicit heap stack, not recursion, so this check cannot itself overflow on
/// the very trees it exists to reject. For a shallow tree it is a full O(nodes)
/// walk (the same cost as `count_parse_errors`); for a deep one it returns early
/// the moment a node past `limit` is reached. See `MAX_TREE_DEPTH` (issue #148)
/// for why the definition walkers must not be handed a tree deeper than this.
pub(crate) fn parse_tree_too_deep(root: Node, limit: usize) -> bool {
    let mut stack = vec![(root, 1usize)];
    while let Some((node, depth)) = stack.pop() {
        if depth > limit {
            return true;
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            stack.push((child, depth + 1));
        }
    }
    false
}

/// Parses `source`, cancelling once `deadline` passes, and returns the tree.
///
/// tree-sitter 0.25 deprecated `Parser::set_timeout_micros`; the supported
/// replacement is a progress callback supplied through `ParseOptions`.
///
/// **Cancel polarity.** tree-sitter 0.26 changed the callback's return type
/// from `bool` to `ControlFlow<()>`. The polarity is unchanged, and is
/// verified in the binding rather than assumed: its trampoline maps
/// `ControlFlow::Break(()) => true` and `ControlFlow::Continue(()) => false`
/// onto the C ABI, whose contract is "Parsing was cancelled due to the
/// progress callback returning true". So `Break` CANCELS and `Continue`
/// keeps parsing — which is why the deadline test returns `Break`.
///
/// Getting this backwards would silently disable every per-file parse timeout
/// (or cancel every parse), so `deadline` is a parameter: it makes the cancel
/// path testable with a deadline already in the past, instead of resting on a
/// 5-second wall-clock wait no test can afford.
///
/// `parse_with_options` takes an input-reader closure; for an in-memory `&str`
/// it hands tree-sitter the remaining byte slice from each requested offset.
/// Returns `Err` on timeout-cancel, source rejection, or a `None` tree.
/// source: tree-sitter 0.26 binding_rust/lib.rs:221,892-895 (the ControlFlow
/// trampoline) and api.h TSParseOptions / ts_parser_parse_with_options.
pub(crate) fn parse_with_deadline(
    parser: &mut Parser,
    source: &str,
    deadline: Instant,
) -> Result<Tree, String> {
    let mut past_deadline = |_state: &ParseState| {
        if Instant::now() >= deadline {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    let options = ParseOptions::new().progress_callback(&mut past_deadline);
    let bytes = source.as_bytes();
    parser
        .parse_with_options(
            &mut |offset, _pos| bytes.get(offset..).unwrap_or(&[]),
            None,
            Some(options),
        )
        .ok_or_else(|| {
            "parse_timeout_or_none: tree-sitter returned None \
             (parse cancelled, timeout exceeded, or source rejected)"
                .to_string()
        })
}

/// Parses `source` under the shared per-file timeout guard
/// (`PARSE_TIMEOUT_MICROS`). Thin wrapper over `parse_with_deadline`.
pub(crate) fn parse_with_timeout(parser: &mut Parser, source: &str) -> Result<Tree, String> {
    let deadline = Instant::now() + Duration::from_micros(PARSE_TIMEOUT_MICROS);
    parse_with_deadline(parser, source, deadline)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// A Go source large enough that tree-sitter consults the progress
    /// callback at least once while parsing it. The callback fires only
    /// periodically, so a few-line file completes before it is ever called —
    /// which would make both polarity tests below vacuously pass.
    fn progress_checked_source() -> String {
        let mut src = String::from("package main\n");
        for i in 0..20000 {
            src.push_str(&format!("func f{i}() int {{ return {i} }}\n"));
        }
        src
    }

    /// Pins the parse-cancel POLARITY of the progress callback.
    ///
    /// tree-sitter 0.26 changed the callback's return type from `bool` to
    /// `ControlFlow<()>`. Nothing exercised the cancel path before, so a
    /// reversed mapping would have compiled, passed every existing test, and
    /// silently either disabled the per-file parse timeout or cancelled every
    /// parse — the kind of defect this repo has already paid for once (a
    /// degraded path with no signal).
    ///
    /// A deadline already in the past forces the callback to fire on its first
    /// invocation, so the cancel path is reached deterministically instead of
    /// waiting out `PARSE_TIMEOUT_MICROS`.
    #[test]
    fn parse_cancels_when_the_deadline_has_already_passed() {
        let mut parser = Parser::new();
        parser
            .set_language(&tree_sitter_go::LANGUAGE.into())
            .expect("set go language");
        let past = Instant::now() - Duration::from_secs(1);
        let result = parse_with_deadline(&mut parser, &progress_checked_source(), past);
        assert!(
            result.is_err(),
            "a deadline in the past must CANCEL the parse; \
             Ok here means ControlFlow::Break no longer cancels"
        );
    }

    /// The positive control for the test above. Without it, a callback that
    /// cancelled unconditionally would also make that test pass — so this pins
    /// that `ControlFlow::Continue` really does keep parsing.
    #[test]
    fn parse_succeeds_when_the_deadline_is_in_the_future() {
        let mut parser = Parser::new();
        parser
            .set_language(&tree_sitter_go::LANGUAGE.into())
            .expect("set go language");
        let future = Instant::now() + Duration::from_secs(60);
        // Deliberately the SAME large source as the cancel test: a small file
        // never reaches a progress check, so it would pass even with the
        // polarity inverted. With this source, an inverted mapping returns
        // Break before the deadline and this parse would be cancelled.
        let tree = parse_with_deadline(&mut parser, &progress_checked_source(), future)
            .expect("a future deadline must NOT cancel the parse");
        assert_eq!(tree.root_node().kind(), "source_file");
    }

    #[test]
    fn test_language_from_extension() {
        assert_eq!(Language::from_extension("rs"), Some(Language::Rust));
        assert_eq!(Language::from_extension("py"), Some(Language::Python));
        assert_eq!(Language::from_extension("ts"), Some(Language::TypeScript));
        assert_eq!(Language::from_extension("tsx"), Some(Language::TypeScript));
        assert_eq!(Language::from_extension("java"), Some(Language::Java));
        assert_eq!(Language::from_extension("go"), Some(Language::Go));
        // JS family is parsed with the TypeScript grammar (JS ⊂ TS).
        assert_eq!(Language::from_extension("js"), Some(Language::TypeScript));
        assert_eq!(Language::from_extension("jsx"), Some(Language::TypeScript));
        assert_eq!(Language::from_extension("mjs"), Some(Language::TypeScript));
    }

    #[test]
    fn test_language_from_str() {
        assert_eq!(Language::from_str_opt("rust"), Some(Language::Rust));
        assert_eq!(Language::from_str_opt("python"), Some(Language::Python));
        assert_eq!(
            Language::from_str_opt("typescript"),
            Some(Language::TypeScript)
        );
        assert_eq!(Language::from_str_opt("java"), Some(Language::Java));
        assert_eq!(Language::from_str_opt("go"), Some(Language::Go));
        // "auto" is not a concrete language — detection happens by extension.
        assert_eq!(Language::from_str_opt("auto"), None);
    }

    #[test]
    fn test_qual() {
        assert_eq!(qual("src/main.rs", "foo"), "src/main.rs::foo");
    }
}
