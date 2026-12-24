// held_graph_tools_tests: issue #363. Which tools can return the handle
// refusal of #352 is measured, not kept by hand: a real graph is indexed, a
// running request's cached handle is held on it, and every tool that takes a
// graph is called through the dispatch table. A tool that answers with the
// refusal code must be listed in `HELD_GRAPH_TOOLS` (and so document it), and
// a listed tool must answer with it.

use crate::graph_cache::open_cached;
use crate::graph_store::{held::FIRST_RELEASE, GraphStore};
use crate::tool_profile::ToolProfile;
use crate::tool_schemas::HELD_GRAPH_TOOLS;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Functions of the fixture that differ by their name alone.
const ALIKE: [&str; 4] = ["f", "f_two", "f_three", "f_four"];

fn fixture(root: &Path) {
    std::fs::create_dir_all(root.join("src")).expect("src dir");
    std::fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"fx363\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .expect("manifest");
    let callers = ALIKE.map(|name| format!("pub fn {name}() -> u32 {{\n    g()\n}}\n"));
    let others = "pub enum Of {\n    A,\n    B,\n}\n\nfn kept_in() {}\n\n#[test]\nfn runs() {}\n";
    let lib = format!(
        "{}pub fn g() -> u32 {{\n    1\n}}\n\n{others}",
        callers.concat()
    );
    std::fs::write(root.join("src/lib.rs"), lib).expect("lib");
    for args in [
        vec!["init", "-q"],
        vec!["add", "."],
        vec![
            "-c",
            "user.email=t@t",
            "-c",
            "user.name=t",
            "commit",
            "-qm",
            "init",
        ],
        vec![
            "-c",
            "user.email=t@t",
            "-c",
            "user.name=t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "second",
        ],
    ] {
        let ok = std::process::Command::new("git")
            .args(&args)
            .current_dir(root)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        assert!(ok, "git {args:?} failed in the fixture");
    }
}

/// The fixture's paths: the crate, the output dir of the probed graph, that
/// graph, and a second graph for the two-graph tool.
struct Paths {
    code: PathBuf,
    out: PathBuf,
    graph: PathBuf,
    other: PathBuf,
}

/// Arguments that let each graph tool reach the point where it opens the
/// graph, about the function `of`. A tool is probed only if it takes a graph.
fn probe_args(name: &str, p: &Paths, of: &str) -> Option<Value> {
    let other = &p.other;
    let (code, out, graph) = (
        p.code.to_string_lossy(),
        p.out.to_string_lossy(),
        p.graph.to_string_lossy(),
    );
    let symbol = &format!("src/lib.rs::{of}");
    Some(match name {
        "index_codebase" => json!({ "path": code, "output_dir": out, "language": "rust" }),
        "analyze_codebase" => json!({ "path": code, "output_dir": out, "language": "rust",
            "lsp": false, "dependency_scope": "none" }),
        "index_status"
        | "resolve_graph"
        | "cluster_graph"
        | "get_processes"
        | "export_wiki_skeleton"
        | "build_codebase_brief" => {
            json!({ "graph_path": graph })
        }
        "detect_changes" => json!({ "graph_path": graph, "codebase_path": code }),
        "query_graph" => {
            json!({ "graph_path": graph, "query": "MATCH (n:Function) RETURN count(n)" })
        }
        "get_symbol" | "get_impact" | "get_context" => {
            json!({ "graph_path": graph, "qualified_name": symbol })
        }
        "search_codebase" => json!({ "graph_path": graph, "query": of }),
        "ingest_traces" => json!({ "graph_path": graph, "traces": [] }),
        "index_history" => json!({ "graph_path": graph, "codebase_path": code }),
        "lsp_resolve" => json!({ "graph_path": graph, "codebase_path": code, "language": "rust" }),
        "prepare_prd_input" => json!({ "graph_path": graph, "output_dir": out,
            "feature_description": format!("change {of}") }),
        "validate_prd_against_graph" => {
            let prd = Path::new(&*out).join("prd.md");
            std::fs::write(&prd, format!("# PRD\n\nTouches `{symbol}`.\n")).expect("prd");
            json!({ "graph_path": graph, "prd_path": prd.to_string_lossy() })
        }
        "check_security_gates" => json!({ "graph_path": graph, "changed_symbols": [symbol] }),
        "check_doc_claims" => {
            std::fs::write(
                Path::new(&*code).join("README.md"),
                format!("Calls `{of}`.\n"),
            )
            .expect("readme");
            json!({ "graph_path": graph, "repo_root": code, "claims": [{
                "text": format!("`{of}`"), "file": "README.md", "line": 1, "kind": "symbol_exists",
                "subject": symbol }] })
        }
        "verify_semantic_diff" => json!({ "before_graph_path": graph,
            "after_graph_path": other.to_string_lossy() }),
        "verify_codebase_changes" => json!({ "before_graph_path": graph,
            "after_graph_path": other.to_string_lossy(), "codebase_path": code }),
        _ => return None,
    })
}

