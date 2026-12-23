// cochange — Tornhill temporal-coupling mining (issue #58).
//
// Layer: application/analysis. Mines `git log` for FILE co-change and writes
// `FILE_CHANGES_WITH` File→File edges whose properties carry the coupling
// strength, so the architect agent's churning-pairs detection reads it straight
// from the graph. Pure git shell-out + graph writes; no parsing/AST.
//
// Metric (Tornhill 2015, *Your Code as a Crime Scene* — temporal coupling): for
// a file pair (a, b), `coupling = cochange_count / min(changes_a, changes_b)` —
// the fraction of the weaker file's revisions that also touched the other. We
// also store the symmetric `jaccard = cochange / (changes_a + changes_b -
// cochange)` and the most recent co-change timestamp.
//
// Thresholds — sourced from DeusData/codebase-memory-mcp `pass_githistory.c`
// (verified), which itself implements Tornhill's defaults:
//   * a window of one year — recent evolution is what predicts co-change
//     (older history is stale signal). Every commit of the window counts,
//     whatever their number (ADR-0061; CBM reads 10,000 at most);
//   * skip commits touching > 20 files — merge/refactor/format sweeps are noise,
//     not coupling; the answer counts them;
//   * require >= 3 co-changes AND coupling >= 0.30 (CBM `GH_MIN_COMMITS=3`,
//     `MIN_COUPLING_SCORE=0.3`; Tornhill's ~30% degree-of-coupling default).
//
// Incremental: the commits of the window persist in a `cochange.json` sidecar. A
// pass drops those that left the window, adds those since the last-mined sha
// (`<last_sha>..HEAD`), and re-derives the edge set, so its answer is that of a
// full pass and the sidecar holds one year of history, not all of it.
// `mode = Full` reads the window from scratch, and so does a pass whose
// last-mined sha is no longer in the history of HEAD (a rebase).

use crate::decisions::git_history::{self, Before, Pair, Part, Run, Tie};
use crate::decisions::Answer;
use crate::graph_store::{GraphStore, PropEdgeList};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// Sidecar schema version.
pub const COCHANGE_SCHEMA_VERSION: u32 = 2;
/// Sidecar filename beside the graph in `output_dir`.
pub const COCHANGE_FILE: &str = "cochange.json";

// -- Thresholds (see module header for sources) -----------------------------
/// source: CBM pass_githistory.c `--since="1 year ago"`, in seconds.
const WINDOW_SECS: i64 = 365 * 24 * 3600;
/// source: CBM `GH_MAX_FILES = 20` — skip merge/refactor sweeps.
const MAX_FILES_PER_COMMIT: usize = 20;
/// source: CBM `GH_MIN_COMMITS = 3`.
const MIN_COCHANGE: i64 = 3;
/// source: CBM `MIN_COUPLING_SCORE = 0.3` / Tornhill ~30% degree of coupling.
const MIN_COUPLING: f64 = 0.30;

/// Whether to read the whole window or only what is new since the last-mined sha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Re-mine the window from scratch (used on a full index / `full: true`).
    Full,
    /// Move the window: drop the commits that left it, add those since the last-mined sha.
    Incremental,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Full => "full",
            Mode::Incremental => "incremental",
        }
    }
}

/// A commit of the window, with the files of the indexed subtree it changed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Commit {
    /// When it entered the history, in Unix seconds: the window is about this date.
    committed: i64,
    /// When it was written, in Unix seconds.
    authored: i64,
    /// Empty for a sweep, a commit of more than `MAX_FILES_PER_COMMIT` files.
    files: Vec<String>,
}

/// The persisted mining state: the commits of the window, and the HEAD sha they were read at.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CochangeState {
    pub schema_version: u32,
    /// The incremental resume point.
    pub last_sha: String,
    pub commits: Vec<Commit>,
}

/// What the window says of each file and of each pair of files.
#[derive(Default)]
struct Aggregates<'a> {
    /// file id → number of commits that touched it.
    file_changes: BTreeMap<&'a str, i64>,
    /// (a, b) with a < b → how many commits changed both, and when the last one was written.
    pairs: BTreeMap<(&'a str, &'a str), (i64, i64)>,
}

