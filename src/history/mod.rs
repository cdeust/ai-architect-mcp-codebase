// history — temporal layer: git commits + a per-entity version spine.
//
// Walks `git log` for commit metadata and ancestry, then for each commit maps
// its diff to the entities (File + symbols) that changed and records a
// `Version` node per (entity, commit), chained by `PreviousVersion`. The
// structural graph stays the HEAD snapshot; this layer hangs off it so every
// entity is traversable across time in both directions:
//
//   entity  <-VersionOf-  Version  -ChangedIn->  Commit  -PreviousVersion->  Commit
//
// and the reverse (a commit's changed entities; a version's successor).
//
// Source: second-brain history requirement — full symbol-level versioning.
// Symbol attribution maps a commit's changed lines onto the CURRENT graph's
// symbol ranges (exact for files, which are stable path keys; best-effort for
// symbols on older commits, where line numbers have drifted). This is stated
// so a consumer reads symbol-level history as "commits that touched the lines
// this symbol now occupies," not a perfect per-revision AST.

mod git_log;
mod persist;

use crate::decisions::git_history::{Extent, Kind, Range};
use crate::decisions::Answer;
use crate::git_diff::{parse_unified_diff, FileHunk};
use crate::graph_store::GraphStore;
use git_log::CommitMeta;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

/// Symbol labels with line ranges that we attribute commits to. Mirrors the
/// VersionOf_Version_<Label> tables declared in graph_store::REL_TABLES.
const SYMBOL_LABELS_WITH_LINES: &[&str] = &["Function", "Struct", "Enum", "Trait"];

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

/// What one call added. The edge counts are of this call; a chain of versions that an earlier call began is drawn
/// again and counted whole.
#[derive(Debug, Default)]
pub struct HistoryResult {
    pub commits: u64,
    pub versions: u64,
    pub commit_edges: u64,
    pub version_edges: u64,
    /// Commits of HEAD, those of earlier calls included.
    pub total_commits: u64,
    /// Commits of HEAD that are not in the graph yet: the next call takes them.
    pub remaining_commits: u64,
}

// ---------------------------------------------------------------------------
// Internal types
// ---------------------------------------------------------------------------

/// An entity (File or symbol) that a commit changed, identified by the
/// graph node's `id` so a VersionOf edge can match it directly.
struct ChangedEntity {
    entity_id: String,
    qualified_name: String,
    label: &'static str,
    change_type: &'static str,
    lines_changed: u64,
}

struct SymRange {
    id: String,
    qn: String,
    label: &'static str,
    start: u64,
    end: u64,
}

struct VersionRow {
    entity: ChangedEntity,
    commit_sha: String,
    committed_at: i64,
}

impl VersionRow {
    fn id(&self) -> String {
        format!("{}@{}", self.entity.entity_id, self.commit_sha)
    }
}

