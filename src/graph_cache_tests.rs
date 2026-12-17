// graph_cache_tests: the unit tests of `graph_cache` (split out of graph_cache.rs to
// keep that file under the 500-line cap; no test changed).

use super::*;
use crate::graph_store::NODE_FUNCTION;
use std::fs;

/// Give each case an owned cache, separate from the server thread-local.
fn with_fresh_cache(f: impl FnOnce(&RefCell<GraphCache>)) {
    f(&RefCell::new(GraphCache::new()));
}

fn unique_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("graph_cache_{tag}_{nanos}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn seed_graph(db_path: &Path, fn_id: &str) {
    let store = GraphStore::open_or_create(db_path).expect("open");
    store.create_schema().expect("schema");
    store
        .insert_node(
            NODE_FUNCTION,
            &[
                ("id", &format!("'{fn_id}'")),
                ("name", "'main'"),
                ("qualified_name", "'crate::main'"),
                ("start_line", "1"),
                ("end_line", "10"),
                ("visibility", "'pub'"),
                ("is_async", "false"),
            ],
        )
        .expect("insert");
    // Drop `store` so the embedded DB releases the path before the cache
    // re-opens it (single-writer embedded DBs may hold a directory lock).
    drop(store);
}

#[test]
fn cache_hit_returns_same_arc() {
    let dir = unique_dir("hit");
    let db = dir.join("g");
    seed_graph(&db, "fn1");

    with_fresh_cache(|cache| {
        let a = GraphCache::get(cache, &db).expect("first get");
        let b = GraphCache::get(cache, &db).expect("second get");
        // Pointer identity: the second call reused the deserialized handle.
        assert!(Rc::ptr_eq(&a, &b), "expected same Rc on cache hit");
        // And only one open happened across two gets.
        assert_eq!(
            cache.borrow().opens,
            1,
            "expected exactly one open on a hit"
        );
    });

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn sequential_first_loads_open_once() {
    // The server is single-threaded; "concurrent first-loads" can only ever
    // arrive sequentially. This asserts the single-flight guarantee in the
    // form it can actually occur: N back-to-back lookups of a cold key
    // trigger exactly one open, the rest are hits.
    let dir = unique_dir("single_flight");
    let db = dir.join("g");
    seed_graph(&db, "fn1");

    with_fresh_cache(|cache| {
        let mut handles = Vec::new();
        for _ in 0..16 {
            handles.push(GraphCache::get(cache, &db).expect("get"));
        }
        assert_eq!(cache.borrow().opens, 1, "16 lookups must deserialize once");
        // All handles are the same underlying store.
        for h in &handles[1..] {
            assert!(Rc::ptr_eq(&handles[0], h), "all handles share one store");
        }
    });

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn fingerprint_detects_metadata_change_without_a_size_change() {
    use std::fs::FileTimes;
    use std::time::{Duration, SystemTime};

    let dir = tempfile::tempdir().expect("tempdir");
    // Exercise the real metadata observation on a plain file, not a second
    // descriptor on a live LadybugDB file (which could affect its native lock).
    let path = dir.path().join("fingerprint-fixture");
    let file = fs::File::create(&path).expect("ordinary fixture file");
    let now = SystemTime::now();
    file.set_times(FileTimes::new().set_modified(now - Duration::from_secs(4)))
        .expect("first mtime");
    let before = GraphFingerprint::of(&path).expect("first fingerprint");
    file.set_times(FileTimes::new().set_modified(now))
        .expect("second mtime");
    let after = GraphFingerprint::of(&path).expect("second fingerprint");
    assert_eq!(before.total_size_bytes, after.total_size_bytes);
    assert_ne!(before, after, "the real metadata change must cause a miss");
}

fn mark_stale(cache: &RefCell<GraphCache>, db: &Path) {
    let mut state = cache.borrow_mut();
    let entry = state.entries.get_mut(&cache_key(db)).expect("cached entry");
    // Isolate the refresh decision from filesystem clock resolution; the
    // subsequent close, native open and persisted query are all real.
    entry.fingerprint.total_size_bytes ^= 1;
}

fn assert_one_function(store: &GraphStore) {
    let rows = store
        .execute_query("MATCH (n:Function) RETURN n.id")
        .expect("read graph")
        .rows;
    assert_eq!(rows, [["fn1"]]);
}

#[test]
fn fingerprint_change_closes_owned_handle_before_open_and_reads_persisted_data() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = dir.path().join("g");
    seed_graph(&db, "fn1");
    with_fresh_cache(|cache| {
        let first = GraphCache::get(cache, &db).expect("first get");
        let prior = Rc::downgrade(&first);
        assert_one_function(&first);
        drop(first);
        assert_eq!(cache.borrow().opens, 1);
        mark_stale(cache, &db);
        let second = GraphCache::get_with_opener(cache, &db, |path| {
            assert!(prior.upgrade().is_none(), "old owner survived into reopen");
            GraphStore::open_for_cache(path)
        })
        .expect("second get after change");
        assert_eq!(cache.borrow().opens, 2);
        assert_one_function(&second);
        drop(second);
    });
    assert_one_function(&GraphStore::open_or_create(&db).expect("reopen after cache closes"));
}

#[test]
fn borrowed_stale_handle_is_retained_and_failed_open_can_retry() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = dir.path().join("g");
    seed_graph(&db, "fn1");
    with_fresh_cache(|cache| {
        let first = GraphCache::get(cache, &db).expect("first get");
        let key = cache_key(&db);
        mark_stale(cache, &db);
        let refusal =
            GraphCache::get_with_opener(cache, &db, |_| panic!("must not reopen a borrowed store"));
        assert!(matches!(refusal, Err(e) if e.starts_with("graph_handle_in_use:")));
        assert!(Rc::ptr_eq(&cache.borrow().entries[&key].store, &first));
        let prior = Rc::downgrade(&first);
        drop(first);
        let failure = GraphCache::get_with_opener(cache, &db, |_| {
            assert!(prior.upgrade().is_none());
            Err("transient open refused".into())
        });
        assert!(matches!(failure, Err(e) if e == "transient open refused"));
        assert!(!cache.borrow().entries.contains_key(&key));
        assert_eq!(cache.borrow().opens, 1);
        let retry = GraphCache::get(cache, &db).expect("retry must reopen");
        assert_one_function(&retry);
        assert_eq!(cache.borrow().opens, 2);
    });
}

