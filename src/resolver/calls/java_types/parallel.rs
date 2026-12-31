//! The same work on each of many files, on the cores of the machine.
//!
//! A thread must open no handle of the database (issue #352): this module knows none, and what it runs gets plain data.
//! `tests/single_thread_graph_handles.rs` holds it to that.
use std::sync::atomic::{AtomicUsize, Ordering};

/// The stack of a worker: the walk recurses with the nesting of the source, which the parser bounds.
/// source: `the_deepest_source_that_the_parser_accepts_fits_the_stack` passes with 2 MiB and not with 1 on an unoptimized
/// build (31 December 2026); eight times that, since another shape of source may nest larger frames.
const STACK: usize = 16 << 20;

/// `work(0), work(1), ..`, in order, on the cores of the machine.
pub(super) fn in_parallel<T: Send>(
    count: usize,
    work: impl Fn(usize) -> T + Sync,
) -> Result<Vec<T>, String> {
    let next = AtomicUsize::new(0);
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let worker = || {
        let mut done = Vec::new();
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            if index >= count {
                return done;
            }
            done.push((index, work(index)));
        }
    };
    let mut all = std::thread::scope(|scope| -> Result<Vec<(usize, T)>, String> {
        let mut handles = Vec::new();
        for _ in 0..cores.min(count).max(1) {
            let thread = std::thread::Builder::new().stack_size(STACK);
            let handle = thread.spawn_scoped(scope, worker);
            handles.push(handle.map_err(|e| format!("java types: {e}"))?);
        }
        let mut all = Vec::with_capacity(count);
        for it in handles {
            all.extend(it.join().map_err(|_| "java types: a worker panicked")?);
        }
        Ok(all)
    })?;
    all.sort_unstable_by_key(|it| it.0);
    Ok(all.into_iter().map(|it| it.1).collect())
}
