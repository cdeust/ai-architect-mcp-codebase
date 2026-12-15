//! The ordinary session boundary, without relying on process teardown or on a
//! particular platform's native destructor order.
use super::{graph_cache, serve_stdio, ToolProfile};
use std::io::{self, BufReader};
use std::rc::Rc;

struct ReadError;
impl io::Read for ReadError {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::other("test reader closed"))
    }
}

fn assert_session_closes_graphs(input: impl io::BufRead) {
    let dir = tempfile::tempdir().expect("private test directory");
    let witnesses: Vec<_> = ["one", "two"]
        .into_iter()
        .map(|name| {
            let handle = graph_cache::open_cached(&dir.path().join(name)).expect("open fixture");
            Rc::downgrade(&handle)
        })
        .collect();
    assert!(witnesses.iter().all(|w| w.strong_count() == 1));
    serve_stdio(input, ToolProfile::Full);
    let remaining: usize = witnesses.iter().map(|w| w.strong_count()).sum();
    // A failed assertion must not leave the test's real native handles in TLS.
    graph_cache::close_at_session_end();
    assert_eq!(
        remaining, 0,
        "session returned with graph handles still cached"
    );
}

#[test]
fn eof_closes_all_graph_handles_before_the_loop_returns() {
    assert_session_closes_graphs(io::empty());
}

#[test]
fn ordinary_stdin_read_error_also_closes_all_graph_handles() {
    assert_session_closes_graphs(BufReader::new(ReadError));
}
