//! End-to-end stdio verification of `build_codebase_brief` (`codebase_brief_v1`):
//! indexes a fixture repository via `analyze_codebase`, then calls
//! `build_codebase_brief` over stdio twice and verifies determinism, SHA-256
//! match, intent grounding, and strict byte budget enforcement.

use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

fn call_tool(
    stdin: &mut impl Write,
    stdout: &mut impl BufRead,
    id: u64,
    name: &str,
    arguments: Value,
) -> Value {
    let req = json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": { "name": name, "arguments": arguments }
    });
    writeln!(stdin, "{req}").expect("write request");
    stdin.flush().expect("flush request");

    let mut line = String::new();
    stdout.read_line(&mut line).expect("read response");
    let envelope: Value = serde_json::from_str(line.trim()).expect("valid json-rpc response");
    let text = envelope["result"]["content"][0]["text"]
        .as_str()
        .expect("tool content text");
    serde_json::from_str(text).expect("tool json payload")
}

#[test]
fn build_codebase_brief_answers_deterministically_over_stdio() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let repo = tmp.path().join("repo");
    fs::create_dir_all(repo.join("src")).expect("src dir");
    fs::write(
        repo.join("Cargo.toml"),
        "[package]\nname = \"brief_fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .expect("Cargo.toml");
    fs::write(
        repo.join("src/lib.rs"),
        r#"
pub fn run_pipeline(x: i32) -> i32 {
    let parsed = parse_input(x);
    validate_score(parsed)
}

pub fn parse_input(x: i32) -> i32 {
    x + 1
}

pub fn validate_score(v: i32) -> i32 {
    v * 2
}
"#,
    )
    .expect("src/lib.rs");

    let out = tmp.path().join("out");
    fs::create_dir_all(&out).expect("out dir");
    let graph = out.join("graph");

    let mut child = Command::new(env!("CARGO_BIN_EXE_ai-architect-mcp-codebase"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn server");

    let mut stdin = child.stdin.take().expect("stdin");
    let mut stdout = BufReader::new(child.stdout.take().expect("stdout"));

    let analyzed = call_tool(
        &mut stdin,
        &mut stdout,
        1,
        "analyze_codebase",
        json!({
            "path": repo.to_string_lossy(),
            "output_dir": out.to_string_lossy(),
            "language": "rust",
            "lsp": false,
            "dependency_scope": "none"
        }),
    );
    assert_eq!(analyzed["status"], "ok", "analyze failed: {analyzed}");

    let args = json!({
        "graph_path": graph.to_string_lossy(),
        "intent": "Adjust `validate_score` handling in `run_pipeline`",
        "commit_sha": "abcdef0123456789",
        "max_bytes": 16384
    });
    let first = call_tool(
        &mut stdin,
        &mut stdout,
        2,
        "build_codebase_brief",
        args.clone(),
    );
    let second = call_tool(&mut stdin, &mut stdout, 3, "build_codebase_brief", args);

    drop(stdin);
    let status = child.wait().expect("wait child");
    assert!(status.success(), "server exited non-zero: {status}");

    assert_eq!(first["status"], "ok", "brief call failed: {first}");
    assert_eq!(first["schema_version"], "ai-architect.codebase-brief/1");
    assert_eq!(first["brief_sha256"], second["brief_sha256"]);
    assert_eq!(first["brief"], second["brief"]);
    assert!(first["brief_bytes"].as_u64().unwrap_or(u64::MAX) <= 16384);
    assert_eq!(
        first["brief"]["provenance"]["commit_sha"],
        "abcdef0123456789"
    );

    let matched = first["brief"]["focus"]["matched_symbols"]
        .as_array()
        .expect("matched_symbols array");
    assert!(
        matched.iter().any(|m| m["name"] == "validate_score"),
        "expected validate_score in matched_symbols: {matched:?}"
    );
}