/// Outcome of a mining pass, surfaced in the tool response.
#[derive(Debug, Clone)]
pub struct MineResult {
    pub mode: &'static str,
    /// Commits this pass read.
    pub commits_scanned: usize,
    /// Commits of the window.
    pub window_commits: usize,
    /// Those of them that touched more than `MAX_FILES_PER_COMMIT` files, and so couple nothing.
    pub sweeps_skipped: usize,
    pub edges_written: u64,
    pub mined_to_sha: String,
}

/// The cochange sidecar path for a tool `output_dir`.
pub fn state_path(output_dir: &Path) -> PathBuf {
    output_dir.join(COCHANGE_FILE)
}

/// Loads the sidecar; `None` when absent, unreadable or of another schema (→ the
/// caller mines Full).
pub fn load_state(path: &Path) -> Option<CochangeState> {
    let bytes = std::fs::read(path).ok()?;
    let state: CochangeState = serde_json::from_slice(&bytes).ok()?;
    (state.schema_version == COCHANGE_SCHEMA_VERSION).then_some(state)
}

fn save_state(path: &Path, state: &CochangeState) -> Result<(), String> {
    let json = serde_json::to_vec(state).map_err(|e| format!("cochange: encode: {e}"))?;
    crate::atomic_file::atomic_write(path, &json).map_err(|e| format!("cochange: write: {e}"))
}

/// Mines temporal coupling into `store` and refreshes the sidecar at
/// `state_path(output_dir)`.
///
/// Preconditions: `codebase` is a git working tree whose root equals the indexed
/// root (File ids line up with git paths; a subtree prefix is stripped). `store`
/// holds the indexed graph (its File nodes are the coupling universe).
/// Postconditions on `Ok`: `FILE_CHANGES_WITH` edges reflect the commits of the
/// window (thresholded), and the sidecar records them + HEAD sha. Returns
/// `Ok(None)` when the codebase is not a git working tree (nothing to mine — not
/// an error).
pub fn mine(
    store: &GraphStore,
    codebase: &Path,
    output_dir: &Path,
    mode: Mode,
    prior: Option<CochangeState>,
) -> Result<Option<MineResult>, String> {
    let head = match git_head(codebase) {
        Some(h) => h,
        None => return Ok(None), // not a git tree
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let since = now.map_or(0, |now| now.as_secs() as i64) - WINDOW_SECS;
    let resumed = prior.as_ref();
    let run = Before {
        may_continue: mode == Mode::Incremental,
        is_there: resumed.is_some(),
        is_an_ancestor: resumed.is_some_and(|prior| is_ancestor(codebase, &prior.last_sha)),
    }
    .decide()?;
    let prior = prior.filter(|_| run == Run::Incremental);
    let (mut commits, range) = match prior {
        Some(prior) => (prior.commits, format!("{}..{head}", prior.last_sha)),
        None => (Vec::new(), head.clone()),
    };
    let read = read_commits(codebase, &range, since)?;
    let commits_scanned = read.len();
    commits.extend(read);
    commits.retain(|commit| commit.committed >= since);

    let edges_written = rewrite_edges(store, &aggregate(&commits))?;
    let state = CochangeState {
        schema_version: COCHANGE_SCHEMA_VERSION,
        last_sha: head.clone(),
        commits,
    };
    save_state(&state_path(output_dir), &state)?;
    let sweeps = state.commits.iter().filter(|c| c.files.is_empty());
    Ok(Some(MineResult {
        mode: run.name(),
        commits_scanned,
        window_commits: state.commits.len(),
        sweeps_skipped: sweeps.count(),
        edges_written,
        mined_to_sha: head,
    }))
}

fn aggregate(commits: &[Commit]) -> Aggregates<'_> {
    let mut out = Aggregates::default();
    for commit in commits {
        for (i, a) in commit.files.iter().enumerate() {
            *out.file_changes.entry(a).or_insert(0) += 1;
            for b in &commit.files[i + 1..] {
                let (count, last) = out.pairs.entry((a.min(b), a.max(b))).or_default();
                *count += 1;
                *last = commit.authored.max(*last);
            }
        }
    }
    out
}