/// A tool takes a graph when its input schema names one (`graph_path` or a
/// `*_graph_path`), or builds one (`path` plus `output_dir`). Derived from the
/// registry so a new graph tool cannot be skipped silently.
fn takes_a_graph(tool: &Value) -> bool {
    let Some(props) = tool["inputSchema"]["properties"].as_object() else {
        return false;
    };
    props
        .keys()
        .any(|k| k == "graph_path" || k.ends_with("_graph_path"))
        || (props.contains_key("path") && props.contains_key("output_dir"))
}

fn refused(response: &Value) -> bool {
    let text = response.to_string();
    text.contains("graph_handle_in_use") || text.contains("graph_cache_busy")
}

/// Two indexed copies of the fixture crate: the probed graph and a second one
/// for the two-graph tool. The temp dir must outlive the paths.
fn indexed_fixture(tmp: &Path) -> Paths {
    let (code, out, other_out) = (tmp.join("code"), tmp.join("out"), tmp.join("other"));
    fixture(&code);
    for dir in [&out, &other_out] {
        let response = crate::dispatch_tool(
            "index_codebase",
            &json!({ "path": code.to_string_lossy(), "output_dir": dir.to_string_lossy(),
                "language": "rust" }),
            ToolProfile::Full,
        )
        .expect("index_codebase is registered");
        assert_eq!(response["status"], "ok", "{response}");
    }
    Paths {
        graph: out.join("graph"),
        other: other_out.join("graph"),
        code,
        out,
    }
}

