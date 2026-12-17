//! End-to-end stdio verification of `verify_codebase_changes` (`codebase_verify_v1`):
//! builds two snapshots (`before` and `after`) via `analyze_codebase` over stdio,
//! calls `verify_codebase_changes`, and verifies deterministic verdict & SHA-256.

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

fn sha256_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(64);
    for b in Sha256::digest(bytes) {
        use std::fmt::Write as _;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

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
fn verify_codebase_changes_answers_deterministically_over_stdio() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let before_repo = tmp.path().join("before_repo");
    let after_repo = tmp.path().join("after_repo");
    fs::create_dir_all(before_repo.join("src")).expect("before src");
    fs::create_dir_all(after_repo.join("src")).expect("after src");

    let cargo = "[package]\nname = \"verify_fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";
    fs::write(before_repo.join("Cargo.toml"), cargo).expect("before Cargo.toml");
    fs::write(after_repo.join("Cargo.toml"), cargo).expect("after Cargo.toml");
    fs::write(
        before_repo.join("src/lib.rs"),
        "pub fn main_entry(x: i32) -> i32 { x + 1 }\n",
    )
    .expect("before lib.rs");
    fs::write(
        after_repo.join("src/lib.rs"),
        "pub fn main_entry(x: i32) -> i32 { x + 2 }\nfn unused_private_fn(y: i32) -> i32 { y * 3 }\n",
    )
    .expect("after lib.rs");

    let state_dir = tmp.path().join("ro_state");
    let before_out = state_dir.join("before_out");
    let after_out = state_dir.join("after_out");
    fs::create_dir_all(&before_out).expect("before_out");
    fs::create_dir_all(&after_out).expect("after_out");

    let mut child = Command::new(env!("CARGO_BIN_EXE_ai-architect-mcp-codebase"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn server");

    let mut stdin = child.stdin.take().expect("stdin");
    let mut stdout = BufReader::new(child.stdout.take().expect("stdout"));

    let b = call_tool(
        &mut stdin,
        &mut stdout,
        1,
        "analyze_codebase",
        json!({
            "path": before_repo.to_string_lossy(),
            "output_dir": before_out.to_string_lossy(),
            "language": "rust",
            "lsp": false,
            "dependency_scope": "none"
        }),
    );
    assert_eq!(b["status"], "ok", "before analyze failed: {b}");

    let a = call_tool(
        &mut stdin,
        &mut stdout,
        2,
        "analyze_codebase",
        json!({
            "path": after_repo.to_string_lossy(),
            "output_dir": after_out.to_string_lossy(),
            "language": "rust",
            "lsp": false,
            "dependency_scope": "none"
        }),
    );
    assert_eq!(a["status"], "ok", "after analyze failed: {a}");

    let diff = "\
diff --git a/src/lib.rs b/src/lib.rs
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -1 +1,2 @@
-pub fn main_entry(x: i32) -> i32 { x + 1 }
+pub fn main_entry(x: i32) -> i32 { x + 2 }
+fn unused_private_fn(y: i32) -> i32 { y * 3 }
";
    let args = json!({
        "before_graph_path": before_out.join("graph").to_string_lossy(),
        "after_graph_path": after_out.join("graph").to_string_lossy(),
        "codebase_path": after_repo.to_string_lossy(),
        "diff": diff
    });
    let first = call_tool(
        &mut stdin,
        &mut stdout,
        3,
        "verify_codebase_changes",
        args.clone(),
    );
    let second = call_tool(&mut stdin, &mut stdout, 4, "verify_codebase_changes", args);

    drop(stdin);
    let status = child.wait().expect("wait child");
    assert!(status.success(), "server exited non-zero: {status}");

    assert_eq!(first["status"], "ok", "verify failed: {first}");
    assert_eq!(first["schema_version"], "ai-architect.codebase-verify/1");
    assert_eq!(first["verdict"], "simplify_recommended");
    assert_eq!(first["verify_sha256"], second["verify_sha256"]);
    assert_eq!(first["report"], second["report"]);
    let recomputed = sha256_hex(
        serde_json::to_string(&first["report"])
            .expect("serialize report")
            .as_bytes(),
    );
    assert_eq!(
        first["verify_sha256"].as_str(),
        Some(recomputed.as_str()),
        "verify_sha256 must match sha256(serde_json::to_string(&report))"
    );
    let dead = first["report"]["simplification"]["dead_symbols"]
        .as_array()
        .expect("dead_symbols array");
    assert!(
        dead.iter().any(|d| d["name"] == "unused_private_fn"),
        "expected unused_private_fn in dead_symbols: {dead:?}"
    );

    // Run a second isolated server strictly under --read-only-repo --state-dir
    // (with both graphs confined inside state_dir and repos outside it) and
    // confirm verify_codebase_changes works read-only and rejects relative paths.
    let mut ro_child = Command::new(env!("CARGO_BIN_EXE_ai-architect-mcp-codebase"))
        .arg("--read-only-repo")
        .arg("--state-dir")
        .arg(&state_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn ro server");
    let mut ro_in = ro_child.stdin.take().expect("ro stdin");
    let mut ro_out = BufReader::new(ro_child.stdout.take().expect("ro stdout"));

    let ro_resp = call_tool(
        &mut ro_in,
        &mut ro_out,
        1,
        "verify_codebase_changes",
        json!({
            "before_graph_path": before_out.join("graph").to_string_lossy(),
            "after_graph_path": after_out.join("graph").to_string_lossy(),
            "codebase_path": after_repo.to_string_lossy(),
            "diff": diff
        }),
    );
    assert_eq!(
        ro_resp["status"], "ok",
        "read-only verify failed: {ro_resp}"
    );
    assert_eq!(ro_resp["verify_sha256"], first["verify_sha256"]);

    let bad_rel = call_tool(
        &mut ro_in,
        &mut ro_out,
        2,
        "verify_codebase_changes",
        json!({
            "before_graph_path": "relative/graph",
            "after_graph_path": after_out.join("graph").to_string_lossy(),
            "codebase_path": after_repo.to_string_lossy()
        }),
    );
    assert_eq!(bad_rel["status"], "error", "relative path must fail closed");

    drop(ro_in);
    let ro_status = ro_child.wait().expect("wait ro child");
    assert!(
        ro_status.success(),
        "ro server exited non-zero: {ro_status}"
    );
}
