use super::claude_hook::HOOK_MATCHER;
use super::*;
use serde_json::{json, Value};

fn spec() -> ServerSpec {
    ServerSpec {
        name: "ai-architect".into(),
        command: "/usr/local/bin/ai-architect-mcp-codebase".into(),
        args: vec![],
    }
}

#[test]
fn install_into_absent_json_creates_container() {
    let out = merge_install(None, &spec(), Format::JsonMcpServers);
    let content = match out {
        MergeOutcome::Write(c) => c,
        other => panic!("expected Write, got {other:?}"),
    };
    let v: Value = serde_json::from_str(&content).unwrap();
    assert_eq!(
        v["mcpServers"]["ai-architect"]["command"],
        json!(spec().command)
    );
    assert_eq!(v["mcpServers"]["ai-architect"]["args"], json!([]));
}

#[test]
fn install_preserves_other_servers() {
    let existing = r#"{"mcpServers":{"other":{"command":"/bin/other","args":["--x"]}}}"#;
    let out = merge_install(Some(existing), &spec(), Format::JsonMcpServers);
    let content = match out {
        MergeOutcome::Write(c) => c,
        other => panic!("expected Write, got {other:?}"),
    };
    let v: Value = serde_json::from_str(&content).unwrap();
    // The other server survives, deep-equal.
    assert_eq!(
        v["mcpServers"]["other"],
        json!({"command":"/bin/other","args":["--x"]})
    );
    // Ours is added.
    assert_eq!(
        v["mcpServers"]["ai-architect"]["command"],
        json!(spec().command)
    );
}

#[test]
fn install_is_idempotent() {
    let out1 = merge_install(None, &spec(), Format::JsonMcpServers);
    let content = match out1 {
        MergeOutcome::Write(c) => c,
        _ => panic!(),
    };
    let out2 = merge_install(Some(&content), &spec(), Format::JsonMcpServers);
    assert_eq!(
        out2,
        MergeOutcome::NoChange,
        "second install must be a no-op"
    );
}

#[test]
fn vscode_entry_declares_stdio_under_servers() {
    let out = merge_install(None, &spec(), Format::JsonServersVscode);
    let content = match out {
        MergeOutcome::Write(c) => c,
        _ => panic!(),
    };
    let v: Value = serde_json::from_str(&content).unwrap();
    assert_eq!(v["servers"]["ai-architect"]["type"], json!("stdio"));
}

#[test]
fn zed_jsonc_with_comments_is_refused_not_clobbered() {
    let jsonc = "{\n  // my Zed settings\n  \"theme\": \"dark\",\n  \"context_servers\": {}\n}";
    let out = merge_install(Some(jsonc), &spec(), Format::JsonContextServersZed);
    match out {
        MergeOutcome::Refuse(msg) => {
            assert!(
                msg.contains("context_servers"),
                "guidance must name the key"
            );
            assert!(
                msg.contains("ai-architect"),
                "guidance must include our entry"
            );
        }
        other => panic!("JSONC must be refused, got {other:?}"),
    }
}

#[test]
fn codex_toml_preserves_comments_and_other_servers() {
    let existing = "# my codex config\nmodel = \"gpt-5\"\n\n\
                        [mcp_servers.other]\ncommand = \"/bin/other\"\nargs = []\n";
    let out = merge_install(Some(existing), &spec(), Format::TomlCodex);
    let content = match out {
        MergeOutcome::Write(c) => c,
        other => panic!("expected Write, got {other:?}"),
    };
    // Comment + other server + our new table all present.
    assert!(
        content.contains("# my codex config"),
        "comment must survive"
    );
    assert!(
        content.contains("[mcp_servers.other]"),
        "other server must survive"
    );
    assert!(
        content.contains("[mcp_servers.ai-architect]"),
        "ours must be added"
    );
    assert!(content.contains(&format!("command = \"{}\"", spec().command)));
    // Idempotent.
    assert_eq!(
        merge_install(Some(&content), &spec(), Format::TomlCodex),
        MergeOutcome::NoChange
    );
}

#[test]
fn uninstall_removes_only_our_entry() {
    let existing = r#"{"mcpServers":{"other":{"command":"/bin/other","args":[]},"ai-architect":{"command":"/x","args":[]}}}"#;
    let out = merge_uninstall(existing, "ai-architect", Format::JsonMcpServers);
    let content = match out {
        MergeOutcome::Write(c) => c,
        other => panic!("expected Write, got {other:?}"),
    };
    let v: Value = serde_json::from_str(&content).unwrap();
    assert!(v["mcpServers"]["ai-architect"].is_null(), "ours removed");
    assert_eq!(
        v["mcpServers"]["other"]["command"],
        json!("/bin/other"),
        "other kept"
    );
}

#[test]
fn uninstall_absent_entry_is_no_change() {
    let existing = r#"{"mcpServers":{"other":{"command":"/bin/other","args":[]}}}"#;
    assert_eq!(
        merge_uninstall(existing, "ai-architect", Format::JsonMcpServers),
        MergeOutcome::NoChange
    );
}

#[test]
fn unparseable_json_is_refused_never_clobbered() {
    let out = merge_install(Some("{ this is not json"), &spec(), Format::JsonMcpServers);
    assert!(
        matches!(out, MergeOutcome::Refuse(_)),
        "must refuse, not overwrite"
    );
}

#[test]
fn hook_install_adds_block_and_preserves_other_hooks() {
    let existing = r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"/other/thing"}]}]}}"#;
    let out = merge_hook_install(Some(existing), "/bin/ap hook-augment");
    let content = match out {
        MergeOutcome::Write(c) => c,
        other => panic!("expected Write, got {other:?}"),
    };
    let v: Value = serde_json::from_str(&content).unwrap();
    let arr = v["hooks"]["PreToolUse"].as_array().unwrap();
    // The pre-existing Bash hook survives.
    assert!(arr.iter().any(|b| b["matcher"] == "Bash"));
    // Ours is added with the Grep|Glob matcher.
    assert!(arr.iter().any(|b| b["matcher"] == HOOK_MATCHER
        && b["hooks"][0]["command"] == json!("/bin/ap hook-augment")));
    // Idempotent.
    assert_eq!(
        merge_hook_install(Some(&content), "/bin/ap hook-augment"),
        MergeOutcome::NoChange
    );
}

#[test]
fn hook_uninstall_removes_only_ours() {
    let existing = r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"/other"}]},{"matcher":"Grep|Glob","hooks":[{"type":"command","command":"/bin/ap hook-augment"}]}]}}"#;
    let out = merge_hook_uninstall(existing);
    let content = match out {
        MergeOutcome::Write(c) => c,
        other => panic!("expected Write, got {other:?}"),
    };
    let v: Value = serde_json::from_str(&content).unwrap();
    let arr = v["hooks"]["PreToolUse"].as_array().unwrap();
    assert_eq!(arr.len(), 1, "only the Bash hook remains");
    assert_eq!(arr[0]["matcher"], json!("Bash"));
}
