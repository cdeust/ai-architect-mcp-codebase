// git_diff::symbols — attributes a diff's changed lines to the graph symbols
// that contain them (issue #446).
//
// Three defects made `detect_changes` misreport a change (a modified method as
// its class or as nothing, a removal as the next symbol):
//
// - Methods were looked up through `Defines_File_Method`, a table that does not
//   exist (methods hang off their container through `HasMethod_*`; see
//   `search::impact_target`'s header). The query raised a binder error, the
//   error was skipped, and no Method was ever a candidate. A Rust `impl` method
//   whose type is defined in another file has no in-file container at all.
//   Every symbol node's `id` starts with `<File.id>::` (the prefix the
//   incremental purge, `indexer::incremental::mutate::purge_file_symbols`,
//   relies on), so every label is read by that prefix instead. This also
//   reaches the symbols whose `Defines` edge the persister drops (a C++
//   namespace's functions, a Rust inline `mod`'s functions, nested classes).
// - A changed line inside a method also lies inside its class, so once methods
//   are candidates it would count for both. Each line goes to the innermost
//   candidates whose range holds it; on equal ranges the deeper id (`A::m`
//   over `A`) wins, and siblings that neither range nor id can tell apart all
//   keep it.
// - A pure removal was credited to the line after it: deleting `fn foo` just
//   above `fn bar` reported `bar`. It now counts for a symbol only when that
//   symbol spans the lines on both sides of it.
//
// Each label is read once per chunk of 64 paths (one `starts_with` query per
// label and chunk), not once per file.
//
// Lines that fall in no candidate, and queries that fail, are reported, so the
// caller can refuse to call an incomplete answer `exact`.

use std::collections::{BTreeSet, HashMap, HashSet};

use super::FileHunk;
use crate::graph_store::{cypher_str, GraphStore};

/// Symbol labels that carry a line range.
const LABELS_WITH_LINES: &[&str] = &[
    "Function",
    "Method",
    "Struct",
    "Enum",
    "Trait",
    "Constant",
    "TypeAlias",
];

/// Prefixes OR-ed into one `starts_with` query: one scan per label serves a
/// whole chunk of files instead of one scan per file (the OR-of-prefixes
/// shape of `indexer::incremental::edges`, chunked here to bound the query).
const PREFIX_CHUNK: usize = 64;

/// One symbol of a file with its line range.
#[derive(Clone)]
pub(super) struct Candidate {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) qualified_name: String,
    pub(super) label: &'static str,
    pub(super) start: u64,
    pub(super) end: u64,
    /// Changed lines attributed to this candidate.
    pub(super) overlap: u64,
}

/// The symbols of every file a diff names, read once per chunk of paths.
pub(super) struct DiffSymbols {
    /// `File.id`s the graph holds among the diff's paths (`File.id` is the
    /// path: `indexer::persist::insert_file_node`).
    known_files: HashSet<String>,
    /// Indexed Files whose path extends a diff path with `::` (`a.rs::b.rs`
    /// next to `a.rs`): their symbols also match the `a.rs::` prefix and
    /// must not be credited to `a.rs` (Codex security review of PR #482).
    nested_files: HashSet<String>,
    by_file: HashMap<String, Vec<Candidate>>,
    /// Whether a graph query failed, so the candidates may be incomplete.
    query_failed: bool,
}

/// The symbols of one file and how its changed lines distribute over them.
pub(super) struct FileAttribution {
    /// Whether the graph holds a `File` with this path.
    pub(super) file_known: bool,
    pub(super) candidates: Vec<Candidate>,
    /// Distinct changed lines (and pure removals) that lie in no candidate.
    pub(super) unattributed_lines: u64,
    /// `ATTRIBUTION_BUDGET` ran out: the later lines were not attributed.
    pub(super) budget_exceeded: bool,
}

