// Regression for dy-wcet: analyze_codebase discarded IndexResult.coverage,
// unlike index_codebase. Exercise the public stdio contract, including a
// second full analysis so a stale sidecar cannot masquerade as fresh coverage.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_ai-architect-mcp-codebase");

/// A live MCP server subprocess, driven over its real JSON-RPC stdio wire —
/// no library-function shortcuts. Killed on drop so a panicking assertion
/// never leaks a hung process.
struct Server {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Server {
    fn spawn() -> Self {
        let mut child = Command::new(BIN)
            .args(["--profile", "full"])
            .env_remove("AP_PROFILE")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn ai-architect-mcp-codebase");
        let stdin = child.stdin.take().expect("child stdin");
        let stdout = BufReader::new(child.stdout.take().expect("child stdout"));
        Server {
            child,
            stdin,
            stdout,
        }
    }

    /// Sends one JSON-RPC request line and reads back exactly one response
    /// line (the server's stdio loop is one-request-per-line, source:
    /// `src/main.rs`'s `for line in handle.lines()` dispatch).
    fn request(&mut self, id: i64, method: &str, params: Value) -> Value {
        let req = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        writeln!(self.stdin, "{req}").expect("write request line");
        self.stdin.flush().expect("flush stdin");
        let mut line = String::new();
        self.stdout
            .read_line(&mut line)
            .expect("read response line");
        assert!(
            !line.is_empty(),
            "server closed stdout before responding to {method}"
        );
        serde_json::from_str(&line)
            .unwrap_or_else(|e| panic!("response line is not valid JSON ({e}): {line:?}"))
    }