#[test]
fn evicts_least_recently_opened_over_capacity() {
    // Open MAX_CACHED_GRAPHS + 1 distinct graphs; the first-opened must be
    // evicted, and re-requesting it must re-open (proving it was dropped).
    let parent = unique_dir("evict");
    let mut dbs = Vec::new();
    for i in 0..(MAX_CACHED_GRAPHS + 1) {
        let db = parent.join(format!("g{i}"));
        seed_graph(&db, &format!("fn{i}"));
        dbs.push(db);
    }

    with_fresh_cache(|cache| {
        for db in &dbs {
            GraphCache::get(cache, db).expect("get");
        }
        // One open per distinct graph so far.
        assert_eq!(cache.borrow().opens as usize, dbs.len());
        // The oldest (dbs[0]) should have been evicted; re-requesting it
        // re-opens (open count grows by exactly one).
        let opens_before = cache.borrow().opens;
        GraphCache::get(cache, &dbs[0]).expect("re-get evicted");
        assert_eq!(
            cache.borrow().opens,
            opens_before + 1,
            "evicted entry must re-open on next request"
        );
    });

    let _ = fs::remove_dir_all(&parent);
}

#[test]
fn capacity_preserves_borrowed_handles_and_evicts_only_the_oldest_unused_entry() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dbs: Vec<_> = (0..=MAX_CACHED_GRAPHS)
        .map(|n| {
            let db = dir.path().join(format!("g{n}"));
            seed_graph(&db, "fn1");
            db
        })
        .collect();
    let incoming = &dbs[MAX_CACHED_GRAPHS];
    with_fresh_cache(|cache| {
        let mut handles: Vec<_> = dbs[..MAX_CACHED_GRAPHS]
            .iter()
            .map(|db| Some(GraphCache::get(cache, db).expect("first open")))
            .collect();
        let blocked = GraphCache::get_with_opener(cache, incoming, |_| {
            panic!("must not open if every cached handle is in use")
        });
        assert!(matches!(blocked, Err(e) if e.starts_with("graph_cache_busy:")));
        assert_eq!(cache.borrow().opens as usize, MAX_CACHED_GRAPHS);
        drop(handles[1].take());
        drop(handles[2].take());
        let failure = GraphCache::get_with_opener(cache, incoming, |_| Err("not ready".into()));
        assert!(matches!(failure, Err(e) if e == "not ready"));
        assert_eq!(cache.borrow().entries.len(), MAX_CACHED_GRAPHS);
        assert!(cache.borrow().entries.contains_key(&cache_key(&dbs[1])));
        assert!(cache.borrow().entries.contains_key(&cache_key(&dbs[2])));

        let new = GraphCache::get(cache, incoming).expect("opened after borrowers returned");
        assert_one_function(&new);
        let state = cache.borrow();
        assert_eq!(state.entries.len(), MAX_CACHED_GRAPHS);
        assert_eq!(state.opens as usize, MAX_CACHED_GRAPHS + 1);
        assert!(Rc::ptr_eq(
            &state.entries[&cache_key(&dbs[0])].store,
            handles[0].as_ref().expect("still held"),
        ));
        assert!(!state.entries.contains_key(&cache_key(&dbs[1])));
        assert!(state.entries.contains_key(&cache_key(&dbs[2])));
    });
}