/// Most work one file's attribution does, in units of one holding symbol or
/// one identifier byte: the innermost symbols are recomputed only when the
/// set of symbols holding the line changes, and each recomputation is charged
/// for its symbols and their id bytes; each line is charged for its owners.
/// Real files stay far below it; it bounds crafted ones (Codex security
/// review of PR #482: huge ids, deep nesting, many changed lines).
const ATTRIBUTION_BUDGET: usize = 64_000_000;

impl DiffSymbols {
    /// Whether a File or symbol query failed while loading, so some
    /// candidates may be missing.
    pub(super) fn query_failed(&self) -> bool {
        self.query_failed
    }

    /// Reads the Files at `paths` and every line-ranged symbol whose id starts
    /// with `<File.id>::`, one query per label and chunk of paths.
    pub(super) fn load(store: &GraphStore, paths: &[&str]) -> Self {
        let mut loaded = DiffSymbols {
            known_files: HashSet::new(),
            nested_files: HashSet::new(),
            by_file: HashMap::new(),
            query_failed: false,
        };
        let mut unique: Vec<&str> = paths.to_vec();
        unique.sort_unstable();
        unique.dedup();
        for chunk in unique.chunks(PREFIX_CHUNK) {
            loaded.load_files(store, chunk);
            let known: Vec<&str> = chunk
                .iter()
                .copied()
                .filter(|p| loaded.known_files.contains(*p))
                .collect();
            if !known.is_empty() {
                for &label in LABELS_WITH_LINES {
                    loaded.load_label(store, label, &known);
                }
            }
        }
        // A scan has no order: without one here, the pages of `detect_changes` would repeat some symbols and miss
        // others (lbug hands the rows of a table over in a different order from one call to the next).
        for candidates in loaded.by_file.values_mut() {
            candidates.sort_by(|a, b| (a.start, a.end, &a.id).cmp(&(b.start, b.end, &b.id)));
        }
        loaded
    }

    fn load_files(&mut self, store: &GraphStore, chunk: &[&str]) {
        let cond = or_of(chunk, |p| {
            format!(
                "f.id = {} OR starts_with(f.id, {})",
                cypher_str(p),
                cypher_str(&format!("{p}::"))
            )
        });
        let Ok(qr) = store.execute_query(&format!("MATCH (f:File) WHERE {cond} RETURN f.id"))
        else {
            self.query_failed = true;
            return;
        };
        for id in qr.rows.into_iter().filter_map(|r| r.into_iter().next()) {
            if chunk.contains(&id.as_str()) {
                self.known_files.insert(id);
            } else {
                self.nested_files.insert(id);
            }
        }
    }

    fn load_label(&mut self, store: &GraphStore, label: &'static str, files: &[&str]) {
        let cond = or_of(files, |f| {
            format!("starts_with(n.id, {})", cypher_str(&format!("{f}::")))
        });
        let cypher = format!(
            "MATCH (n:{label}) WHERE {cond} \
             RETURN n.id, n.name, n.qualified_name, n.start_line, n.end_line"
        );
        let Ok(qr) = store.execute_query(&cypher) else {
            self.query_failed = true;
            return;
        };
        for row in qr.rows {
            let Ok([id, name, qualified_name, start, end]) = <[String; 5]>::try_from(row) else {
                continue;
            };
            let Some(file) = owning_file(files, &id) else {
                continue;
            };
            if self.owned_by_nested(file, &id) {
                continue;
            }
            let start: u64 = start.parse().unwrap_or(0);
            let end: u64 = end.parse().unwrap_or(0);
            self.by_file
                .entry(file.to_string())
                .or_default()
                .push(Candidate {
                    id,
                    name,
                    qualified_name,
                    label,
                    start,
                    end: end.max(start),
                    overlap: 0,
                });
        }
    }

