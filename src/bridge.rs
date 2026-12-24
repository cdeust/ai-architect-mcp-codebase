//! Cross-repo bridge — links separate per-repo property graphs at QUERY TIME.
//!
//! Topology: there is NO super-graph merge and NO re-index. Each repository
//! keeps its own graph file; the bridge consults a caller-supplied set of
//! *sibling* graph paths on demand to resolve references that dangle outside
//! the queried graph. A reference dangles in repo A precisely when repo A has
//! no local definition for it — the very condition `resolver.rs` already marks
//! external (`is_external_import` / no-target-found). Those become the bridge's
//! resolution candidates against the siblings.
//!
//! Two directions:
//!   - FORWARD  (`resolve_definition`): a symbol unresolved in the queried
//!     graph may be DEFINED in a sibling — used by `get_symbol`'s miss path.
//!   - REVERSE  (`foreign_callers`): a symbol defined in the queried graph may
//!     be CALLED from a sibling — used by `get_impact` so blast radius
//!     distinguishes local callers from foreign (cross-repo) callers.
//!
//! Every consultation is deterministic and cursor-stable: siblings are visited
//! in sorted path order and each result list carries a tie-free total order, so
//! a fixed (graph set, query) pair yields byte-identical output across calls.
//!
//! source: cross-repo bridge spec — engineer memory 4197914 (decided 2026-06-13).

use crate::graph_store::{self, GraphStore};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// Symbol-definition labels a cross-repo reference can resolve to. Mirrors the
/// definition labels `resolver::build_symbol_index` indexes (minus Module/File,
/// which are not call/use targets). source: resolver.rs build_symbol_index.
const DEF_LABELS: &[&str] = &[
    "Function",
    "Method",
    "Struct",
    "Enum",
    "Trait",
    "Constant",
    "TypeAlias",
];

// ---------------------------------------------------------------------------
// Sibling registry
// ---------------------------------------------------------------------------

/// A deduplicated, sorted set of sibling graph paths to consult.
///
/// Parsed from the optional `sibling_graphs` MCP argument. Missing paths are
/// named in `Bridged::skipped` rather than failing the whole query — a sibling
/// service may legitimately be absent in some deployments, and a cross-repo
/// query must degrade to the local answer instead of erroring out. The queried
/// graph itself is never included (it would double-count local edges as
/// foreign).
pub struct SiblingGraphs {
    paths: Vec<PathBuf>,
    /// Sibling paths that were requested but do not exist on disk.
    absent: Vec<String>,
}

/// What the siblings answered.
pub struct Bridged<T> {
    pub found: Vec<T>,
    /// The siblings that did not answer, sorted: absent, held by another request, or whose read failed. Nothing
    /// is known of what they hold.
    pub skipped: Vec<String>,
}

impl SiblingGraphs {
    /// Parses the optional `sibling_graphs` argument (an array of graph-dir
    /// path strings). When the argument is absent or empty the set is empty and
    /// the bridge is a no-op — every tool then behaves exactly as before
    /// (backward compatible).
    pub fn from_arg(arguments: &Value, self_graph: &Path) -> Self {
        let mut paths = Vec::new();
        let mut absent = Vec::new();
        if let Some(arr) = arguments.get("sibling_graphs").and_then(|v| v.as_array()) {
            for v in arr {
                let Some(s) = v.as_str() else { continue };
                let p = PathBuf::from(s);
                if same_path(&p, self_graph) {
                    continue; // never bridge a repo to itself
                }
                if p.exists() {
                    paths.push(p);
                } else {
                    absent.push(s.to_string());
                }
            }
        }
        // Deterministic consultation order + idempotent de-duplication.
        paths.sort();
        paths.dedup();
        absent.sort();
        absent.dedup();
        Self { paths, absent }
    }

