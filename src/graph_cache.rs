//! Process-local cache of opened `GraphStore` handles for the read path.
//!
//! # Why this exists (Phase 3, bounded-io plan)
//!
//! Every read-only MCP tool (`query_graph`, `get_symbol`, `get_impact`,
//! `get_processes`, `search_codebase`, `get_context`, `cluster_graph`'s read
//! probes, the PRD/security/diff validators) opens the backing graph with
//! `GraphStore::open_or_create(path)` and then throws the handle away when the
//! request returns. The handle is an **embedded LadybugDB database** (`lbug`)
//! opened over FFI — `Database::new` + `Connection::new` pay a real
//! C++-side open/recover cost on every call. Opening once and reusing the
//! handle across requests to the same graph removes that per-request cost.
//!
//! # Architectural facts this design is built on (verified, not assumed)
//!
//! 1. **The MCP server is strictly single-threaded and sequential.** `main()`
//!    reads stdin line by line (`stdin.lock().lines()`) and runs each request to
//!    completion before reading the next. The one thread in `src/` is the LSP
//!    frame reader (`lsp_client/frames.rs`), which never touches a graph, and
//!    there is no `tokio` or `rayon`; `tests/single_thread_graph_handles.rs`
//!    enforces both. Therefore two requests can NEVER
//!    miss the cache simultaneously — "single-flight the concurrent load" is
//!    satisfied for free by the runtime, and exactly one open happens per
//!    (path, generation). A `thread_local!` cache is the correct primitive: it
//!    is reused across every request on the one request-processing thread.
//!
//! 2. **`GraphStore` is `!Sync`** — it holds a `RefCell<HashMap<…>>` statement
//!    cache. A process-wide `static OnceLock<Arc<RwLock<…>>>` over a `!Sync`
//!    value is impossible without `unsafe`, and there is no `Send`/`Sync` need
//!    to justify that unsafety in a single-threaded server. `thread_local!` +
//!    `Rc` matches the data's real thread-affinity exactly: the handle never
//!    leaves the thread that opened it.
//!
//! 3. **Write tools delete and rewrite the graph dir.** `index_codebase`
//!    `remove_dir_all`s the graph directory and rebuilds it; `resolve_graph`,
//!    `cluster_graph`, and `index_history` mutate it in place. A cached open
//!    handle to a deleted/rewritten directory is a correctness bug (stale reads,
//!    and on an embedded DB a held directory lock can even block the rewrite).
//!    Hence: (a) write tools NEVER use this cache — they keep calling
//!    `open_or_create` directly for a fresh exclusive handle; (b) the read cache
//!    revalidates staleness on every lookup and closes the old handle before
//!    reopening; if a caller still holds it, reopening is refused.
//!
//! # Single-flight + invalidation, in three sentences
//!
//! On lookup we snapshot the graph's on-disk fingerprint (newest mtime + total
//! byte size across the DB path tree) and compare it to the fingerprint stored
//! beside the cached handle; if they match we hand back the same `Rc<GraphStore>`
//! (pointer-identical — no re-open), and if they differ (or the entry is absent)
//! we first close any stale handle that the cache alone owns, then open once
//! and cache the fresh handle. A failed open leaves the key absent, so the next
//! lookup can retry. Because the server is single-threaded the open is inherently
//! single-flight — no two lookups are ever in flight at once, so the file is
//! deserialized/opened at most once per on-disk generation. Staleness is decided
//! by the fingerprint, never by a TTL, so a graph rewritten by the indexer is
//! reloaded on its very next read and a never-changing graph is never reopened.

use crate::graph_store::GraphStore;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