/// Successor to issue #25's regression guard, amended 2026-08-14.
///
/// The original test opened MAX_CACHED_GRAPHS stores at the
/// PRODUCTION byte count to prove the 8 GiB cap prevented VA
/// exhaustion. That cap is repealed (see
/// `DEFAULT_PROD_MAX_DB_SIZE_BYTES`'s doc comment): ingestion must
/// never abort on graph size, so production now runs at lbug's own
/// 8 TiB VM-region ceiling — and opening 8 × 8 TiB reservations
/// inside a parallel `cargo test` run would recreate the EXACT
/// multi-process mmap failure #25 measured. What remains testable
/// here, under the test bound (`AP_LBUG_TEST_MAX_DB_SIZE`, honored
/// by `system_config()`), is the property the cache itself owns:
/// MAX_CACHED_GRAPHS simultaneously-live handles coexist cleanly,
/// plus the cache's bookkeeping at capacity.
///
/// "Concurrently" here means "simultaneously live", not "opened from
/// multiple OS threads": `GraphStore` cannot cross a `thread::spawn`
/// boundary without `unsafe` — its `stmt_cache: RefCell<HashMap<_,
/// PreparedStatement>>` field wraps `lbug::PreparedStatement`, an
/// opaque `cxx::UniquePtr<ffi::PreparedStatement>` that lbug does NOT
/// mark `Send` (contrast with `Database`/`Connection<'_>`, which lbug
/// explicitly marks `unsafe impl Send` — see
/// `lbug-0.15.4/src/database.rs:14-15` and
/// `lbug-0.15.4/src/connection.rs:74-75`). Introducing an unjustified
/// `unsafe impl Send for GraphStore` to force OS-thread concurrency
/// into a test would violate this codebase's local-reasoning
/// discipline for a guarantee this test does not need: the module
/// doc comment above (Architectural fact 1) already establishes the
/// MCP server is single-threaded, so the cache's real concurrency
/// model is "many simultaneously-live handles on one thread", exactly
/// what this test reproduces.
#[test]
fn max_cached_graphs_simultaneously_live_handles_open_cleanly() {
    let parent = unique_dir("prod_bound_simultaneous");
    let dbs: Vec<PathBuf> = (0..MAX_CACHED_GRAPHS)
        .map(|i| parent.join(format!("g{i}")))
        .collect();
    for (i, db) in dbs.iter().enumerate() {
        seed_graph(db, &format!("fn{i}"));
    }

    // Open all MAX_CACHED_GRAPHS graphs under the test bound and
    // hold every handle alive at once (Vec keeps them live for the whole
    // assertion, unlike the cache's LRU which would start evicting at
    // capacity — this test targets VA exhaustion, not eviction policy).
    let mut stores = Vec::with_capacity(dbs.len());
    for (i, db) in dbs.iter().enumerate() {
        let store = GraphStore::open_or_create(db)
            .unwrap_or_else(|e| panic!("graph {i} failed to open under the test bound: {e}"));
        stores.push(store);
    }
    assert_eq!(
        stores.len(),
        MAX_CACHED_GRAPHS,
        "all graphs must open with no VA exhaustion"
    );

    drop(stores);

    // And the cache's own bookkeeping path (fingerprint + LRU eviction)
    // must still behave correctly when opening at this exact bound —
    // same assertions as evicts_least_recently_opened_over_capacity,
    // above, exercised through the cache's default-config path.
    with_fresh_cache(|cache| {
        for db in &dbs {
            GraphCache::get(cache, db).expect("cache get at the test bound");
        }
        assert_eq!(
            cache.borrow().opens as usize,
            dbs.len(),
            "one open per distinct graph, at capacity, no eviction yet"
        );
    });

    let _ = fs::remove_dir_all(&parent);
}

#[cfg(unix)]
#[test]
fn fingerprint_refuses_symlink_loop_without_stack_overflow() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("graph");
    fs::create_dir_all(&root).unwrap();
    std::os::unix::fs::symlink(&root, root.join("loop")).unwrap();
    assert!(
        GraphFingerprint::of(&root).is_none(),
        "symlink loop inside graph path must return None instead of overflowing the stack"
    );
}

#[cfg(unix)]
#[test]
fn symlinked_graph_root_alias_reuses_canonical_cache_entry() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let db = tmp.path().join("real-graph");
    seed_graph(&db, "alias_fn");
    let alias = tmp.path().join("alias-graph");
    std::os::unix::fs::symlink(&db, &alias).expect("symlink alias");

    with_fresh_cache(|cache| {
        let direct = GraphCache::get(cache, &db).expect("direct open");
        let via_alias = GraphCache::get(cache, &alias).expect("alias open");
        assert!(
            Rc::ptr_eq(&direct, &via_alias),
            "symlinked alias to graph root must reuse canonical cached handle"
        );
        assert_eq!(cache.borrow().opens, 1);
    });
}
