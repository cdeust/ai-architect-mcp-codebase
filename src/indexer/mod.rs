// indexer — Walk + Parse + Persist pipeline for multi-language codebases.
//
// Wires graph_store (step 1) and parser module (step 2) into an indexer
// that processes a full directory of source files. Supports Rust, Python,
// and TypeScript. Zero dependency on the server.
//
// This module holds what a caller gives and gets: the options and the results.
// `full` indexes a whole codebase, `incremental` the files that changed.

use crate::parser::Language;
use std::path::PathBuf;

mod batch;
pub mod cargo_attribution;
mod cargo_features;
pub mod cargo_targets;
mod cfg_active;
pub mod coverage;
mod feature_gated;
mod file_scope;
mod full;
mod iac;
pub mod imported_manifest;
mod incremental;
mod java_fact_coverage;
mod light_link;
pub mod manifest;
mod pass_coverage;
mod path_identity;
mod persist;
pub(crate) mod python_import_coverage;
mod rust_mod_decls;
pub(crate) mod source_text;
mod target_context;
pub(crate) mod ts_import_coverage;
mod walk;

use coverage::CoverageReport;
pub use full::{index_codebase, index_codebase_with_language};
pub use incremental::{
    fill_after_bootstrap, full_manifest, index_incremental, index_incremental_bounded, FillMethod,
    FillResult, Refresh,
};
// Both full paths now take `full_manifest` before indexing and save it after
// (#478), so the bin no longer calls this; the integration tests (`tests/*.rs`),
// the bin's unit tests and the `incremental_speed` benchmark still use it.
#[allow(unused_imports)]
pub use incremental::write_full_manifest;
pub(crate) use path_identity::require_path_identity;
use walk::ParsePolicy;
pub use walk::{DependencyScope, ExcludeSet};

// ---------------------------------------------------------------------------
// Resource limits — source: security hardening (H1), ADR-0061.
// The size of the repository decides the work of an index: the number, the depth and the total size of its files
// have no limit here, since a file is read, parsed and released one at a time. The one bound is on a single file.
// ---------------------------------------------------------------------------

// Per-file byte cap before handing to tree-sitter. The canonical definition now
// lives at the parse boundary (`parser::MAX_PARSE_BYTES`, issue #148); it is
// re-exported so the indexer's read-path checks keep sharing one source of truth
// with the parser's own boundary check. Those checks remain as defense-in-depth:
// they map an oversized file to a `Skipped` coverage outcome (distinct from
// `parse_failed`) before the read.
pub use crate::parser::MAX_PARSE_BYTES;

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

/// Grouped indexing knobs threaded through every walk-configuring entry point
/// (full index, incremental index, artifact fill, manifest rebuild).
///
/// Bundled into one value so none of those functions needs a 5th/6th/7th
/// individual parameter for `exclude_dirs` (coding-standards §4.4's 4-param
/// cap) — `language_filter` and `dependency_scope` were already threaded as
/// two separate parameters everywhere a walk decision is made; adding a third
/// loose parameter for `exclude_dirs` would push several call sites further
/// over the cap they were already at. Replacing the pair with this struct
/// nets every touched signature a parameter, not costs it one.
#[derive(Debug, Clone, Default)]
pub struct IndexOptions {
    pub language_filter: Option<Language>,
    pub dependency_scope: DependencyScope,
    /// Issue #249 — user-specified directories to prune from the walk, in
    /// addition to the built-in build/dependency skip list. Wins over every
    /// `dependency_scope` tier.
    pub exclude_dirs: ExcludeSet,
    /// Issue #448 — persist the full-AST layer (one `AstNode` row per
    /// tree-sitter node plus the file's compressed source as `FileContent`).
    /// Off by default: on django (7,008 files) `AstNode` rows were 94.7 % of
    /// the graph's nodes, and no typed tool reads them (raw `query_graph` can).
    pub full_ast: bool,
}

impl IndexOptions {
    /// The per-file parse half of these options. The single place a
    /// `ParsePolicy` is built, so the full, incremental and artifact-fill
    /// paths cannot disagree on what a parse persists.
    pub(crate) fn parse_policy(&self) -> ParsePolicy {
        ParsePolicy {
            dependency_scope: self.dependency_scope,
            language_filter: self.language_filter,
            full_ast: self.full_ast,
        }
    }
}

impl IndexOptions {
    /// These options, and this build's version, as the manifest records them
    /// (issue #443): two values are
    /// equal exactly when a walk under either would select the same files and
    /// parse them the same way. The enums' `Debug` names are unit-variant
    /// identifiers, stable within a build; a rename across builds only makes
    /// the comparison fail, which costs a full rebuild, never a stale graph.
    pub fn scope(&self) -> manifest::IndexScope {
        manifest::IndexScope {
            indexer_version: Some(env!("CARGO_PKG_VERSION").to_string()),
            language: self.language_filter.map(|l| format!("{l:?}")),
            dependency_scope: format!("{:?}", self.dependency_scope),
            exclude_dirs: self.exclude_dirs.canonical_entries(),
            full_ast: self.full_ast,
        }
    }
}

pub struct IndexResult {
    pub graph_path: PathBuf,
    pub node_count: u64,
    pub edge_count: u64,
    pub files_indexed: u64,
    pub elapsed_ms: u64,
    /// Coverage-honesty report (issue #57): which files were parse-incomplete,
    /// skipped, or quarantined. The composition root persists it to the sidecar.
    pub coverage: CoverageReport,
    /// Digest of the Cargo facts this pass wrote, `None` when a write failed
    /// (`incremental::apply_cargo_facts`); `analyze_codebase` reuses a resolve
    /// only over the facts it ran against (issue #443).
    pub cargo_facts_digest: Option<String>,
}

/// Outcome of an incremental (changed-files-only) re-index (issue #62).
/// `changed`/`added`/`deleted`/`renamed`/`unchanged` partition the current file
/// tree by class; `files_reparsed` is the number of files whose symbols were
/// re-parsed (changed + added + renamed-new).
///
/// Deliberately carries NO whole-graph node/edge totals: counting every node
/// and edge is a full table scan (~0.3s on this machine, independent of the
/// change size) that would defeat the point of an incremental pass. The change
/// partition is the answer callers need; a caller that wants graph totals can
/// query them (or run with `full`). The one place totals are required — writing
/// the export sidecar — computes them lazily at the composition root.
pub struct IncrementalResult {
    pub graph_path: PathBuf,
    pub changed: u64,
    pub added: u64,
    pub deleted: u64,
    pub renamed: u64,
    pub unchanged: u64,
    pub files_reparsed: u64,
    pub elapsed_ms: u64,
    /// The coverage report this pass computed (#478 review), whether or not
    /// it reached the sidecar.
    pub coverage: CoverageReport,
    /// Why the sidecar write failed, when it did.
    pub coverage_write_error: Option<String>,
    /// Whether the saved manifest kept `prior`'s scope, so still vouches for
    /// the graph; `analyze_codebase` reuses a graph only then (review of #478).
    pub scope_kept: bool,
    /// Digest of the Cargo facts this pass wrote, `None` when a write failed
    /// (see `IndexResult::cargo_facts_digest`).
    pub cargo_facts_digest: Option<String>,
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod full_ast_tests;
#[cfg(test)]
mod oversized_tests;
#[cfg(test)]
mod tests;