    /// Whether a longer indexed File owns `id` (`a.rs::b.rs::f`, not
    /// `a.rs`): each `::`-delimited prefix of the id longer than `file` is
    /// looked up in a set, so the cost is linear in the id, not in the number
    /// of nested Files (Codex security review of PR #482).
    fn owned_by_nested(&self, file: &str, id: &str) -> bool {
        !self.nested_files.is_empty()
            && id
                .match_indices("::")
                .any(|(at, _)| at > file.len() && self.nested_files.contains(&id[..at]))
    }

    /// Attributes `hunk`'s added lines and pure removals to its file's
    /// symbols. A blank-only line or removal outside every symbol is no gap;
    /// inside a symbol it still counts (it can change a multiline literal).
    ///
    /// postcondition: every distinct line and gap counts in
    /// `unattributed_lines`, in the `overlap` of at least one candidate (never
    /// one that encloses another holding it), or is a blank-only change
    /// outside every symbol.
    pub(super) fn attribute(&self, hunk: &FileHunk) -> FileAttribution {
        let mut candidates = self
            .by_file
            .get(&hunk.file_path)
            .cloned()
            .unwrap_or_default();
        let nonblank_lines: HashSet<u64> = hunk.nonblank_lines.iter().copied().collect();
        let nonblank_gaps: HashSet<u64> = hunk.nonblank_gaps.iter().copied().collect();
        // Every query is `from..=to`: a line (`l..=l`) or a removal between
        // lines p-1 and p (`p-1..=p`). A removal belongs to a symbol only when
        // that symbol spans both: deleting `fn foo` just above `fn bar` is not
        // a change of `bar`. Line 0 does not exist, so a gap at 1 is outside.
        // Sorted by (from, to), both bounds never decrease, so one sweep over
        // the candidates sorted by start keeps exactly the ones holding the
        // query (Codex security review of PR #482: no full scan per line).
        let mut queries: Vec<(u64, u64, bool)> = distinct(&hunk.added_lines)
            .into_iter()
            .map(|l| (l, l, nonblank_lines.contains(&l)))
            .collect();
        let mut unattributed_lines = 0;
        for gap in distinct(&hunk.removal_gaps) {
            if gap > 1 {
                queries.push((gap - 1, gap, nonblank_gaps.contains(&gap)));
            } else if nonblank_gaps.contains(&gap) {
                unattributed_lines += 1;
            }
        }
        queries.sort_unstable();
        let mut by_start: Vec<usize> = (0..candidates.len()).collect();
        by_start.sort_unstable_by_key(|&i| candidates[i].start);
        let mut next = 0;
        let mut active: BTreeSet<(u64, usize)> = BTreeSet::new();
        let mut work = 0usize;
        let mut budget_exceeded = false;
        // The innermost symbols depend only on `active`: recompute them when
        // it changes, not for every line.
        let mut changed = true;
        let mut owners: Vec<usize> = Vec::new();
        for (from, to, nonblank) in queries {
            while next < by_start.len() && candidates[by_start[next]].start <= from {
                let i = by_start[next];
                active.insert((candidates[i].end, i));
                next += 1;
                changed = true;
            }
            while active.first().is_some_and(|&(end, _)| end < to) {
                active.pop_first();
                changed = true;
            }
            if changed {
                let id_bytes: usize = active.iter().map(|&(_, i)| candidates[i].id.len()).sum();
                work = work.saturating_add(active.len() + id_bytes);
                if work > ATTRIBUTION_BUDGET {
                    budget_exceeded = true;
                    break;
                }
                owners = innermost_of(&candidates, active.iter().map(|&(_, i)| i).collect());
                changed = false;
            }
            work = work.saturating_add(owners.len());
            if work > ATTRIBUTION_BUDGET {
                budget_exceeded = true;
                break;
            }
            if owners.is_empty() && nonblank {
                unattributed_lines += 1;
            }
            for &i in &owners {
                candidates[i].overlap += 1;
            }
        }
        FileAttribution {
            file_known: self.known_files.contains(&hunk.file_path),
            candidates,
            unattributed_lines,
            budget_exceeded,
        }
    }
}