// ---------------------------------------------------------------------------
// Cache capacity.
//
// source: deployment topology — one indexed repository produces exactly one
// graph path (`<output_dir>/graph`), and a single Claude Code session drives one
// repo's pipeline at a time. The realistic distinct-key count is 1; a small
// constant of a few entries covers a user who switches between a handful of
// repos within one server process without bounding growth so tightly that a
// legitimate working set thrashes. The key space is operator-controlled (a
// caller can only name graph paths that exist on disk and pass the
// `validate_graph_path_safe` gate), so this is a soft working-set bound, not a
// security limit. At capacity we may evict the oldest entry not borrowed by
// a caller, or refuse a new open if every entry is still in use.
//
// 8 is derived as "small multiple of the expected 1 distinct graph that still
// absorbs a multi-repo session" — not a tuned performance constant. Changing it
// has no correctness effect; staleness revalidation is per-lookup regardless.
const MAX_CACHED_GRAPHS: usize = 8; // source: deployment topology (1 graph/repo); soft working-set bound

// ---------------------------------------------------------------------------
// Fingerprint — the staleness signal.
// ---------------------------------------------------------------------------

/// On-disk fingerprint of a graph: the newest modification time and the total
/// byte size across every file in the database path tree. An embedded LadybugDB
/// stores its data in files inside the path; any write (the indexer rebuilding
/// the dir, the resolver adding edges) changes at least one inner file's mtime
/// or the aggregate size. Comparing both fields catches an in-place edit that
/// preserves size as well as a rewrite that preserves a single file's mtime.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct GraphFingerprint {
    newest_mtime_nanos: u128,
    total_size_bytes: u64,
}

impl GraphFingerprint {
    /// Computes the fingerprint by walking the DB path. Returns `None` if the
    /// path does not exist or cannot be stat-ed — callers treat `None` as "no
    /// stable fingerprint", which forces a miss (re-open) rather than serving a
    /// possibly-stale handle.
    fn of(path: &Path) -> Option<Self> {
        let root = std::fs::canonicalize(path).ok()?;
        let mut newest_mtime_nanos: u128 = 0;
        let mut total_size_bytes: u64 = 0;
        let mut entries_seen: usize = 0;
        accumulate(
            &root,
            0,
            &mut entries_seen,
            &mut newest_mtime_nanos,
            &mut total_size_bytes,
        )
        .ok()?;
        Some(GraphFingerprint {
            newest_mtime_nanos,
            total_size_bytes,
        })
    }
}

const MAX_FINGERPRINT_DEPTH: usize = 8;
const MAX_FINGERPRINT_ENTRIES: usize = 1024;