    /// Calls an MCP tool and unwraps the double-encoded result: the
    /// JSON-RPC envelope's `result.content[0].text` is itself a JSON string
    /// (the tool's actual response), per `handle_tool_call` in `main.rs`.
    fn call_tool(&mut self, id: i64, name: &str, arguments: Value) -> Value {
        let resp = self.request(
            id,
            "tools/call",
            json!({"name": name, "arguments": arguments}),
        );
        let text = resp["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("tool response has no content[0].text: {resp:?}"));
        serde_json::from_str(text)
            .unwrap_or_else(|e| panic!("tool response text is not valid JSON ({e}): {text}"))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn analyze(
    server: &mut Server,
    repo: &std::path::Path,
    out: &std::path::Path,
    excluded: bool,
) -> Value {
    server.call_tool(
        1,
        "analyze_codebase",
        json!({
            "path": repo, "output_dir": out,
            "exclude_dirs": if excluded { vec!["secrets"] } else { vec![] },
            "dependency_scope": "none"
        }),
    )
}

fn missed(server: &mut Server, out: &std::path::Path) -> Value {
    server.call_tool(
        2,
        "query_graph",
        json!({
            "graph_path": out.join("graph"), "graph": "missed"
        }),
    )
}

#[test]
fn analyze_persists_and_refreshes_coverage_over_stdio() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let repo = tmp.path().join("repo");
    let out = tmp.path().join("out");
    std::fs::create_dir_all(repo.join("secrets")).unwrap();
    std::fs::write(repo.join("main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(repo.join("secrets/key.rs"), "fn key() {}\n").unwrap();
    let mut server = Server::spawn();
    let first = analyze(&mut server, &repo, &out, true);
    assert_eq!(first["status"], "ok", "{first}");
    let first_missed = missed(&mut server, &out);
    assert!(
        out.join("index_coverage.json").is_file(),
        "analyze must persist coverage"
    );
    assert_eq!(
        first["coverage"]["skipped"]["user_excluded_count"], 1,
        "{first}"
    );
    assert_eq!(
        first_missed["coverage"], first["coverage"],
        "{first_missed}"
    );
    let saved: Value =
        serde_json::from_slice(&std::fs::read(out.join("index_coverage.json")).unwrap()).unwrap();
    assert_eq!(
        saved["files"]["secrets"]["detail"], "user_excluded",
        "{saved}"
    );

    let second = analyze(&mut server, &repo, &out, false);
    assert_eq!(second["status"], "ok", "{second}");
    assert_eq!(second["coverage"]["skipped"]["count"], 0, "{second}");
    assert_eq!(missed(&mut server, &out)["coverage"], second["coverage"]);
    let refreshed: Value =
        serde_json::from_slice(&std::fs::read(out.join("index_coverage.json")).unwrap()).unwrap();
    assert!(
        refreshed["files"].as_object().unwrap().is_empty(),
        "{refreshed}"
    );
}

#[test]
fn analyze_flags_a_kani_harness_outside_cargo_targets_in_missed() {
    // Issue #284: a file the walker indexes but that sits outside every
    // compiled Cargo target (a Kani proof harness) must show up in
    // query_graph(graph="missed").coverage.outside_build_targets — the
    // regression this repo measured on DYResearch/dy-wcet
    // (tasks/plan-issues-282-283-284.md §3.1).
    let tmp = tempfile::tempdir().expect("temp dir");
    let repo = tmp.path().join("repo");
    let out = tmp.path().join("out");
    std::fs::create_dir_all(repo.join("src")).unwrap();
    std::fs::create_dir_all(repo.join("kani")).unwrap();
    std::fs::write(
        repo.join("Cargo.toml"),
        "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(repo.join("src/lib.rs"), "pub fn lib_fn() {}\n").unwrap();
    std::fs::write(
        repo.join("kani/h.rs"),
        "#[kani::proof]\nfn harness() {\n    let _ = lib_fn();\n}\n",
    )
    .unwrap();

    let mut server = Server::spawn();
    let response = analyze(&mut server, &repo, &out, false);
    assert_eq!(response["status"], "ok", "{response}");
    assert_eq!(
        response["coverage"]["outside_build_targets"]["count"], 1,
        "{response}"
    );
    assert_eq!(
        response["coverage"]["outside_build_targets"]["files"],
        json!(["kani/h.rs"]),
        "{response}"
    );

    let missed_response = missed(&mut server, &out);
    assert_eq!(
        missed_response["coverage"], response["coverage"],
        "{missed_response}"
    );
}

#[test]
fn analyze_flags_a_module_behind_a_default_disabled_feature_in_missed() {
    // Issue #291: `src/extra.rs` is inside the compiled `src/` target, so
    // outside_build_targets cannot see it; its `mod` is gated behind a
    // feature the default build leaves off. It must show up as feature_gated
    // on the analyze response and in query_graph(graph="missed").
    let tmp = tempfile::tempdir().expect("temp dir");
    let repo = tmp.path().join("repo");
    let out = tmp.path().join("out");
    std::fs::create_dir_all(repo.join("src")).unwrap();
    std::fs::write(
        repo.join("Cargo.toml"),
        "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
         [features]\nextra = []\n",
    )
    .unwrap();
    std::fs::write(
        repo.join("src/lib.rs"),
        "#[cfg(feature = \"extra\")]\npub mod extra;\n",
    )
    .unwrap();
    std::fs::write(
        repo.join("src/extra.rs"),
        "pub fn a() -> u64 { b() }\npub fn b() -> u64 { 1 }\n",
    )
    .unwrap();

    let mut server = Server::spawn();
    let response = analyze(&mut server, &repo, &out, false);
    assert_eq!(response["status"], "ok", "{response}");
    let bucket = &response["coverage"]["feature_gated"];
    assert_eq!(bucket["count"], 1, "{response}");
    assert_eq!(bucket["files"][0]["path"], "src/extra.rs", "{response}");
    assert!(
        bucket["files"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("#[cfg(feature = \"extra\")]"),
        "{response}"
    );
    assert_eq!(response["coverage"]["outside_build_targets"]["count"], 0);

    let missed_response = missed(&mut server, &out);
    assert_eq!(
        missed_response["coverage"], response["coverage"],
        "{missed_response}"
    );
}

#[test]
fn analyze_surfaces_a_coverage_save_failure_over_stdio() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let repo = tmp.path().join("repo");
    let out = tmp.path().join("out");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::write(repo.join("main.rs"), "fn main() {}\n").unwrap();
    // `coverage::save` now routes through `atomic_write` (exclusive randomized
    // temp filename), so there is no fixed `.tmp` path to squat. Planting a
    // directory at `index_coverage.json` deterministically blocks the sidecar
    // lifecycle even for a privileged test process (`forget_graph_sidecars`
    // refuses to proceed); the post-index `coverage: write` failure path is
    // pinned directly in `index_phase_tests::a_full_rebuild_that_fails_leaves_no_manifest_to_trust`.
    std::fs::create_dir_all(out.join("index_coverage.json")).unwrap();
    let response = analyze(&mut Server::spawn(), &repo, &out, false);
    assert_eq!(response["status"], "error", "{response}");
    assert!(
        response["message"]
            .as_str()
            .unwrap()
            .contains("index_coverage.json"),
        "{response}"
    );
}

fn callers(server: &mut Server, out: &std::path::Path, symbol: &str) -> Vec<String> {
    let impact = server.call_tool(
        3,
        "get_impact",
        json!({"graph_path": out.join("graph"), "qualified_name": symbol}),
    );
    assert_eq!(impact["status"], "ok", "{impact}");
    let mut names: Vec<_> = impact["callers"]
        .as_array()
        .expect("impact caller array")
        .iter()
        .map(|caller| {
            caller["qualified_name"]
                .as_str()
                .expect("caller name")
                .to_owned()
        })
        .collect();
    names.sort_unstable();
    names
}

#[test]
fn refreshed_resolver_moves_python_caller_like_a_fresh_analysis() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let repo = tmp.path().join("repo");
    let out = tmp.path().join("out");
    let fresh = tmp.path().join("fresh");
    std::fs::create_dir_all(repo.join("billing")).unwrap();
    std::fs::write(
        repo.join("billing/rates.py"),
        "def standard():\n    return 100\n\ndef reduced():\n    return 50\n",
    )
    .unwrap();
    // Keep the one-file edit below the production 40% full-rebuild threshold.
    std::fs::write(repo.join("report.py"), "def report():\n    return 0\n").unwrap();
    let invoice = repo.join("billing/invoice.py");
    std::fs::write(
        &invoice,
        "from billing.rates import standard\n\ndef total():\n    return standard()\n",
    )
    .unwrap();
    let mut server = Server::spawn();
    let original = analyze(&mut server, &repo, &out, false);
    assert_eq!(original["status"], "ok", "{original}");
    let standard = "billing/rates.py::standard";
    let reduced = "billing/rates.py::reduced";
    let total = "billing/invoice.py::total".to_owned();
    assert_eq!(callers(&mut server, &out, standard), vec![total.clone()]);
    assert!(callers(&mut server, &out, reduced).is_empty());

    std::fs::write(
        &invoice,
        "from billing.rates import reduced\n\ndef total():\n    return reduced()\n",
    )
    .unwrap();
    let incremental = analyze(&mut server, &repo, &out, false);
    assert_eq!(incremental["status"], "ok", "{incremental}");
    assert_eq!(incremental["index"]["mode"], "incremental", "{incremental}");
    assert_eq!(incremental["index"]["changed"], 1, "{incremental}");
    assert_eq!(incremental["index"]["files_reparsed"], 1, "{incremental}");
    let rebuilt = analyze(&mut server, &repo, &fresh, false);
    assert_eq!(rebuilt["status"], "ok", "{rebuilt}");
    assert_eq!(rebuilt["index"]["mode"], "full", "{rebuilt}");
    assert_ne!(incremental["cluster"]["reused"], true, "{incremental}");
    assert!(rebuilt["cluster"]["community_count"].as_u64().unwrap_or(0) > 0);
    for field in ["community_count", "process_count"] {
        assert_eq!(
            incremental["cluster"][field], rebuilt["cluster"][field],
            "{field}"
        );
    }
    for graph in [&out, &fresh] {
        assert!(callers(&mut server, graph, standard).is_empty());
        assert_eq!(callers(&mut server, graph, reduced), vec![total.clone()]);
    }
}

fn function_communities(server: &mut Server, out: &std::path::Path) -> Vec<Vec<String>> {
    let membership = server.call_tool(
        4,
        "query_graph",
        json!({
            "graph_path": out.join("graph"),
            "query": "MATCH (f:Function)-[:MemberOf_Function_Community]->(c:Community) RETURN c.id AS community, f.id AS member ORDER BY community, member"
        }),
    );
    assert_eq!(membership["status"], "ok", "{membership}");
    assert_eq!(membership["truncated"], false, "{membership}");
    let mut groups = std::collections::BTreeMap::<_, Vec<_>>::new();
    for row in membership["rows"].as_array().expect("membership rows") {
        groups
            .entry(row[0].as_str().expect("community ID"))
            .or_default()
            .push(row[1].as_str().expect("function ID").to_owned());
    }
    let mut partition: Vec<_> = groups.into_values().collect();
    partition.sort_unstable();
    partition
}

#[test]
fn refresh_matches_fresh_partition_when_stable_functions_change_groups() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let repo = tmp.path().join("repo");
    let out = tmp.path().join("out");
    let fresh = tmp.path().join("fresh");
    std::fs::create_dir(&repo).unwrap();
    for file in ["reports.py", "config.py"] {
        std::fs::write(repo.join(file), "def metadata():\n    return 0\n").unwrap();
    }
    let path = repo.join("pipeline.py");
    let source = |groups: [&[&str]; 2]| {
        let mut result = String::new();
        for group in groups {
            for name in group {
                result.push_str(&format!("def {name}():\n"));
                for other in group.iter().filter(|other| *other != name) {
                    result.push_str(&format!("    {other}()\n"));
                }
            }
        }
        result
    };
    std::fs::write(&path, source([&["a", "b", "c"], &["d", "e", "f"]])).unwrap();
    let mut server = Server::spawn();
    assert_eq!(analyze(&mut server, &repo, &out, false)["status"], "ok");
    let before = function_communities(&mut server, &out);
    // Give the edit a different length even on coarse-mtime filesystems.
    let mut edited = source([&["a", "b", "f"], &["d", "e", "c"]]);
    edited.push_str("# Updated pipeline groups.\n");
    std::fs::write(&path, edited).unwrap();
    let updated = analyze(&mut server, &repo, &out, false);
    assert_eq!(updated["index"]["mode"], "incremental", "{updated}");
    assert_eq!(updated["index"]["files_reparsed"], 1, "{updated}");
    assert_eq!(analyze(&mut server, &repo, &fresh, false)["status"], "ok");
    let after = function_communities(&mut server, &out);
    let reference = function_communities(&mut server, &fresh);
    let expected = |groups: [&[&str]; 2]| {
        let mut partition = vec![
            vec!["config.py::metadata".to_owned()],
            vec!["reports.py::metadata".to_owned()],
        ];
        for group in groups {
            partition.push(
                group
                    .iter()
                    .map(|name| format!("pipeline.py::{name}"))
                    .collect(),
            );
        }
        partition.sort_unstable();
        partition
    };
    assert_eq!(before, expected([&["a", "b", "c"], &["d", "e", "f"]]));
    assert_eq!(reference, expected([&["a", "b", "f"], &["c", "d", "e"]]));
    assert_ne!(before, reference);
    assert_eq!(after, reference);
}