    /// True when the question names no other graph, present or not.
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty() && self.absent.is_empty()
    }

    pub fn paths(&self) -> &[PathBuf] {
        &self.paths
    }

    /// What `read` finds in each sibling. One that refuses to open (`graph_handle_in_use`, `graph_cache_busy`,
    /// issue #352) or whose read fails is skipped whole, and named with its error on stderr, the way the server
    /// logs elsewhere.
    fn ask<T>(&self, read: impl Fn(&GraphStore, &Path) -> Result<Vec<T>, String>) -> Bridged<T> {
        let mut found = Vec::new();
        let mut skipped = self.absent.clone();
        for path in &self.paths {
            match GraphStore::open_or_create(path).and_then(|store| read(&store, path)) {
                Ok(rows) => found.extend(rows),
                Err(error) => {
                    let repo = path.display().to_string();
                    eprintln!("[ap] bridge: skipped sibling graph {repo}: {error}");
                    skipped.push(repo);
                }
            }
        }
        skipped.sort();
        Bridged { found, skipped }
    }
}

// ---------------------------------------------------------------------------
// Result types
// ---------------------------------------------------------------------------

/// A definition found in a sibling repo (forward resolution result). Carries
/// the owning `repo` (the sibling graph path) so the caller can re-query that
/// graph directly via get_symbol/get_context with `graph_path = repo`.
pub struct ForeignSymbol {
    pub repo: String,
    pub label: String,
    pub qualified_name: String,
    pub id: String,
}

impl ForeignSymbol {
    pub fn to_json(&self) -> Value {
        json!({
            "repo": self.repo,
            "label": self.label,
            "qualified_name": self.qualified_name,
            "id": self.id,
        })
    }
}

/// A call site in a sibling repo that references the queried symbol by name
/// (reverse resolution result). `repo` is the sibling graph path; `caller_qn`
/// is a re-queryable handle into that graph.
pub struct ForeignCaller {
    pub repo: String,
    pub caller_qn: String,
    pub callee_name: String,
    pub callsite_id: String,
}

impl ForeignCaller {
    pub fn to_json(&self) -> Value {
        json!({
            "repo": self.repo,
            "caller_qn": self.caller_qn,
            "callee_name": self.callee_name,
            "callsite_id": self.callsite_id,
            // Cross-repo edges are matched by symbol name without a shared
            // linker, so they are heuristic by construction.
            "source": "cross-repo",
            "confidence": "0.50",
        })
    }
}

/// A search hit from a sibling repo (federated search result), tagged with its
/// owning `repo` so the caller knows which graph to traverse next.
pub struct ForeignHit {
    pub repo: String,
    pub qualified_name: String,
    pub name: String,
    pub label: String,
    pub file_path: String,
    pub score: f64,
}

impl ForeignHit {
    pub fn to_json(&self) -> Value {
        json!({
            "repo": self.repo,
            "qualified_name": self.qualified_name,
            "name": self.name,
            "kind": self.label,
            "file_path": self.file_path,
            "score": format!("{:.4}", self.score),
        })
    }
}

// ---------------------------------------------------------------------------
// Forward resolution — an unresolved local ref defined in a sibling
// ---------------------------------------------------------------------------

/// Finds definitions of `input` (a qualified name or bare symbol name) across
/// the sibling graphs. Prefers an exact/stripped qualified-name match (the same
/// forgiving lookup `get_symbol` uses); falls back to a bare-name match so a
/// caller that only knows the callee's short name still resolves.
///
/// Result order is total and tie-free: (repo, qualified_name, id).
pub fn resolve_definition(siblings: &SiblingGraphs, input: &str) -> Bridged<ForeignSymbol> {
    let mut answer = resolve_definitions(siblings, &[input.to_string()]);
    Bridged {
        found: answer.found.remove(0),
        skipped: answer.skipped,
    }
}

/// [`resolve_definition`] of each input, in order. Each sibling is opened once and read a fixed number of times,
/// whatever the number of inputs.
fn resolve_definitions(siblings: &SiblingGraphs, inputs: &[String]) -> Bridged<Vec<ForeignSymbol>> {
    let answer = siblings.ask(|store, path| defined_in(store, path, inputs));
    let mut found: Vec<Vec<ForeignSymbol>> = inputs.iter().map(|_| Vec::new()).collect();
    for (input, symbol) in answer.found {
        found[input].push(symbol);
    }
    for symbols in &mut found {
        let order = |s: &ForeignSymbol| (s.repo.clone(), s.qualified_name.clone(), s.id.clone());
        symbols.sort_by_cached_key(order);
        symbols.dedup_by(|a, b| a.repo == b.repo && a.id == b.id);
    }
    Bridged {
        found,
        skipped: answer.skipped,
    }
}

