//! The writes of the temporal layer: Commit and Version nodes, and the lineage, ChangedIn, VersionOf and
//! PreviousVersion edges. Mapping and git are in the sibling files, so each file owns one concern.

use super::git_log::CommitMeta;
use super::{HistoryResult, VersionRow};
use crate::decisions::git_history::{Parent, Tie};
use crate::graph_store::{GraphStore, PropEdge, PropEdgeList};
use std::collections::{BTreeMap, HashMap, HashSet};

pub(super) fn held_files(store: &GraphStore) -> Result<HashSet<String>, String> {
    ids(store, "MATCH (f:File) RETURN f.id")
}

pub(super) fn held_commits(store: &GraphStore) -> Result<HashSet<String>, String> {
    ids(store, "MATCH (c:Commit) RETURN c.id")
}

fn ids(store: &GraphStore, query: &str) -> Result<HashSet<String>, String> {
    Ok(store
        .execute_query(query)?
        .rows
        .into_iter()
        .flatten()
        .collect())
}

/// Writes `batch` and its `versions`, and counts them in `result`. `commits` is the whole log, newest first: a batch
/// joins the commits and the versions of earlier ones, and only the log says in which order.
pub(super) fn write_batch(
    store: &GraphStore,
    commits: &[CommitMeta],
    batch: &[&CommitMeta],
    versions: &[VersionRow],
    result: &mut HistoryResult,
) -> Result<(), String> {
    let new: HashSet<&str> = batch.iter().map(|c| c.sha.as_str()).collect();
    let earlier = held_commits(store)?;
    let rows: Vec<_> = batch.iter().map(|c| commit_row(c)).collect();
    result.commits = store.bulk_insert_nodes("Commit", &rows)?;
    let lineage = lineage(commits, &new, &earlier)?;
    result.commit_edges = store.bulk_insert_edges("PreviousVersion_Commit_Commit", &lineage)?;

    let rows: Vec<_> = versions.iter().map(version_row).collect();
    result.versions = store.bulk_insert_nodes("Version", &rows)?;
    result.version_edges = write_version_edges(store, versions)?;
    if !earlier.is_empty() {
        store.execute_query("MATCH ()-[r:PreviousVersion_Version_Version]->() DELETE r")?;
    }
    let chains = version_chains(store, commits)?;
    result.version_edges += store.bulk_insert_edges("PreviousVersion_Version_Version", &chains)?;
    Ok(())
}

/// Joins each version to its commit and to its entity.
fn write_version_edges(store: &GraphStore, versions: &[VersionRow]) -> Result<u64, String> {
    let mut version_of: BTreeMap<&str, PropEdgeList> = BTreeMap::new();
    let mut changed_in = PropEdgeList::with_capacity(versions.len());
    for v in versions {
        changed_in.push(edge(&v.id(), &v.commit_sha));
        let of = edge(&v.id(), &v.entity.entity_id);
        version_of.entry(v.entity.label).or_default().push(of);
    }
    let mut written = store.bulk_insert_edges("ChangedIn_Version_Commit", &changed_in)?;
    for (label, of) in version_of {
        written += store.bulk_insert_edges(&format!("VersionOf_Version_{label}"), &of)?;
    }
    Ok(written)
}

/// Links to the first parent only, the mainline ancestry, for each pair the graph now holds and did not before.
fn lineage(
    commits: &[CommitMeta],
    new: &HashSet<&str>,
    earlier: &HashSet<String>,
) -> Result<PropEdgeList, String> {
    let mut links = PropEdgeList::new();
    for commit in commits {
        let Some(parent) = commit.parents.first().map(String::as_str) else {
            continue;
        };
        let child = commit.sha.as_str();
        let pair = Parent {
            child_is_new: new.contains(child),
            parent_is_new: new.contains(parent),
            child_was_held: earlier.contains(child),
            parent_was_held: earlier.contains(parent),
        };
        if pair.decide()? == Tie::Tied {
            links.push(edge(child, parent));
        }
    }
    Ok(links)
}

/// An edge from each version of an entity to the one before it, in the order of the log.
fn version_chains(store: &GraphStore, commits: &[CommitMeta]) -> Result<PropEdgeList, String> {
    let at = commits.iter().enumerate().map(|(i, c)| (c.sha.as_str(), i));
    let at: HashMap<&str, usize> = at.collect();
    let rows = store
        .execute_query("MATCH (v:Version) RETURN v.entity_id, v.commit_sha, v.id")?
        .rows;
    let mut chain: Vec<(String, usize, String)> = Vec::with_capacity(rows.len());
    for row in rows {
        let Ok([entity, sha, id]) = <[String; 3]>::try_from(row) else {
            continue;
        };
        // A commit that HEAD no longer has is in no order.
        if let Some(&position) = at.get(sha.as_str()) {
            chain.push((entity, position, id));
        }
    }
    chain.sort_unstable();
    let pairs = chain.windows(2).filter(|pair| pair[0].0 == pair[1].0);
    Ok(pairs.map(|pair| edge(&pair[0].2, &pair[1].2)).collect())
}

fn commit_row(c: &CommitMeta) -> Vec<(String, String)> {
    row([
        ("id", c.sha.clone()),
        ("sha", c.sha.clone()),
        ("author", c.author.clone()),
        ("author_email", c.email.clone()),
        ("committed_at", c.committed_at.to_string()),
        ("message", c.message.clone()),
    ])
}

fn version_row(v: &VersionRow) -> Vec<(String, String)> {
    row([
        ("id", v.id()),
        ("entity_id", v.entity.entity_id.clone()),
        ("entity_kind", v.entity.label.to_string()),
        ("qualified_name", v.entity.qualified_name.clone()),
        ("change_type", v.entity.change_type.to_string()),
        ("commit_sha", v.commit_sha.clone()),
        ("committed_at", v.committed_at.to_string()),
        ("lines_changed", v.entity.lines_changed.to_string()),
    ])
}

fn row<const N: usize>(columns: [(&str, String); N]) -> Vec<(String, String)> {
    columns
        .map(|(name, value)| (name.to_string(), value))
        .into()
}

fn edge(from: &str, to: &str) -> PropEdge {
    (from.to_string(), to.to_string(), Vec::new())
}