/// Drops every `FILE_CHANGES_WITH` edge and re-inserts one per pair that clears
/// the thresholds and whose BOTH endpoints are File nodes in the graph. Returns
/// the number of edges written.
fn rewrite_edges(store: &GraphStore, found: &Aggregates) -> Result<u64, String> {
    store.execute_query("MATCH ()-[r:FILE_CHANGES_WITH]->() DELETE r")?;
    let files = store.execute_query("MATCH (f:File) RETURN f.id")?.rows;
    let files: HashSet<String> = files.into_iter().flatten().collect();
    let mut edges = PropEdgeList::new();
    for (&(a, b), &(count, last)) in &found.pairs {
        let (changes_a, changes_b) = (found.file_changes[a], found.file_changes[b]);
        let support = changes_a.min(changes_b);
        let coupling = count as f64 / support as f64;
        let pair = Pair {
            is_frequent: count >= MIN_COCHANGE,
            is_strong: coupling >= MIN_COUPLING,
            both_are_held: files.contains(a) && files.contains(b),
        };
        if pair.decide()? == Tie::Untied {
            continue;
        }
        let jaccard = count as f64 / (changes_a + changes_b - count) as f64;
        let props = [
            ("cochange_count", count.to_string()),
            ("support", support.to_string()),
            ("coupling", format!("{coupling:.4}")),
            ("jaccard", format!("{jaccard:.4}")),
            ("last_co_change", last.to_string()),
        ];
        let props = props.map(|(name, value)| (name.to_string(), value));
        edges.push((a.to_string(), b.to_string(), props.into()));
    }
    store.bulk_insert_edges("FILE_CHANGES_WITH", &edges)
}

// -- git plumbing -----------------------------------------------------------

/// The commits of `range` committed at `since` or later, merges excepted, each with its files in the indexed
/// subtree. A commit that has none is left out.
fn read_commits(codebase: &Path, range: &str, since: i64) -> Result<Vec<Commit>, String> {
    let prefix = git_output(codebase, &["rev-parse", "--show-prefix"])?;
    let since = format!("--max-age={since}");
    // Record separator \u{1e} starts each commit header; unit separator \u{1f}
    // delimits its two dates. Neither can appear in a path or these fields.
    let args = [
        "-c",
        "core.quotepath=false",
        "log",
        "--no-merges",
        "--name-only",
        "--pretty=format:\u{1e}%ct\u{1f}%at",
        &since,
        range,
    ];
    let out = git_output(codebase, &args)?;
    let commits = out.split('\u{1e}').skip(1);
    let commits = commits.map(|record| read_commit(record, prefix.trim()));
    commits.filter_map(Result::transpose).collect()
}

fn read_commit(record: &str, prefix: &str) -> Result<Option<Commit>, String> {
    let mut lines = record.lines();
    let (committed, authored) = lines.next().and_then(read_dates).ok_or_else(|| {
        let header = record.lines().next().unwrap_or_default();
        format!("cochange: git log wrote no two dates in {header:?}")
    })?;
    let paths = lines.filter(|line| !line.trim().is_empty());
    let files: Vec<String> = paths.filter_map(|p| strip_prefix_path(p, prefix)).collect();
    let part = git_history::Commit {
        has_a_file: !files.is_empty(),
        has_too_many: files.len() > MAX_FILES_PER_COMMIT,
    };
    let files = match part.decide()? {
        Part::Outside => return Ok(None),
        Part::Sweep => Vec::new(),
        Part::Coupling => files,
    };
    Ok(Some(Commit {
        committed,
        authored,
        files,
    }))
}

fn read_dates(header: &str) -> Option<(i64, i64)> {
    let (committed, authored) = header.split_once('\u{1f}')?;
    Some((committed.parse().ok()?, authored.trim().parse().ok()?))
}

fn strip_prefix_path(path: &str, prefix: &str) -> Option<String> {
    if prefix.is_empty() {
        return Some(path.to_string());
    }
    path.strip_prefix(prefix).map(|s| s.to_string())
}

fn git_output(codebase: &Path, args: &[&str]) -> Result<String, String> {
    let mut git = Command::new("git");
    let out = git.arg("-C").arg(codebase).args(args).output();
    let out = out.map_err(|e| format!("cochange: run git: {e}"))?;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr);
        return Err(format!("cochange: git {args:?}: {}", why.trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn git_head(codebase: &Path) -> Option<String> {
    let s = git_output(codebase, &["rev-parse", "HEAD"]).ok()?;
    let s = s.trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// True when `sha` is in the history of HEAD, so that `<sha>..HEAD` is all that is new.
fn is_ancestor(codebase: &Path, sha: &str) -> bool {
    crate::git_provenance::is_hex_sha(sha)
        && git_output(codebase, &["merge-base", "--is-ancestor", sha, "HEAD"]).is_ok()
}

#[cfg(test)]
#[path = "cochange_tests.rs"]
mod tests;