/// Recursively folds the newest mtime and total size over `path` without
/// following symlinks, bounded in both depth and entry count so a symlink loop
/// or an unvalidated root directory cannot overflow the stack or crawl the
/// filesystem (SEC-CB-008).
fn accumulate(
    path: &Path,
    depth: usize,
    entries_seen: &mut usize,
    newest: &mut u128,
    total: &mut u64,
) -> std::io::Result<()> {
    if depth > MAX_FINGERPRINT_DEPTH || *entries_seen >= MAX_FINGERPRINT_ENTRIES {
        return Err(std::io::Error::other(
            "graph fingerprint exceeded depth or entry cap",
        ));
    }
    *entries_seen += 1;
    let meta = std::fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() {
        return Err(std::io::Error::other("refusing symlink inside graph path"));
    }
    if let Ok(modified) = meta.modified() {
        if let Ok(dur) = modified.duration_since(std::time::UNIX_EPOCH) {
            let nanos = dur.as_nanos();
            if nanos > *newest {
                *newest = nanos;
            }
        }
    }
    if meta.is_dir() {
        for entry in std::fs::read_dir(path)? {
            let entry = entry?;
            accumulate(&entry.path(), depth + 1, entries_seen, newest, total)?;
        }
    } else {
        *total = total.saturating_add(meta.len());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Cache entry + thread-local store.
// ---------------------------------------------------------------------------

struct CacheEntry {
    store: Rc<GraphStore>,
    fingerprint: GraphFingerprint,
    /// Monotonic open sequence number; the smallest one is the LRU eviction
    /// victim when the cache is at capacity.
    opened_seq: u64,
}

struct GraphCache {
    entries: HashMap<PathBuf, CacheEntry>,
    next_seq: u64,
    /// Total number of `GraphStore::open_or_create` calls this cache has issued.
    /// Used by tests to prove single-flight (concurrent-miss → one open) and
    /// reload-on-staleness. Behind `cfg(test)` so it costs nothing in release.
    #[cfg(test)]
    opens: u64,
}

impl GraphCache {
    fn new() -> Self {
        GraphCache {
            entries: HashMap::new(),
            next_seq: 0,
            #[cfg(test)]
            opens: 0,
        }
    }

    fn get(cache: &RefCell<Self>, path: &Path) -> Result<Rc<GraphStore>, String> {
        Self::get_with_opener(cache, path, GraphStore::open_for_cache)
    }

    /// Check for a hit. On a miss, close any stale handle before opening the
    /// same database again. A failed open must not restore the retired entry.
    fn get_with_opener(
        cache: &RefCell<Self>,
        path: &Path,
        opener: impl FnOnce(&Path) -> Result<GraphStore, String>,
    ) -> Result<Rc<GraphStore>, String> {
        let key = cache_key(path);
        let current = GraphFingerprint::of(path);
        let retired = {
            let mut state = cache
                .try_borrow_mut()
                .map_err(|_| format!("graph_cache_busy: cannot look up {}", path.display()))?;
            if let (Some(current_fp), Some(entry)) = (current, state.entries.get(&key)) {
                if entry.fingerprint == current_fp {
                    return Ok(Rc::clone(&entry.store));
                }
            }
            state.take_unused(&key, path)?
        };
        // Native close checkpoints. Run it outside the cache borrow and before
        // asking the single-writer engine for another handle to this path.
        drop(retired);

        let mut state = cache
            .try_borrow_mut()
            .map_err(|_| format!("graph_cache_busy: cannot open {}", path.display()))?;
        let victim = state.victim_at_capacity(path)?;
        // Retain the borrow across open, so a reentrant release still refuses.
        let store = Rc::new(opener(path)?);
        let evicted = victim.and_then(|key| state.entries.remove(&key));
        state.insert(key, path, &store);
        drop(state);
        drop(evicted);
        Ok(store)
    }

    fn take_unused(&mut self, key: &Path, path: &Path) -> Result<Option<CacheEntry>, String> {
        if self
            .entries
            .get(key)
            .is_some_and(|entry| Rc::strong_count(&entry.store) > 1)
        {
            return Err(format!(
                "graph_handle_in_use: {} is held by a running request, and a \
                 write through another handle would be overwritten when it closes",
                path.display()
            ));
        }
        Ok(self.entries.remove(key))
    }

    /// Preserve opening-order eviction without losing track of any live borrow.
    /// Choose a victim before opening, but remove it only if the open succeeds.
    fn victim_at_capacity(&self, path: &Path) -> Result<Option<PathBuf>, String> {
        if self.entries.len() < MAX_CACHED_GRAPHS {
            return Ok(None);
        }
        self.entries
            .iter()
            .filter(|(_, entry)| Rc::strong_count(&entry.store) == 1)
            .min_by_key(|(_, entry)| entry.opened_seq)
            .map(|(key, _)| Some(key.clone()))
            .ok_or_else(|| {
                format!(
                    "graph_cache_busy: every cached graph is in use while opening {}",
                    path.display()
                )
            })
    }

    fn insert(&mut self, key: PathBuf, path: &Path, store: &Rc<GraphStore>) {
        #[cfg(test)]
        {
            self.opens += 1;
        }
        // Re-fingerprint after opening. A missing fingerprint is never a hit.
        let fingerprint = GraphFingerprint::of(path).unwrap_or(GraphFingerprint {
            newest_mtime_nanos: 0,
            total_size_bytes: 0,
        });
        let opened_seq = self.next_seq;
        self.next_seq += 1;
        self.entries.insert(
            key,
            CacheEntry {
                store: Rc::clone(store),
                fingerprint,
                opened_seq,
            },
        );
    }
}

// Canonical and alias paths to an existing graph share one entry. Use the
// original spelling as the existing safe fallback if the path no longer resolves.
fn cache_key(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

// SINGLE-THREAD INVARIANT (issue #352). The cache and the release hook that
// `graph_store::handles` calls are per thread, so a graph opened on another
// thread would neither see nor release this cache's handle. The server runs
// every request on one thread; `tests/single_thread_graph_handles.rs` fails if
// production code starts a thread outside its allowlist.
thread_local! {
    static CACHE: RefCell<GraphCache> = RefCell::new(GraphCache::new());
}

/// Returns a process-local, reused `GraphStore` for `path`, opening it at most
/// once per on-disk generation. Intended for the **read-only** tool path only;
/// write tools (`index_codebase`, `resolve_graph`, `cluster_graph`,
/// `index_history`) must keep calling `GraphStore::open_or_create` directly to
/// obtain a fresh exclusive handle, because they delete or rewrite the graph
/// directory.
///
/// precondition: `path` points at a graph the caller intends to READ.
/// postcondition: the returned handle reflects the graph's current on-disk
/// state (revalidated by fingerprint on every call); two calls with no
/// intervening on-disk change return pointer-identical `Rc`s.
pub fn open_cached(path: &Path) -> Result<Rc<GraphStore>, String> {
    crate::graph_store::register_release_hook(release);
    CACHE.with(|cache| GraphCache::get(cache, path))
}

/// Whether the legacy cache owns a write-capable handle. A separate sealed
/// evidence reader refuses rather than taking over or checkpointing this handle.
pub(crate) fn has_open_handle(path: &Path) -> bool {
    let key = cache_key(path);
    CACHE.with(|cache| {
        cache
            .try_borrow()
            .map_or(true, |state| state.entries.contains_key(&key))
    })
}

/// Release this server thread's own handles once the stdio loop has stopped.
/// The normal database destructor checkpoints the graph. Defer neither that
/// work nor the release of its C++ dependencies to thread-local teardown.
/// Drop outside the borrow, as a native close may call into other code.
pub(super) fn close_at_session_end() {
    drop(CACHE.with(|c| std::mem::take(&mut c.borrow_mut().entries)));
}

/// Drops the cached handle of the graph at `path`, or refuses. Called before
/// anything opens, rewrites or removes that graph (issue #352, see
/// `graph_store::handles`): a handle kept across a write closes on stale pages
/// and undoes it.
///
/// Refuses (an error naming the graph) when a running request still holds the
/// handle (`Rc::strong_count > 1`): dropping the cache's own reference would
/// not close it, so its later close would still overwrite the write. Also
/// refuses when the cache is borrowed at this moment, which only a re-entrant
/// call from inside the cache's own open could cause. `path` is canonicalised
/// like the cache key, so a symlink, a relative path or a trailing slash reach
/// the same entry.
fn release(path: &Path) -> Result<(), String> {
    let key = cache_key(path);
    // `try_with` fails only while the thread's storage is being destroyed, when
    // no request can run any more: nothing to release.
    let retired = CACHE
        .try_with(|c| {
            let Ok(mut cache) = c.try_borrow_mut() else {
                return Err(format!(
                    "graph_cache_busy: the handle cache was borrowed while releasing {}",
                    path.display()
                ));
            };
            cache.take_unused(&key, path)
        })
        .unwrap_or(Ok(None))?;
    drop(retired);
    Ok(())
}

#[cfg(test)]
#[path = "graph_cache_handles_tests.rs"]
mod handles_tests;

#[cfg(test)]
#[path = "graph_cache_tests.rs"]
mod tests;
