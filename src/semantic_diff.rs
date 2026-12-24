// semantic_diff — Stage 9: compare post-implementation graph against
// pre-implementation graph and flag regressions.
//
// Read-only with respect to both graphs. Never mutates the before- or
// after-graph. Callers supply absolute paths to two LadybugDB directories
// that were independently produced by indexer::index_codebase_with_language.
//
// Outputs a structured diff report:
//   - nodes_added / nodes_removed (by qualified_name within each label)
//   - edges_added / edges_removed (by (from, rel_kind, to) triple)
//   - dangling_references        (edges in `after` whose target vanished)
//   - new_unresolved_delta       (positive = resolution regressed)
//   - new_cycles                 (SCCs in `after` that weren't in `before`)
//
// The regression_score is a **heuristic** linear combination — the brief
// is explicit about this: "source comment: heuristic, not paper-backed."

mod cycles;

use crate::decisions::dangling_reference::{Edge, Reference};
use crate::decisions::{select, Selection};
use crate::graph_store::{GraphStore, REL_TABLES};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

// source: stage-9 brief — weights for regression_score components.
// "heuristic, not paper-backed." Each constant is named so tuning is a
// one-line edit rather than a scattered magic-number hunt.
pub const WEIGHT_DANGLING: f64 = 1.0;
pub const WEIGHT_NEW_CYCLE: f64 = 0.5;
pub const WEIGHT_UNRESOLVED_DELTA: f64 = 0.1;
pub const UNRESOLVED_DELTA_MAX: f64 = 5.0;
pub const REGRESSION_SCORE_CAP: f64 = 10.0;

// source: stage-9 brief — verdict thresholds on the capped score.
pub const VERDICT_CLEAN_MAX: f64 = 1.0;
pub const VERDICT_CONCERNING_MAX: f64 = 5.0;

// source: stage-9 brief — labels whose qualified_name identity defines
// "the same symbol" across two indexing runs. File/Directory/Import are
// content-addressed and noisy; we restrict diffing to semantic symbols.
pub(crate) const DIFFABLE_LABELS: &[&str] = &[
    "Function",
    "Method",
    "Struct",
    "Enum",
    "Trait",
    "Module",
    "Constant",
    "TypeAlias",
];

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

pub struct SemanticDiffArgs {
    pub before_graph_path: PathBuf,
    pub after_graph_path: PathBuf,
}

pub struct SemanticDiffOutcome {
    pub summary: DiffSummary,
    pub regression_score: f64,
    pub verdict: &'static str,
    pub report: Value,
    pub(crate) added_nodes: Vec<(String, String)>,
    /// Whether an edge of the graph after the change has lost its target.
    pub(crate) is_dangling: bool,
    /// The cycles through several nodes that the change brings.
    pub(crate) new_components: Selection<Vec<String>>,
}

#[derive(Clone, Copy, Default)]
pub struct DiffSummary {
    pub nodes_added: u64,
    pub nodes_removed: u64,
    pub edges_added: u64,
    pub edges_removed: u64,
    pub dangling_references: u64,
    pub new_unresolved_delta: i64,
    pub new_cycles: u64,
}

// ---------------------------------------------------------------------------
// Orchestration
// ---------------------------------------------------------------------------

/// Diffs two graphs and returns the full report.
/// Diffs two graphs by path (public library API; the MCP binary calls
/// `diff_stores` through `graph_cache::open_cached`).
#[allow(dead_code)]
pub fn diff(args: &SemanticDiffArgs, verified_at: String) -> Result<SemanticDiffOutcome, String> {
    check_paths_exist(args)?;
    let before = Snapshot::collect(&args.before_graph_path)?;
    let after = Snapshot::collect(&args.after_graph_path)?;
    diff_snapshots(args, &before, &after, verified_at)
}

/// Diffs two already-open read-only graph handles without opening new handles.
pub fn diff_stores(
    before_store: &GraphStore,
    after_store: &GraphStore,
    args: &SemanticDiffArgs,
    verified_at: String,
) -> Result<SemanticDiffOutcome, String> {
    let before = Snapshot::from_store(before_store)?;
    let after = Snapshot::from_store(after_store)?;
    diff_snapshots(args, &before, &after, verified_at)
}

