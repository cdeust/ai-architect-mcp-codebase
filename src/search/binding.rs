//! The graph node behind each key a retriever returns.
//!
//! The keys of all the queries of one search are bound together, one query per label, so that a search for n
//! terms does not cost n times the reads of a search for one.
use super::enrichment::{decode_row, return_clause, SymbolRow};
use super::qualified_name::file_path_of;
use super::{SearchOptions, SearchResult, SEARCHABLE_LABELS};
use crate::graph_store::{strings, GraphStore, Memberships, NODE_FILE};
use std::collections::{HashMap, HashSet};

/// What the graph holds for each key: a symbol by its `qualified_name`, else a file by its path.
///
/// fleet-watch#112: a BM25 hit whose body-only match came from a doc/prose
/// File (see `bm25::index_file_docs`) has a key that is a file path, not a
/// symbol key — no SEARCHABLE_LABELS table can ever bind it. File is
/// deliberately kept OUT of SEARCHABLE_LABELS rather than added to it: that
/// const is shared with community detection and semantic diff, neither of
/// which a File belongs in. So it is a fallback here, not a ninth label.
pub(super) struct Bindings(HashMap<String, SearchResult>);

impl Bindings {
    pub(super) fn load(
        store: &GraphStore,
        keys: HashSet<String>,
        options: &SearchOptions,
    ) -> Result<Self, String> {
        let mut left = keys;
        let mut bound = HashMap::new();
        let wanted = |label: &str| {
            let filter = options.label_filter.as_deref();
            filter.is_none_or(|f| f.eq_ignore_ascii_case(label))
        };
        for label in SEARCHABLE_LABELS.iter().filter(|l| wanted(l)) {
            bind_symbols(store, label, &mut left, &mut bound)?;
        }
        if wanted(NODE_FILE) {
            bind_files(store, &left, &mut bound)?;
        }
        Ok(Self(bound))
    }

    /// The node of `key` with a score of zero: the ranking owns the score.
    pub(super) fn get(&self, key: &str) -> Option<&SearchResult> {
        self.0.get(key)
    }
}

fn bind_symbols(
    store: &GraphStore,
    label: &str,
    left: &mut HashSet<String>,
    bound: &mut HashMap<String, SearchResult>,
) -> Result<(), String> {
    if left.is_empty() {
        return Ok(());
    }
    let keys: Vec<String> = left.iter().cloned().collect();
    let (clause, has_lines) = return_clause(label);
    let query =
        format!("MATCH (n:{label}) WHERE n.qualified_name IN $keys RETURN {clause} ORDER BY n.id");
    let rows = store.held_rows(&query, vec![("keys", strings(&keys))])?;
    let nodes: Vec<SymbolRow> = rows
        .iter()
        .filter_map(|row| decode_row(row, has_lines))
        // The first label that holds a key wins, then the first of its nodes.
        .filter(|node| left.remove(&node.qualified_name))
        .collect();
    let ids: Vec<String> = nodes.iter().map(|n| n.id.clone()).collect();
    let memberships = Memberships::load(store, label, Some(&ids))?;
    for node in nodes {
        let key = node.qualified_name.clone();
        bound.insert(key, symbol(node, label, &memberships));
    }
    Ok(())
}

/// A symbol node as an unscored result.
pub(super) fn symbol(node: SymbolRow, label: &str, memberships: &Memberships) -> SearchResult {
    SearchResult {
        file_path: file_path_of(&node.qualified_name).to_string(),
        community_id: memberships.community(&node.id),
        process_names: memberships.processes(&node.id),
        qualified_name: node.qualified_name,
        name: node.name,
        label: label.to_string(),
        score: 0.0,
        start_line: node.start_line,
        end_line: node.end_line,
    }
}

/// The rule is that of `impact_target::query_file_id`: the exact id, else the first id in order that ends with
/// the key after a `/`, for the leading component that the parser strips.
fn bind_files(
    store: &GraphStore,
    keys: &HashSet<String>,
    bound: &mut HashMap<String, SearchResult>,
) -> Result<(), String> {
    if keys.is_empty() {
        return Ok(());
    }
    let query = format!("MATCH (f:{NODE_FILE}) RETURN f.id, f.path, f.name ORDER BY f.id");
    let rows = store.held_rows(&query, Vec::new())?;
    let mut by_suffix: HashMap<&str, usize> = HashMap::new();
    for (at, row) in rows.iter().enumerate() {
        let id = row[0].as_str();
        if keys.contains(id) {
            bound.insert(id.to_string(), file(row));
        }
        for (slash, _) in id.match_indices('/') {
            if let Some(key) = keys.get(&id[slash + 1..]) {
                by_suffix.entry(key).or_insert(at);
            }
        }
    }
    for (key, at) in by_suffix {
        bound
            .entry(key.to_string())
            .or_insert_with(|| file(&rows[at]));
    }
    Ok(())
}

/// A file is in no community and no process, and has no line range.
fn file(row: &[String]) -> SearchResult {
    SearchResult {
        qualified_name: row[1].clone(),
        file_path: row[1].clone(),
        name: row[2].clone(),
        label: NODE_FILE.to_string(),
        score: 0.0,
        community_id: None,
        process_names: Vec::new(),
        start_line: None,
        end_line: None,
    }
}