/// What a commit's paths and lines are matched against.
struct Snapshot {
    /// The indexed directory in the repository, `""` at its root.
    prefix: String,
    files: HashSet<String>,
    symbols: HashMap<String, Vec<SymRange>>,
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

/// Adds the git history of HEAD to the graph at `store`, which must already be indexed: it is the snapshot the
/// version spine attaches to.
///
/// A commit that the graph holds is left as it is, so a call continues where the last one stopped. `max_commits` is
/// the size of the caller's batch, newest first; without it the call takes every commit. A batch is written in one
/// transaction: an interrupted call leaves the graph as it was.
pub fn index_history(
    store: &GraphStore,
    codebase_path: &Path,
    max_commits: Option<usize>,
) -> Result<HistoryResult, String> {
    let commits = git_log::read_commits(codebase_path)?;
    let held = persist::held_commits(store)?;
    let new: Vec<&CommitMeta> = commits.iter().filter(|c| !held.contains(&c.sha)).collect();
    let batch = &new[..max_commits.unwrap_or(new.len()).min(new.len())];
    let mut result = HistoryResult {
        total_commits: commits.len() as u64,
        remaining_commits: (new.len() - batch.len()) as u64,
        ..HistoryResult::default()
    };
    if batch.is_empty() {
        return Ok(result);
    }
    let versions = collect_versions(store, codebase_path, batch)?;
    in_one_transaction(store, || {
        persist::write_batch(store, &commits, batch, &versions, &mut result)
    })?;
    Ok(result)
}

/// Keeps all that `work` writes, or nothing of it. The error is that of `work`: the engine ends the transaction itself
/// on some of them, and then refuses the `ROLLBACK`, which says nothing of what went wrong.
fn in_one_transaction(
    store: &GraphStore,
    work: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    store.execute_query("BEGIN TRANSACTION")?;
    match work() {
        Ok(()) => store.execute_query("COMMIT").map(|_| ()),
        Err(error) => match store.execute_query("ROLLBACK") {
            Ok(_) => Err(error),
            Err(undone) => Err(format!("{error} (then, on the rollback: {undone})")),
        },
    }
}

// ---------------------------------------------------------------------------
// Per-commit entity mapping
// ---------------------------------------------------------------------------

/// One row for each (entity, commit) of `batch`, in its order.
fn collect_versions(
    store: &GraphStore,
    codebase: &Path,
    batch: &[&CommitMeta],
) -> Result<Vec<VersionRow>, String> {
    let snapshot = Snapshot {
        prefix: git_log::repo_root_prefix(codebase)?,
        files: persist::held_files(store)?,
        symbols: symbol_ranges(store)?,
    };
    // Merge commits produce combined diffs the line parser does not model;
    // the commit + its lineage are still recorded, just not entity changes.
    let patched = batch.iter().filter(|c| c.parents.len() < 2);
    let dates: HashMap<&str, i64> = patched
        .clone()
        .map(|c| (c.sha.as_str(), c.committed_at))
        .collect();
    let mut versions = Vec::new();
    git_log::read_patches(
        codebase,
        patched.map(|c| c.sha.clone()).collect(),
        |sha, patch| {
            let committed_at = dates.get(sha).copied();
            let committed_at =
                committed_at.ok_or_else(|| format!("git answered for {sha}, not asked"))?;
            versions.extend(
                changed_entities(&snapshot, patch)?
                    .into_iter()
                    .map(|entity| VersionRow {
                        entity,
                        commit_sha: sha.to_string(),
                        committed_at,
                    }),
            );
            Ok(())
        },
    )?;
    Ok(versions)
}

/// The parts of a patch by the file they change. git writes a file that changes type (a link that becomes a file) as
/// two parts, the deletion and then the creation of one path; the file was there before and after, so it is modified.
fn by_file(patch: &str) -> Result<BTreeMap<String, FileHunk>, String> {
    let mut files: BTreeMap<String, FileHunk> = BTreeMap::new();
    for part in parse_unified_diff(patch)? {
        match files.entry(part.file_path.clone()) {
            Entry::Vacant(first) => {
                first.insert(part);
            }
            Entry::Occupied(mut before) => {
                let file = before.get_mut();
                file.is_new &= part.is_new;
                file.is_deleted &= part.is_deleted;
                file.changed_lines.extend(part.changed_lines);
            }
        }
    }
    Ok(files)
}

fn changed_entities(snapshot: &Snapshot, patch: &str) -> Result<Vec<ChangedEntity>, String> {
    let mut entities = Vec::new();
    for (path, file) in by_file(patch)? {
        // Only attribute changes to entities that exist in the graph, so
        // Version nodes never dangle without a VersionOf target.
        let file_id = strip_prefix(&path, &snapshot.prefix);
        let Some(file_id) = file_id.filter(|id| snapshot.files.contains(*id)) else {
            continue;
        };
        let kind = file.kind()?;
        let mut lines = file.changed_lines;
        lines.sort_unstable();
        entities.push(ChangedEntity {
            entity_id: file_id.to_string(),
            qualified_name: file_id.to_string(),
            label: "File",
            change_type: kind.name(),
            lines_changed: lines.len() as u64,
        });
        let ranges = snapshot.symbols.get(file_id).map_or(&[][..], Vec::as_slice);
        entities.extend(overlapping(ranges, &lines, kind)?);
    }
    Ok(entities)
}

/// The File node id of a path that git wrote from the root of the repository; None outside the indexed subtree.
fn strip_prefix<'a>(git_path: &'a str, prefix: &str) -> Option<&'a str> {
    if prefix.is_empty() {
        return Some(git_path);
    }
    git_path.strip_prefix(prefix)?.strip_prefix('/')
}

/// The symbols that the commit changed, each with how many of its lines. `changed` is sorted.
fn overlapping(
    ranges: &[SymRange],
    changed: &[u64],
    kind: Kind,
) -> Result<Vec<ChangedEntity>, String> {
    let mut entities = Vec::new();
    for range in ranges {
        let before = changed.partition_point(|&line| line < range.start);
        let within = changed[before..].partition_point(|&line| line <= range.end) as u64;
        let symbol = Range {
            of_a_modified_file: kind == Kind::Modified,
            has_a_changed_line: within > 0,
        };
        let lines_changed = match symbol.decide()? {
            Extent::Untouched => continue,
            Extent::Lines => within,
            Extent::Whole => range.end.saturating_sub(range.start) + 1,
        };
        entities.push(ChangedEntity {
            entity_id: range.id.clone(),
            qualified_name: range.qn.clone(),
            label: range.label,
            change_type: kind.name(),
            lines_changed,
        });
    }
    Ok(entities)
}