/// What one sibling defines, each with the place in `inputs` of the name it answers.
fn defined_in(
    store: &GraphStore,
    path: &Path,
    inputs: &[String],
) -> Result<Vec<(usize, ForeignSymbol)>, String> {
    let repo = path.display().to_string();
    let names = crate::search::resolve_qualified_names(store, inputs)?;
    let keys = inputs.iter().zip(names).map(|(input, name)| match name {
        Ok(qualified_name) => ("qualified_name", qualified_name),
        Err(_) => ("name", last_segment(input).to_string()),
    });
    let keys: Vec<(&str, String)> = keys.collect();
    let mut out = Vec::new();
    for field in ["qualified_name", "name"] {
        let defined = defs_by(store, field, &keys)?;
        let asked = keys.iter().enumerate().filter(|(_, (by, _))| *by == field);
        for (input, (_, value)) in asked {
            for def in defined.get(value).into_iter().flatten() {
                let symbol = ForeignSymbol {
                    repo: repo.clone(),
                    label: def.label.to_string(),
                    qualified_name: def.qualified_name.clone(),
                    id: def.id.clone(),
                };
                out.push((input, symbol));
            }
        }
    }
    Ok(out)
}

struct Definition {
    label: &'static str,
    qualified_name: String,
    id: String,
}

/// The `DEF_LABELS` nodes of `store` that one of `keys` names by `field`, by the value of that field.
fn defs_by(
    store: &GraphStore,
    field: &str,
    keys: &[(&str, String)],
) -> Result<HashMap<String, Vec<Definition>>, String> {
    let values = keys.iter().filter(|(known, _)| *known == field);
    let values: Vec<String> = values.map(|(_, value)| value.clone()).collect();
    let mut defs: HashMap<String, Vec<Definition>> = HashMap::new();
    if values.is_empty() {
        return Ok(defs);
    }
    for label in DEF_LABELS {
        let query = format!(
            "MATCH (n:{label}) WHERE n.{field} IN $values RETURN n.{field}, n.id, n.qualified_name"
        );
        let values = vec![("values", graph_store::strings(&values))];
        for row in store.held_rows(&query, values)? {
            if let Ok([value, id, qualified_name]) = <[String; 3]>::try_from(row) {
                defs.entry(value).or_default().push(Definition {
                    label,
                    qualified_name,
                    id,
                });
            }
        }
    }
    Ok(defs)
}

// ---------------------------------------------------------------------------
// Reverse resolution — sibling call sites that reference the queried symbol
// ---------------------------------------------------------------------------

/// Finds call sites in sibling graphs that reference `target_name` AND that do
/// not resolve locally in that sibling — i.e. genuine cross-repo callers of the
/// queried symbol.
///
/// Homonym safety: if a sibling DEFINES a symbol of the same short name, its
/// calls bind locally there and are NOT cross-repo edges to the queried symbol,
/// so the sibling is skipped entirely. This is what makes the bridge precise
/// rather than a fuzzy name-broadcast.
///
/// Result order is total and tie-free: (repo, caller_qn, callsite_id).
pub fn foreign_callers(siblings: &SiblingGraphs, target_name: &str) -> Bridged<ForeignCaller> {
    let short = last_segment(target_name);
    let mut answer = siblings.ask(|store, path| {
        if short.is_empty() || defines_name(store, short)? {
            return Ok(Vec::new());
        }
        external_callsites(store, &path.display().to_string(), short)
    });
    let out = &mut answer.found;
    out.sort_by(|a, b| {
        a.repo
            .cmp(&b.repo)
            .then_with(|| a.caller_qn.cmp(&b.caller_qn))
            .then_with(|| a.callsite_id.cmp(&b.callsite_id))
    });
    out.dedup_by(|a, b| a.repo == b.repo && a.callsite_id == b.callsite_id);
    answer
}

