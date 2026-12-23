//! What the change is: the files and the symbols that it touches.

use std::collections::{BTreeMap, BTreeSet};

use crate::decisions::change_scope::{Scope, Selectors};
use crate::git_diff::{self, RefRange};
use crate::graph_store::{GraphStore, NODE_FUNCTION, NODE_METHOD};
use crate::language_provider::extract_file_prefix;

use super::VerifyOptions;

/// The change, by the one selector that the caller gave.
#[derive(Debug, Clone, Copy)]
pub(super) enum Change<'a> {
    Diff(&'a str),
    Refs(RefRange<'a>),
    /// Only what the graphs show is known to have changed.
    Unknown,
}

/// The files and the symbols of a change, each sorted.
#[derive(Debug, Default)]
pub(super) struct Touched {
    pub files: BTreeSet<String>,
    pub symbols: BTreeSet<String>,
}

pub(super) fn select_change<'a>(opts: &VerifyOptions<'a>) -> Result<Change<'a>, String> {
    let diff = opts.diff_text.filter(|text| !text.trim().is_empty());
    let given = Selectors {
        diff_given: diff.is_some(),
        base_given: opts.base_ref.is_some(),
        head_given: opts.head_ref.is_some(),
    };
    match given.decide()? {
        Scope::ByDiff => Ok(Change::Diff(diff.unwrap_or_default())),
        Scope::ByRefs => Ok(Change::Refs(RefRange {
            codebase_path: opts.codebase_path,
            base_ref: opts.base_ref.unwrap_or_default(),
            head_ref: opts.head_ref.unwrap_or_default(),
        })),
        Scope::Incomplete => Ok(Change::Unknown),
        Scope::OneRefMissing => {
            Err("provide both 'base_ref' and 'head_ref', or neither".to_string())
        }
        Scope::TwoSelectors => {
            Err("provide either 'diff' or ('base_ref', 'head_ref'), not both".to_string())
        }
    }
}

/// The symbols that the graph after the change adds, and what the change names.
pub(super) fn collect_touched(
    before_store: &GraphStore,
    after_store: &GraphStore,
    change: Change<'_>,
    added_symbols: &[(String, String)],
) -> Result<Touched, String> {
    let mut touched = Touched::default();
    for (_, qualified_name) in added_symbols {
        touched.add_symbol(qualified_name);
    }
    match change {
        Change::Diff(text) => {
            let hunks = git_diff::parse_unified_diff(text)?;
            touched.add_files(hunks.into_iter().map(|hunk| hunk.file_path));
            touched.add_affected(git_diff::analyze_diff(after_store, text)?.symbols_affected);
        }
        Change::Refs(range) => {
            let compared = git_diff::compare_snapshots(after_store, before_store, &range)?;
            touched.add_affected(compared.head.symbols_affected);
        }
        // What the graph shows of a change that nothing delimits: a safe
        // function that becomes `unsafe`, another visibility, other lines. The
        // verdict still blocks, because the scope is incomplete.
        Change::Unknown => {
            for qualified_name in collect_graph_modified_callables(before_store, after_store)? {
                touched.add_symbol(&qualified_name);
            }
        }
    }
    Ok(touched)
}

impl Touched {
    fn add_symbol(&mut self, qualified_name: &str) {
        self.files.extend(extract_file_prefix(qualified_name));
        self.symbols.insert(qualified_name.to_string());
    }

    fn add_files(&mut self, paths: impl Iterator<Item = String>) {
        self.files.extend(paths.filter(|path| !path.is_empty()));
    }

    fn add_affected(&mut self, symbols: Vec<git_diff::ChangedSymbol>) {
        for symbol in symbols {
            self.add_files(std::iter::once(symbol.file_path));
            self.symbols.insert(symbol.qualified_name);
        }
    }
}

type CallableFingerprints = BTreeMap<String, BTreeSet<(String, String, String, String)>>;

fn collect_graph_modified_callables(
    before_store: &GraphStore,
    after_store: &GraphStore,
) -> Result<Vec<String>, String> {
    let before = load_callable_fingerprints(before_store)?;
    let after = load_callable_fingerprints(after_store)?;
    let mut modified = Vec::new();
    for (qn, after_fp) in &after {
        if let Some(before_fp) = before.get(qn) {
            if before_fp != after_fp {
                modified.push(qn.clone());
            }
        }
    }
    Ok(modified)
}

fn load_callable_fingerprints(store: &GraphStore) -> Result<CallableFingerprints, String> {
    let mut map: CallableFingerprints = BTreeMap::new();
    for label in [NODE_FUNCTION, NODE_METHOD] {
        let with_unsafe = format!(
            "MATCH (n:{label}) RETURN n.qualified_name, n.visibility, n.start_line, n.end_line, n.is_unsafe"
        );
        let qr = match store.execute_query(&with_unsafe) {
            Ok(res) => res,
            Err(e) if e.contains("is_unsafe") || e.contains("Cannot find property") => store
                .execute_query(&format!(
                    "MATCH (n:{label}) RETURN n.qualified_name, n.visibility, n.start_line, n.end_line, 'false'"
                ))
                .map_err(|e2| format!("simplification: callable fingerprints: {e2}"))?,
            Err(e) => return Err(format!("simplification: callable fingerprints: {e}")),
        };
        for row in &qr.rows {
            if row.len() >= 5 && !row[0].is_empty() {
                map.entry(row[0].clone()).or_default().insert((
                    row[1].clone(),
                    row[2].clone(),
                    row[3].clone(),
                    row[4].clone(),
                ));
            }
        }
    }
    Ok(map)
}
