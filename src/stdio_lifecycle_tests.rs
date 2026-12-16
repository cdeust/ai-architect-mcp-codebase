//! The ordinary session boundary, without relying on process teardown or on a
//! particular platform's native destructor order.
use super::{graph_cache, serve_stdio, serve_stdio_with_max_frame, ToolProfile};
use serde_json::Value;
use std::io::{self, BufReader, Cursor};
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

fn run_frames(input: &[u8], max_frame_bytes: usize) -> Vec<Value> {
    let mut out = Vec::new();
    serve_stdio_with_max_frame(
        BufReader::new(Cursor::new(input)),
        &mut out,
        ToolProfile::Full,
        max_frame_bytes,
    );
    String::from_utf8(out)
        .expect("JSON-RPC output must be UTF-8")
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str::<Value>(l).expect("valid JSON-RPC line"))
        .collect()
}

#[test]
fn eof_closes_all_graph_handles_before_the_loop_returns() {
    assert_session_closes_graphs(io::empty());
}

#[test]
fn ordinary_stdin_read_error_also_closes_all_graph_handles() {
    assert_session_closes_graphs(BufReader::new(ReadError));
}

#[test]
fn tool_error_sets_is_error_true_while_success_does_not() {
    let reqs = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"health_check","arguments":{}}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"get_symbol","arguments":{}}}"#,
        "\n"
    );
    let responses = run_frames(reqs.as_bytes(), 1024 * 1024);
    assert_eq!(responses.len(), 2);
    assert_ne!(responses[0]["result"]["isError"], Value::Bool(true));
    assert_eq!(responses[1]["result"]["isError"], Value::Bool(true));
    let payload: Value = serde_json::from_str(
        responses[1]["result"]["content"][0]["text"]
            .as_str()
            .unwrap(),
    )
    .expect("error payload json");
    assert_eq!(payload["status"], "error");
}

#[test]
fn unknown_notifications_receive_no_response_per_jsonrpc_2_0() {
    let reqs = concat!(
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        "\n",
        r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","method":"notifications/progress","params":{"progress":1}}"#,
        "\n"
    );
    let responses = run_frames(reqs.as_bytes(), 1024 * 1024);
    assert!(
        responses.is_empty(),
        "notifications must not emit any reply, got: {responses:?}"
    );
}

#[test]
fn unknown_request_with_id_returns_method_not_found() {
    let req = r#"{"jsonrpc":"2.0","id":7,"method":"bogus/method"}"#;
    let responses = run_frames(req.as_bytes(), 1024 * 1024);
    assert_eq!(responses.len(), 1);
    assert_eq!(responses[0]["id"], 7);
    assert_eq!(responses[0]["error"]["code"], -32601);
}

#[test]
fn malformed_json_returns_parse_error_32700() {
    let reqs = concat!(
        "{not valid json\n",
        r#"{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"health_check","arguments":{}}}"#,
        "\n"
    );
    let responses = run_frames(reqs.as_bytes(), 1024 * 1024);
    assert_eq!(responses.len(), 2);
    assert_eq!(responses[0]["id"], Value::Null);
    assert_eq!(responses[0]["error"]["code"], -32700);
    assert_eq!(responses[1]["id"], 9);
    assert_ne!(responses[1]["result"]["isError"], Value::Bool(true));
}

#[test]
fn oversized_frame_returns_invalid_request_32600_and_resyncs_next_frame() {
    let big = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{{\"pad\":\"{}\"}}}}\n",
        "x".repeat(512)
    );
    let follow = r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"health_check","arguments":{}}}"#;
    let combined = format!("{big}{follow}\n");
    let responses = run_frames(combined.as_bytes(), 256);
    assert_eq!(responses.len(), 2);
    assert_eq!(responses[0]["id"], Value::Null);
    assert_eq!(responses[0]["error"]["code"], -32600);
    assert_eq!(responses[1]["id"], 2);
    assert_ne!(responses[1]["result"]["isError"], Value::Bool(true));
}

#[test]
fn invalid_request_envelope_returns_32600_not_32700() {
    let reqs = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":123}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":"req-2"}"#,
        "\n",
        "[]\n",
        r#"{"jsonrpc":"2.0","id":{"bad":true},"method":"health_check"}"#,
        "\n"
    );
    let responses = run_frames(reqs.as_bytes(), 1024 * 1024);
    assert_eq!(responses.len(), 4);
    assert_eq!(responses[0]["id"], 1);
    assert_eq!(responses[0]["error"]["code"], -32600);
    assert_eq!(responses[1]["id"], "req-2");
    assert_eq!(responses[1]["error"]["code"], -32600);
    assert_eq!(responses[2]["id"], Value::Null);
    assert_eq!(responses[2]["error"]["code"], -32600);
    assert_eq!(responses[3]["id"], Value::Null);
    assert_eq!(responses[3]["error"]["code"], -32600);
}

#[test]
fn explicit_null_id_is_a_request_not_a_notification() {
    let reqs = concat!(
        r#"{"jsonrpc":"2.0","id":null,"method":"bogus/method"}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":null,"method":"tools/call","params":{"name":"health_check","arguments":{}}}"#,
        "\n"
    );
    let responses = run_frames(reqs.as_bytes(), 1024 * 1024);
    assert_eq!(responses.len(), 2);
    assert_eq!(responses[0]["id"], Value::Null);
    assert_eq!(responses[0]["error"]["code"], -32601);
    assert_eq!(responses[1]["id"], Value::Null);
    assert_ne!(responses[1]["result"]["isError"], Value::Bool(true));
}