/// `term(x)` for each of `items`, joined with ` OR `.
fn or_of(items: &[&str], term: impl Fn(&str) -> String) -> String {
    items
        .iter()
        .map(|i| term(i))
        .collect::<Vec<_>>()
        .join(" OR ")
}

/// The longest of `files` that `id` extends with `::`.
fn owning_file<'f>(files: &[&'f str], id: &str) -> Option<&'f str> {
    files
        .iter()
        .copied()
        .filter(|f| {
            id.strip_prefix(*f)
                .is_some_and(|rest| rest.starts_with("::"))
        })
        .max_by_key(|f| f.len())
}

fn distinct(lines: &[u64]) -> Vec<u64> {
    let mut out = lines.to_vec();
    out.sort_unstable();
    out.dedup();
    out
}

/// Indices of the candidates holding `from..=to` that enclose no other
/// candidate holding it: a method wins over its class, also on one line
/// (`class A { m() {} }`), but siblings that neither range nor id can tell
/// apart (`fn a() {} fn b() {}` on one line) are all kept.
///
/// O(n log n) in the holding candidates (Codex security review of PR #482:
/// thousands of constants on one line made a pairwise check quadratic). All
/// of them hold `from..=to`, and `encloses` is strict containment or, on an
/// equal range, a deeper id. Strict containment is a sweep by start
/// (descending) and end (ascending); the deeper id on an equal range is a
/// prefix lookup among that range's sorted ids.
#[cfg(test)]
fn innermost(candidates: &[Candidate], from: u64, to: u64) -> Vec<usize> {
    let holding: Vec<usize> = (0..candidates.len())
        .filter(|&i| candidates[i].start <= from && to <= candidates[i].end)
        .collect();
    innermost_of(candidates, holding)
}

/// `innermost` over `holding`, the candidates that all hold one query.
fn innermost_of(candidates: &[Candidate], mut holding: Vec<usize>) -> Vec<usize> {
    holding.sort_unstable_by(|&a, &b| {
        let (a, b) = (&candidates[a], &candidates[b]);
        b.start.cmp(&a.start).then(a.end.cmp(&b.end))
    });
    let mut kept = Vec::new();
    // Smallest end among the ranges already swept: each starts at or after
    // the current one, so an end at or before the current end means a
    // strictly smaller range inside it.
    let mut min_end = u64::MAX;
    for group in holding.chunk_by(|&a, &b| {
        (candidates[a].start, candidates[a].end) == (candidates[b].start, candidates[b].end)
    }) {
        let end = candidates[group[0]].end;
        if min_end > end && group.len() == 1 {
            // A range held by one symbol has no deeper id to compare with.
            kept.push(group[0]);
        } else if min_end > end {
            let mut ids: Vec<&str> = group.iter().map(|&i| candidates[i].id.as_str()).collect();
            ids.sort_unstable();
            kept.extend(
                group
                    .iter()
                    .copied()
                    .filter(|&i| !has_deeper(&ids, &candidates[i].id)),
            );
        }
        min_end = min_end.min(end);
    }
    kept.sort_unstable();
    kept
}

/// Whether a sorted `ids` holds an id nested under `id` (`id::…`).
fn has_deeper(ids: &[&str], id: &str) -> bool {
    let child = format!("{id}::");
    let at = ids.partition_point(|x| *x < child.as_str());
    ids.get(at).is_some_and(|x| x.starts_with(&child))
}

#[cfg(test)]
fn encloses(outer: &Candidate, inner: &Candidate) -> bool {
    let holds = outer.start <= inner.start && inner.end <= outer.end;
    let wider = (outer.end - outer.start) > (inner.end - inner.start);
    let deeper = inner
        .id
        .strip_prefix(outer.id.as_str())
        .is_some_and(|rest| rest.starts_with("::"));
    holds && (wider || deeper)
}

#[cfg(test)]
#[path = "symbols_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "symbols_gap_tests.rs"]
mod gap_tests;