fn diff_snapshots(
    args: &SemanticDiffArgs,
    before: &Snapshot,
    after: &Snapshot,
    verified_at: String,
) -> Result<SemanticDiffOutcome, String> {
    let node_diff = diff_nodes(&before.nodes, &after.nodes);
    let edge_diff = diff_edges(&before.edges, &after.edges);
    let dangling = compute_dangling(&after.nodes, &after.edges)?;
    let unresolved_delta = after.unresolved as i64 - before.unresolved as i64;
    let new_cycles = cycles::new_cycles(before, after)?;

    let summary = DiffSummary {
        nodes_added: node_diff.added.len() as u64,
        nodes_removed: node_diff.removed.len() as u64,
        edges_added: edge_diff.added.len() as u64,
        edges_removed: edge_diff.removed.len() as u64,
        dangling_references: dangling.rows.len() as u64,
        new_unresolved_delta: unresolved_delta,
        new_cycles: new_cycles.listed.len() as u64,
    };
    let score = regression_score(&summary);
    let verdict = verdict_for_summary(&summary, score);
    let report = build_report(&DiffReportInput {
        args,
        verified_at: &verified_at,
        summary: &summary,
        score,
        verdict,
        node_diff: &node_diff,
        edge_diff: &edge_diff,
        dangling: &dangling.rows,
        new_cycles: &new_cycles.listed,
    });
    Ok(SemanticDiffOutcome {
        summary,
        regression_score: score,
        verdict,
        report,
        added_nodes: node_diff.added,
        is_dangling: dangling.is_over_limit,
        new_components: new_cycles.components,
    })
}

#[allow(dead_code)]
fn check_paths_exist(args: &SemanticDiffArgs) -> Result<(), String> {
    if !args.before_graph_path.exists() {
        return Err(format!(
            "before_graph_path_missing: {}",
            args.before_graph_path.display()
        ));
    }
    if !args.after_graph_path.exists() {
        return Err(format!(
            "after_graph_path_missing: {}",
            args.after_graph_path.display()
        ));
    }
    Ok(())
}

/// Everything we need to know about one of the two graphs, loaded once.
struct Snapshot {
    nodes: NodeSet,
    edges: EdgeSet,
    unresolved: u64,
}

impl Snapshot {
    #[allow(dead_code)]
    fn collect(path: &Path) -> Result<Self, String> {
        if !path.exists() {
            return Err(format!("graph path does not exist: {}", path.display()));
        }
        let store = GraphStore::open_for_cache(path)?;
        Self::from_store(&store)
    }

    fn from_store(store: &GraphStore) -> Result<Self, String> {
        Ok(Snapshot {
            nodes: collect_nodes(store)?,
            edges: collect_edges(store)?,
            unresolved: count_unresolved(store)?,
        })
    }
}

// ---------------------------------------------------------------------------
// Node collection
// ---------------------------------------------------------------------------

type NodeSet = BTreeMap<String, BTreeSet<String>>; // label -> { qualified_name }