/// True if `store` defines any symbol whose short name is `short`.
fn defines_name(store: &GraphStore, short: &str) -> Result<bool, String> {
    let lit = graph_store::cypher_str(short);
    for label in DEF_LABELS {
        let cypher = format!("MATCH (n:{label}) WHERE n.name = {lit} RETURN n.id LIMIT 1");
        if !store.held_rows(&cypher, Vec::new())?.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The call sites of `store` whose callee short name equals `short`. The
/// full CallSite scan mirrors `resolver::resolve_calls` (CallSite carries no
/// name index); the set is bounded by the sibling's call-site count.
fn external_callsites(
    store: &GraphStore,
    repo: &str,
    short: &str,
) -> Result<Vec<ForeignCaller>, String> {
    let sites = "MATCH (cs:CallSite) RETURN cs.id, cs.callee_name";
    let rows = store.held_rows(sites, Vec::new())?.into_iter();
    let called = rows.filter(|row| row.len() >= 2 && last_segment(&row[1]) == short);
    Ok(called
        .map(|row| ForeignCaller {
            repo: repo.to_string(),
            caller_qn: crate::resolver::extract_caller_from_callsite_id(&row[0]),
            callee_name: row[1].clone(),
            callsite_id: row[0].clone(),
        })
        .collect())
}

// ---------------------------------------------------------------------------
// resolve_graph annotation — how many dangling refs a sibling can resolve
// ---------------------------------------------------------------------------

/// The given unresolved reference targets that a sibling can define, each once
/// and in sorted order, with its first definition.
pub fn cross_repo_resolvable(siblings: &SiblingGraphs, targets: &[String]) -> Bridged<Value> {
    let unique: BTreeSet<&String> = targets.iter().collect();
    let unique: Vec<String> = unique.into_iter().cloned().collect();
    let definitions = resolve_definitions(siblings, &unique);
    let resolvable = unique
        .iter()
        .zip(&definitions.found)
        .filter_map(|(target, defs)| {
            let first = defs.first()?;
            Some(json!({
                "target_text": target,
                "repo": first.repo,
                "qualified_name": first.qualified_name,
                "label": first.label,
            }))
        });
    Bridged {
        found: resolvable.collect(),
        skipped: definitions.skipped,
    }
}

// ---------------------------------------------------------------------------
// Federated search — run the query across siblings, tag hits with their repo
// ---------------------------------------------------------------------------

/// Runs `query` against every sibling graph and returns the merged, repo-tagged
/// hits. Each sibling is searched with the same options as the local search;
/// per-sibling result count is bounded by `limit`. The merged list carries a
/// total order — (repo, score desc, qualified_name) — so it is cursor-stable.
pub fn federated_search(
    siblings: &SiblingGraphs,
    query: &str,
    limit: usize,
) -> Bridged<ForeignHit> {
    let options = crate::search::SearchOptions {
        limit,
        label_filter: None,
        min_score: 0.01,
    };
    let mut answer = siblings.ask(|store, path| {
        let index_dir = path
            .parent()
            .map(|p| p.join("search_index"))
            .filter(|p| p.exists());
        let results = crate::search::search_graph(store, query, &options, index_dir.as_deref())?;
        let hits = results.into_iter().map(|r| ForeignHit {
            repo: path.display().to_string(),
            qualified_name: r.qualified_name,
            name: r.name,
            label: r.label,
            file_path: r.file_path,
            score: r.score,
        });
        Ok(hits.collect())
    });
    answer.found.sort_by(|a, b| {
        a.repo
            .cmp(&b.repo)
            .then_with(|| {
                b.score
                    .partial_cmp(&a.score)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| a.qualified_name.cmp(&b.qualified_name))
    });
    answer
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// The trailing identifier of a possibly-qualified name: the segment after the
/// last `::`, then after the last `.`. So `mod.rs::Type::method` → `method`,
/// `self.bar` → `bar`, `foo` → `foo`. Mirrors how `resolver::resolve_calls`
/// treats callee names (`callee.contains("::")`).
pub fn last_segment(s: &str) -> &str {
    let after_colon = s.rsplit("::").next().unwrap_or(s);
    after_colon.rsplit('.').next().unwrap_or(after_colon)
}

/// True when two paths denote the same graph directory. Canonicalizes when
/// possible (resolves `.`/`..`/symlinks); falls back to a literal compare when
/// either path cannot be canonicalized (e.g. does not yet exist).
fn same_path(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

#[cfg(test)]
#[path = "bridge_sibling_tests.rs"]
mod sibling_tests;
#[cfg(test)]
#[path = "bridge_tests.rs"]
mod tests;
