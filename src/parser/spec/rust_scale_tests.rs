//! The cost of a Rust function and of a Rust file follows their size (ADR-0061). The walk asked each call site for
//! the bindings of its receiver by reading the whole function again, and for its types the whole file: a function of
//! 1,000 calls did not end in 100 seconds.

use std::time::Duration;

use crate::parser::{parse_file, Language, ParseResult};

/// A function that builds, calls and compares `n` values.
fn one_function(n: usize) -> String {
    let body: String = (0..n)
        .map(|i| {
            format!(
                "    let item_{i} = Item {{ name: String::new() }};\n    item_{i}.run();\n    \
                 assert_eq!(item_{i}.name.len(), 0);\n"
            )
        })
        .collect();
    format!("pub struct Item {{ name: String }}\nimpl Item {{ fn run(&self) {{}} }}\n\npub fn table() {{\n{body}}}\n")
}

/// `n` pairs of functions, the second of each calling the first on a value of a type of its own.
fn many_functions(n: usize) -> String {
    (0..n)
        .map(|i| {
            format!(
                "pub struct S{i};\nimpl S{i} {{ pub fn new() -> Self {{ S{i} }} pub fn go(&self) {{}} }}\n\
                 pub fn caller_{i}() {{ let s = S{i}::new(); s.go(); }}\n"
            )
        })
        .collect()
}

/// The processor time of this thread, which does not count what the machine does beside it.
fn worked() -> Duration {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: the clock exists since Linux 2.6.12, and `time` outlives the call that fills it.
    let failed = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut time) };
    assert_eq!(failed, 0);
    Duration::new(time.tv_sec as u64, time.tv_nsec as u32)
}

fn parsed(source: &str) -> (ParseResult, Duration) {
    (0..3)
        .map(|_| {
            let start = worked();
            let result = parse_file(source, "src/table.rs", Language::Rust).unwrap();
            (result, worked() - start)
        })
        .min_by_key(|(_, time)| *time)
        .unwrap()
}

fn calls(result: &ParseResult) -> usize {
    result
        .nodes
        .iter()
        .filter(|n| n.label == "CallSite")
        .count()
}

/// Four times the source: about four times the work when the cost is linear, 16 when it is quadratic.
fn grows_with_the_source(of: fn(usize) -> String, n: usize) {
    let (small, small_time) = parsed(&of(n));
    let (large, large_time) = parsed(&of(4 * n));
    assert_eq!(calls(&large), 4 * calls(&small), "a call was lost");
    let ratio = large_time.as_secs_f64() / small_time.as_secs_f64();
    assert!(
        ratio < 8.0,
        "{small_time:?} for {n}, {large_time:?} for {}: x{ratio:.1}",
        4 * n
    );
}

#[test]
fn the_cost_of_a_function_follows_the_number_of_its_calls() {
    grows_with_the_source(one_function, 250);
}

#[test]
fn the_cost_of_a_file_follows_the_number_of_its_functions() {
    grows_with_the_source(many_functions, 250);
}
