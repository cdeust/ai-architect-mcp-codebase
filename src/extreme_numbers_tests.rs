//! A caller chooses every number of a call. A panic ends the server for all its callers, so each number of each tool is
//! given values at the ends of what JSON holds, and must get an answer (ADR-0061).

use super::*;
use crate::test_support::TempDirExt;
use serde_json::Number;
use std::path::Path;

/// The paths of the numbers of a schema, those of its nested objects too.
fn numbers(schema: &Value) -> Vec<Vec<String>> {
    let mut found = Vec::new();
    for (name, of) in schema["properties"].as_object().into_iter().flatten() {
        match of["type"].as_str() {
            Some("integer" | "number") => found.push(vec![name.clone()]),
            Some("object") => found.extend(numbers(of).into_iter().map(|mut path| {
                path.insert(0, name.clone());
                path
            })),
            _ => {}
        }
    }
    found
}

fn extremes() -> Vec<Number> {
    let mut found: Vec<Number> = vec![0.into(), 1.into(), (-1).into(), i64::MIN.into()];
    found.extend([1 << 31, 1 << 32, 1 << 53, 1 << 63, u64::MAX].map(Number::from));
    found.extend([0.5, -1e300, 1e300].map(|it| Number::from_f64(it).expect("finite")));
    found
}

/// Arguments that a tool can work with, among those its schema has.
fn arguments_for(schema: &Value, dir: &Path) -> Value {
    let known = json!({
        "graph_path": dir.join("out/graph"), "path": dir.join("code"), "codebase_path": dir.join("code"),
        "output_dir": dir.join("other"), "query": "alpha", "qualified_name": "a.rs::alpha", "run_id": "run",
        "feature_description": "Make `alpha` faster",
    });
    let known = known.as_object().expect("an object").clone();
    let taken = |name: &String| schema["properties"].get(name).is_some();
    known.into_iter().filter(|(name, _)| taken(name)).collect()
}

#[test]
fn every_number_of_every_tool_gets_an_answer() {
    let dir = tempfile::tempdir().expect("a directory").keep_managed();
    std::fs::create_dir(dir.join("code")).expect("a folder");
    let text = "pub fn alpha() {}\npub fn beta() { alpha() }\n";
    std::fs::write(dir.join("code/a.rs"), text).expect("a file");
    let index = json!({ "path": dir.join("code"), "output_dir": dir.join("out") });
    let call = |tool: &str, arguments: &Value| {
        dispatch_tool(tool, arguments, ToolProfile::Full).expect("a tool of the list")
    };
    assert_eq!(call("analyze_codebase", &index)["status"], "ok");

    let mut asked = std::collections::BTreeSet::new();
    for tool in crate::tool_schemas::tools_list()["tools"]
        .as_array()
        .expect("tools")
    {
        let (name, schema) = (tool["name"].as_str().expect("a name"), &tool["inputSchema"]);
        for path in numbers(schema) {
            for value in extremes() {
                let mut arguments = arguments_for(schema, &dir);
                let at = path.iter().fold(&mut arguments, |at, name| &mut at[name]);
                *at = value.into();
                assert!(call(name, &arguments).is_object(), "{name} {arguments}");
            }
            asked.insert(format!("{name}.{}", path.join(".")));
        }
    }
    // The two that ended the server are among them.
    assert!(asked.contains("search_codebase.limit"), "{asked:?}");
}