fn collect_nodes(store: &GraphStore) -> Result<NodeSet, String> {
    let mut out: NodeSet = BTreeMap::new();
    for label in DIFFABLE_LABELS {
        let cypher = format!("MATCH (n:{label}) RETURN n.qualified_name");
        let rows = store.held_rows(&cypher, Vec::new())?;
        let entry = out.entry((*label).into()).or_default();
        for row in &rows {
            if let Some(qn) = row.first() {
                if !qn.is_empty() {
                    entry.insert(qn.clone());
                }
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Edge collection — keyed by (from_qn, rel_kind, to_qn)
// ---------------------------------------------------------------------------

type EdgeTriple = (String, String, String);
type EdgeSet = HashSet<EdgeTriple>;

fn collect_edges(store: &GraphStore) -> Result<EdgeSet, String> {
    let mut out: EdgeSet = HashSet::new();
    for &(rel, from_label, to_label) in REL_TABLES {
        // Structural edges like `HasVariant_Enum_Variant` point to `Variant`
        // nodes, which are not compared, and never count as dangling.
        let kinds = Edge {
            compared_kinds: is_compared(from_label) && is_compared(to_label),
            ..Edge::default()
        };
        if !kinds.compared_kinds {
            continue;
        }
        let kind = rel_kind(rel);
        let cypher = format!(
            "MATCH (a:{from_label})-[:{rel}]->(b:{to_label}) \
             RETURN a.qualified_name, b.qualified_name"
        );
        let rows = store.held_rows(&cypher, Vec::new())?;
        for row in &rows {
            if row.len() < 2 {
                continue;
            }
            let from = &row[0];
            let to = &row[1];
            // Whether an edge is ignored doesn't depend on its target, which is
            // looked up once all nodes are known (`ignored_whatever_the_target`).
            let edge = Edge {
                source_named: !from.is_empty(),
                target_named: !to.is_empty(),
                ..kinds
            };
            if edge.decide()? == Reference::Ignored {
                continue;
            }
            out.insert((from.clone(), kind.to_string(), to.clone()));
        }
    }
    Ok(out)
}

/// Whether nodes of this label are followed from one graph to the next by name.
fn is_compared(label: &str) -> bool {
    DIFFABLE_LABELS.contains(&label)
        && crate::graph_store::label_declares_column(label, "qualified_name")
}

/// Collapses table-name (e.g. `Calls_Function_Method`) to the semantic kind.
fn rel_kind(rel: &str) -> &str {
    // Split on `_` and keep the first component. Table naming convention is
    // `{Kind}_{FromLabel}_{ToLabel}` (graph_store.rs comment §rel_table_ddl).
    rel.split('_').next().unwrap_or(rel)
}

// ---------------------------------------------------------------------------
// Node/edge diffing
// ---------------------------------------------------------------------------

struct NodeDiff {
    added: Vec<(String, String)>, // (label, qualified_name)
    removed: Vec<(String, String)>,
}

fn diff_nodes(before: &NodeSet, after: &NodeSet) -> NodeDiff {
    let mut added = Vec::new();
    let mut removed = Vec::new();
    let all_labels: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    for label in all_labels {
        let empty = BTreeSet::new();
        let b = before.get(label).unwrap_or(&empty);
        let a = after.get(label).unwrap_or(&empty);
        for qn in a.difference(b) {
            added.push((label.clone(), qn.clone()));
        }
        for qn in b.difference(a) {
            removed.push((label.clone(), qn.clone()));
        }
    }
    NodeDiff { added, removed }
}

struct EdgeDiff {
    added: Vec<EdgeTriple>,
    removed: Vec<EdgeTriple>,
}

fn diff_edges(before: &EdgeSet, after: &EdgeSet) -> EdgeDiff {
    let mut added: Vec<EdgeTriple> = after.difference(before).cloned().collect();
    let mut removed: Vec<EdgeTriple> = before.difference(after).cloned().collect();
    // Audit F03: canonicalize, so that the order of the report depends only on
    // graph identities.
    added.sort_unstable();
    removed.sort_unstable();
    EdgeDiff { added, removed }
}

// ---------------------------------------------------------------------------
// Dangling reference detection — edges in `after` whose target isn't a node
// ---------------------------------------------------------------------------

fn compute_dangling(
    after_nodes: &NodeSet,
    after_edges: &EdgeSet,
) -> Result<Selection<EdgeTriple>, String> {
    let names: HashSet<&str> = after_nodes.values().flatten().map(String::as_str).collect();
    let dangling = select(0, after_edges, |(_, _, target)| {
        let edge = Edge {
            compared_kinds: true,
            source_named: true,
            target_named: true,
            target_present: names.contains(target.as_str()),
        };
        Ok(edge.decide()? == Reference::Dangling)
    })?;
    let mut rows: Vec<EdgeTriple> = dangling.rows.into_iter().cloned().collect();
    rows.sort_unstable();
    Ok(Selection {
        rows,
        is_over_limit: dangling.is_over_limit,
    })
}

// ---------------------------------------------------------------------------
// Unresolved count — reads the Import node count as a resolution proxy
// ---------------------------------------------------------------------------

/// Resolution retains Import nodes and marks successful targets in
/// `is_resolved` (resolver/imports.rs). Count false or unattempted NULL flags;
/// neither successful imports nor failed queries are evidence of a gap.
/// Source: promise-audit F02, resolved-to-unresolved compiler-backed fixture.
///
/// A graph that does not say which imports are resolved is refused: next to one that does, each of its imports would
/// read as a resolution lost or won. So would the edges that a later resolver finds.
fn count_unresolved(store: &GraphStore) -> Result<u64, String> {
    if !store.records_resolved_imports()? {
        return Err(
            "a graph lacks the `is_resolved` column of its imports, so its resolution cannot be \
             compared: re-index it with a current server"
                .into(),
        );
    }
    store.count(
        "MATCH (i:Import) WHERE i.is_resolved = false OR i.is_resolved IS NULL RETURN count(i)",
    )
}

// ---------------------------------------------------------------------------
// Score + verdict
// ---------------------------------------------------------------------------

/// heuristic, not paper-backed — combines the four regression signals.
fn regression_score(s: &DiffSummary) -> f64 {
    let dangling = WEIGHT_DANGLING * s.dangling_references as f64;
    let cycles = WEIGHT_NEW_CYCLE * s.new_cycles as f64;
    let unresolved = WEIGHT_UNRESOLVED_DELTA * s.new_unresolved_delta.max(0) as f64;
    let unresolved = unresolved.min(UNRESOLVED_DELTA_MAX * WEIGHT_UNRESOLVED_DELTA * 10.0);
    (dangling + cycles + unresolved).min(REGRESSION_SCORE_CAP)
}

/// Audit F02: an observed new unresolved import establishes a verdict floor
/// even below the heuristic clean threshold. The score itself is unchanged.
fn verdict_for_summary(summary: &DiffSummary, score: f64) -> &'static str {
    if summary.new_unresolved_delta > 0 && score < VERDICT_CLEAN_MAX {
        "concerning"
    } else {
        classify_verdict(score)
    }
}

fn classify_verdict(score: f64) -> &'static str {
    if score < VERDICT_CLEAN_MAX {
        "clean"
    } else if score < VERDICT_CONCERNING_MAX {
        "concerning"
    } else {
        "regression"
    }
}

// ---------------------------------------------------------------------------
// Report builder
// ---------------------------------------------------------------------------

/// All inputs `build_report` needs to render the final JSON report - bundled
/// per coding-standards.md §4.4 (>4 params is a missing data type).
/// clippy::too_many_arguments.
#[derive(Clone, Copy)]
struct DiffReportInput<'a> {
    args: &'a SemanticDiffArgs,
    verified_at: &'a str,
    summary: &'a DiffSummary,
    score: f64,
    verdict: &'a str,
    node_diff: &'a NodeDiff,
    edge_diff: &'a EdgeDiff,
    dangling: &'a [EdgeTriple],
    new_cycles: &'a [String],
}

fn build_report(input: &DiffReportInput) -> Value {
    let DiffReportInput {
        args,
        verified_at,
        summary,
        score,
        verdict,
        node_diff,
        edge_diff,
        dangling,
        new_cycles,
    } = *input;
    json!({
        "verified_at": verified_at,
        "before_graph_path": args.before_graph_path.to_string_lossy(),
        "after_graph_path": args.after_graph_path.to_string_lossy(),
        "summary": {
            "nodes_added": summary.nodes_added,
            "nodes_removed": summary.nodes_removed,
            "edges_added": summary.edges_added,
            "edges_removed": summary.edges_removed,
            "dangling_references": summary.dangling_references,
            "new_unresolved_delta": summary.new_unresolved_delta,
            "new_cycles": summary.new_cycles,
        },
        "regression_score": score,
        "verdict": verdict,
        "details": {
            "nodes_added": labeled(&node_diff.added),
            "nodes_removed": labeled(&node_diff.removed),
            "edges_added": triples(&edge_diff.added),
            "edges_removed": triples(&edge_diff.removed),
            "dangling_references": triples(dangling),
            "new_cycles": new_cycles,
        }
    })
}

fn labeled(items: &[(String, String)]) -> Vec<Value> {
    items
        .iter()
        .map(|(l, q)| json!({"label": l, "qualified_name": q}))
        .collect()
}

fn triples(items: &[EdgeTriple]) -> Vec<Value> {
    items
        .iter()
        .map(|(f, k, t)| json!({"from": f, "kind": k, "to": t}))
        .collect()
}

/// Writes the report to disk. Optional — the MCP caller may request the
/// report inline via the receipt without a persisted file.
pub fn write_report(path: &Path, report: &Value) -> Result<(), String> {
    crate::atomic_file::write_json_atomic(path, report)?;
    Ok(())
}

#[cfg(test)]
mod tests;