/// The registry's graph tools, by name.
fn graph_tools() -> Vec<String> {
    let tools = crate::tool_schemas::tools_list();
    let names: Vec<String> = tools["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .filter(|t| takes_a_graph(t))
        .filter_map(|t| t["name"].as_str().map(str::to_string))
        .collect();
    assert!(
        names.len() >= 18,
        "the registry filter lost graph tools: {names:?}"
    );
    names
}

#[test]
fn the_tools_that_document_the_refusal_are_the_tools_that_return_it() {
    let tmp = tempfile::tempdir().expect("tmp");
    let paths = indexed_fixture(tmp.path());
    let mut returns_it = Vec::new();
    for name in graph_tools() {
        let args = probe_args(&name, &paths, "f").unwrap_or_else(|| {
            panic!("{name} takes a graph but has no probe arguments: add them to probe_args")
        });
        let held = open_cached(&paths.graph).expect("cached open");
        let response = crate::dispatch_tool(&name, &args, ToolProfile::Full).expect("registered");
        drop(held);
        if refused(&response) {
            returns_it.push(name);
            continue;
        }
        // A probe that failed for another reason says nothing: its arguments
        // must reach the point where the tool opens the graph.
        assert_eq!(
            response["status"], "ok",
            "{name} did not reach the graph: {response}"
        );
    }
    let mut listed: Vec<String> = HELD_GRAPH_TOOLS
        .iter()
        .map(|(s, _)| s.to_string())
        .collect();
    returns_it.sort();
    listed.sort();
    assert_eq!(returns_it, listed, "measured refusals vs HELD_GRAPH_TOOLS");
}

/// The graph tools that only read.
fn readers() -> Vec<String> {
    let writes = |name: &String| HELD_GRAPH_TOOLS.iter().any(|(tool, _)| tool == name);
    graph_tools().into_iter().filter(|it| !writes(it)).collect()
}

/// The process keeps an open graph, and a graph keeps the statements that it prepared. A statement that spelled the name
/// that a caller asked for was one more to keep for each name, for as long as the server ran.
#[test]
fn a_graph_keeps_no_more_statements_however_many_names_are_asked_for() {
    let tmp = tempfile::tempdir().expect("tmp");
    let paths = indexed_fixture(tmp.path());
    let readers = readers();
    let kept_after = |of: &str| {
        for name in &readers {
            let args = probe_args(name, &paths, of).expect("probe arguments");
            let response =
                crate::dispatch_tool(name, &args, ToolProfile::Full).expect("registered");
            assert_eq!(response["status"], "ok", "{name}: {response}");
        }
        open_cached(&paths.graph).expect("open").statements_kept()
    };
    let kept = ALIKE.map(kept_after);
    assert!(kept[0] > 0, "no reader prepared a statement");
    assert_eq!(kept, [kept[0]; ALIKE.len()], "{readers:?}");
}

/// Takes from `graph` the tables and the columns that release 0.0.1 did not have.
fn as_the_first_release_wrote_it(graph: &Path) {
    let lines = FIRST_RELEASE.lines().filter(|line| !line.starts_with('#'));
    let first: HashMap<&str, Vec<&str>> = lines
        .map(|line| line.split_once('\t').expect("a table and its columns"))
        .map(|(table, columns)| (table, columns.split_whitespace().collect()))
        .collect();
    let store = GraphStore::open_or_create(graph).expect("open");
    let run = |cypher: String| store.execute_query(&cypher).expect("a schema change").rows;
    let tables = run("CALL show_tables() RETURN name, type".to_string());
    for kind in ["REL", "NODE"] {
        for table in tables.iter().filter(|it| it[1] == kind).map(|it| &it[0]) {
            let Some(columns) = first.get(table.as_str()) else {
                run(format!("DROP TABLE {table}"));
                continue;
            };
            for row in run(format!("CALL table_info('{table}') RETURN name")) {
                if !columns.contains(&row[0].as_str()) {
                    run(format!("ALTER TABLE {table} DROP {}", row[0]));
                }
            }
        }
    }
}

/// A graph is read with what it has: it can come from any release.
#[test]
fn every_reader_answers_about_a_graph_of_the_first_release() {
    let tmp = tempfile::tempdir().expect("tmp");
    let paths = indexed_fixture(tmp.path());
    let ask = |name: &str, args: &Value| {
        crate::dispatch_tool(name, args, ToolProfile::Full).expect("registered")
    };
    // One claim of each kind, on what the fixture has, on what it lacks and with a wrong number.
    let claims = [
        ("symbol_exists", "src/lib.rs::f", ""),
        ("symbol_exists", "src/lib.rs::gone", ""),
        ("module_exists", "src/lib.rs::gone", ""),
        ("file_exists", "src/lib.rs", ""),
        ("is_public", "src/lib.rs::f", ""),
        ("is_public", "src/lib.rs::kept_in", ""),
        ("test_count", "src/lib.rs", "1"),
        ("proof_count", "src/lib.rs", "3"),
        ("enum_variant_count", "src/lib.rs::Of", "2"),
        ("enum_variant_count", "src/lib.rs::Of", "3"),
    ];
    let mut line = 0;
    let of_claim = |(kind, subject, expected): (&str, &str, &str)| {
        line += 1;
        json!({ "text": subject, "file": "README.md", "line": line, "kind": kind,
            "subject": subject, "expected": expected })
    };
    let readme = claims.map(|(_, subject, _)| subject).join("\n");
    let claims = claims.map(of_claim);
    let of_claims = json!({ "graph_path": paths.graph, "repo_root": paths.code,
        "claims": claims, "detail": "full" });
    let of_impact = probe_args("get_impact", &paths, "g").expect("probe arguments");
    let judged = || {
        std::fs::write(paths.code.join("README.md"), &readme).expect("readme");
        let checked = ask("check_doc_claims", &of_claims);
        let of = |it: &Value| (it["kind"].to_string(), it["verdict"].to_string());
        let verdicts: Vec<_> = checked["rows"]
            .as_array()
            .expect("rows")
            .iter()
            .map(of)
            .collect();
        (
            verdicts,
            ask("get_impact", &of_impact)["unresolved_callsites_naming_target"]
                .as_u64()
                .expect("a count"),
        )
    };
    let resolved = ask("resolve_graph", &json!({ "graph_path": paths.graph }));
    assert_eq!(resolved["status"], "ok", "{resolved}");
    let (fresh, open_of_fresh) = judged();
    for graph in [&paths.graph, &paths.other] {
        as_the_first_release_wrote_it(graph);
    }
    for name in readers() {
        let answer = ask(
            &name,
            &probe_args(&name, &paths, "f").expect("probe arguments"),
        );
        if ["verify_semantic_diff", "verify_codebase_changes"].contains(&name.as_str()) {
            // What a later resolver finds is no change of the code: the graph has to be indexed again.
            let said = answer["message"].as_str().expect("a message");
            assert!(said.contains("re-index it"), "{answer}");
            continue;
        }
        assert_eq!(answer["status"], "ok", "{name}: {answer}");
    }
    let (old, open_of_old) = judged();
    // The first release did not record that a call is resolved: each may have a caller that the graph does not show.
    assert_eq!((open_of_fresh, open_of_old), (0, ALIKE.len() as u64));
    assert_eq!(fresh.len(), line);
    for (fresh, old) in fresh.iter().zip(&old) {
        assert!(
            old == fresh || old.1.contains("not_verifiable"),
            "{fresh:?} became {old:?}"
        );
    }
}