/// Every symbol with a line range, by the file that defines it. Functions/Structs/Enums/Traits are File-defined
/// directly; Methods are reached through their container (Struct/Enum/Trait).
fn symbol_ranges(store: &GraphStore) -> Result<HashMap<String, Vec<SymRange>>, String> {
    let mut out = HashMap::new();
    let columns = "n.id, n.qualified_name, n.start_line, n.end_line";
    for label in SYMBOL_LABELS_WITH_LINES {
        let query =
            format!("MATCH (f:File)-[:Defines_File_{label}]->(n:{label}) RETURN f.path, {columns}");
        push_ranges(store, &query, label, &mut out)?;
    }
    for container in ["Struct", "Enum", "Trait"] {
        let query = format!(
            "MATCH (f:File)-[:Defines_File_{container}]->(c)\
             -[:HasMethod_{container}_Method]->(n:Method) RETURN DISTINCT f.path, {columns}"
        );
        push_ranges(store, &query, "Method", &mut out)?;
    }
    for ranges in out.values_mut() {
        let mut seen = HashSet::new();
        ranges.retain(|range: &SymRange| seen.insert(range.id.clone()));
    }
    Ok(out)
}

fn push_ranges(
    store: &GraphStore,
    query: &str,
    label: &'static str,
    out: &mut HashMap<String, Vec<SymRange>>,
) -> Result<(), String> {
    for row in store.held_rows(query, Vec::new())? {
        let [file, id, qn, start, end] = row.as_slice() else {
            continue;
        };
        out.entry(file.clone()).or_default().push(SymRange {
            id: id.clone(),
            qn: qn.clone(),
            label,
            start: start.parse().unwrap_or(0),
            end: end.parse().unwrap_or(0),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_read_from_the_indexed_directory() {
        assert_eq!(strip_prefix("src/main.rs", ""), Some("src/main.rs"));
        assert_eq!(strip_prefix("sub/src/a.rs", "sub"), Some("src/a.rs"));
        assert_eq!(strip_prefix("other/a.rs", "sub"), None);
        assert_eq!(strip_prefix("subway/a.rs", "sub"), None);
    }

    /// The engine ends a transaction itself on some failures, and refuses the `ROLLBACK` that follows: the caller read
    /// "no active transaction" in place of what went wrong.
    #[test]
    fn the_error_of_a_batch_is_the_one_given_and_nothing_of_it_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let store = GraphStore::open_or_create(&dir.path().join("graph")).unwrap();
        store.create_schema().unwrap();
        let write = |id: &str| {
            let commit = format!("CREATE (:Commit {{id: '{id}'}})");
            store.execute_query(&commit).map(|_| ())
        };
        let refused = in_one_transaction(&store, || write("a").and_then(|()| Err("mine".into())));
        assert_eq!(refused, Err("mine".to_string()));
        let twice = in_one_transaction(&store, || write("b").and_then(|()| write("b")));
        let twice = twice.unwrap_err();
        assert!(twice.contains("duplicated primary key"), "{twice}");
        let held = |store: &GraphStore| store.execute_query("MATCH (c:Commit) RETURN c.id");
        assert_eq!(held(&store).unwrap().rows.len(), 0);
        in_one_transaction(&store, || write("c")).unwrap();
        assert_eq!(held(&store).unwrap().rows, [["c"]]);
    }

    #[test]
    fn a_symbol_is_changed_by_the_lines_it_holds() {
        let range = |id: &str, start, end| SymRange {
            id: id.into(),
            qn: id.into(),
            label: "Function",
            start,
            end,
        };
        let ranges = [range("a", 1, 3), range("b", 5, 9), range("c", 10, 12)];
        let of = |changed: &[u64], change| -> Vec<(String, u64)> {
            let changed = overlapping(&ranges, changed, change).unwrap().into_iter();
            changed.map(|e| (e.entity_id, e.lines_changed)).collect()
        };
        let expected = [("a".to_string(), 1), ("b".to_string(), 2)];
        assert_eq!(of(&[3, 4, 5, 9], Kind::Modified), expected);
        let whole = [("a", 3), ("b", 5), ("c", 3)].map(|(id, n)| (id.to_string(), n));
        assert_eq!(of(&[1, 2], Kind::Added), whole);
    }
}
