// What `get_impact` says over the protocol of how often such an answer was right (ADR-0072).

use crate::common::TempDirExt;
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_ai-architect-mcp-codebase");
const JAVA: &str = "package p;
class Till {
  int pay(int sum) { return round(sum); }
  private int round(int sum) { return sum; }
  @org.lib.Scheduled void close() { }
}
";

/// The answers of one server, which ends with its input.
fn answers(calls: &[(&str, Value)]) -> Vec<Value> {
    let mut server = Command::new(BIN)
        .args(["--profile", "full"])
        .env_remove("AP_PROFILE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("the server starts");
    let mut asked = server.stdin.take().expect("its input");
    for (id, (name, arguments)) in calls.iter().enumerate() {
        let params = json!({"name": name, "arguments": arguments});
        let call = json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": params});
        writeln!(asked, "{call}").expect("the server reads");
    }
    drop(asked);
    let lines = BufReader::new(server.stdout.take().expect("its output")).lines();
    let read = |line: std::io::Result<String>| {
        let line: Value = serde_json::from_str(&line.expect("a line")).expect("a response");
        let text = line["result"]["content"][0]["text"].as_str();
        serde_json::from_str(text.expect("a text")).expect("an answer")
    };
    let found = lines.map(read).collect();
    server.wait().expect("the server ends");
    found
}

#[test]
fn an_answer_says_how_often_its_like_was_right() {
    let work = tempfile::tempdir().expect("a directory").keep_managed();
    let (repo, out) = (work.path().join("repo"), work.path().join("out"));
    fs::create_dir_all(&repo).expect("a directory");
    fs::write(repo.join("Till.java"), JAVA).expect("a source");
    fs::write(repo.join("till.py"), "def pay():\n    return 1\n").expect("a source");
    let graph = out.join("graph");
    let impact = |name: &str| {
        let asked = json!({"graph_path": graph, "qualified_name": name});
        ("get_impact", asked)
    };
    let whole = json!({"path": repo, "output_dir": out, "dependency_scope": "none"});
    let found = answers(&[
        ("analyze_codebase", whole),
        impact("Till.java::Till::round"),
        impact("Till.java::Till::close"),
        impact("Till.java::Till"),
        impact("till.py::pay"),
    ]);
    let [_, private, scheduled, class, python] = &found[..] else {
        panic!("{found:?}");
    };
    for (answer, label) in [(private, "no-known-gap"), (scheduled, "lower-bound")] {
        assert_eq!(answer["epistemic"], label, "{answer}");
        let given = &answer["completeness_probability"];
        let value = given["value"].as_f64().expect("a measured share");
        let least = given["at_least_95"].as_f64().expect("its lower bound");
        assert!(0.0 < least && least <= value && value < 1.0, "{given}");
        assert!(given["judged"].as_u64() > Some(10_000), "{given}");
    }
    for answer in [class, python] {
        let given = &answer["completeness_probability"];
        assert!(
            given["value"].is_null() && given["reason"].is_string(),
            "{given}"
        );
    }
}
