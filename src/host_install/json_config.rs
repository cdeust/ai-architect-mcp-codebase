//! The hosts whose config is JSON: Claude Code, Cursor, Gemini CLI, VS Code and Zed.

use super::{Format, MergeOutcome, ServerSpec};
use serde_json::{json, Value};

/// The desired JSON entry value for `spec` under `format`'s container.
fn desired_json_entry(spec: &ServerSpec, format: Format) -> Value {
    let mut obj = serde_json::Map::new();
    if format == Format::JsonServersVscode {
        // VS Code's mcp.json entries declare the transport explicitly.
        obj.insert("type".into(), json!("stdio"));
    }
    obj.insert("command".into(), json!(spec.command));
    obj.insert("args".into(), json!(spec.args));
    Value::Object(obj)
}

pub(super) fn merge_install_json(
    existing: Option<&str>,
    spec: &ServerSpec,
    format: Format,
) -> MergeOutcome {
    let container = format.json_container().expect("json format");
    let mut root: Value = match existing {
        None => json!({}),
        Some(text) if text.trim().is_empty() => json!({}),
        Some(text) => match serde_json::from_str::<Value>(text) {
            Ok(v @ Value::Object(_)) => v,
            Ok(_) => {
                return refuse_json(
                    container,
                    spec,
                    format,
                    "the config root is not a JSON object",
                )
            }
            Err(_) => return refuse_json(
                container,
                spec,
                format,
                "the file is not valid strict JSON (e.g. Zed JSONC with comments/trailing commas)",
            ),
        },
    };

    let desired = desired_json_entry(spec, format);
    let obj = root.as_object_mut().expect("root is object");
    let cont = obj
        .entry(container.to_string())
        .or_insert_with(|| json!({}));
    let cont_obj = match cont.as_object_mut() {
        Some(o) => o,
        None => {
            return refuse_json(
                container,
                spec,
                format,
                "the servers container is not an object",
            )
        }
    };
    if cont_obj.get(&spec.name) == Some(&desired) {
        return MergeOutcome::NoChange;
    }
    cont_obj.insert(spec.name.clone(), desired);
    MergeOutcome::Write(pretty_json(&root))
}

pub(super) fn merge_uninstall_json(existing: &str, name: &str, format: Format) -> MergeOutcome {
    let container = format.json_container().expect("json format");
    let mut root: Value = match serde_json::from_str::<Value>(existing) {
        Ok(v @ Value::Object(_)) => v,
        _ => {
            return MergeOutcome::Refuse(format!(
                "cannot parse the config to uninstall from; remove the '{name}' entry under \
                 '{container}' by hand"
            ))
        }
    };
    let removed = root
        .as_object_mut()
        .and_then(|o| o.get_mut(container))
        .and_then(|c| c.as_object_mut())
        .map(|c| c.remove(name).is_some())
        .unwrap_or(false);
    if !removed {
        return MergeOutcome::NoChange;
    }
    MergeOutcome::Write(pretty_json(&root))
}

fn refuse_json(container: &str, spec: &ServerSpec, format: Format, why: &str) -> MergeOutcome {
    let entry = desired_json_entry(spec, format);
    let snippet = pretty_json(&json!({ container: { &spec.name: entry } }));
    MergeOutcome::Refuse(format!(
        "not editing in place ({why}). Add this to the config by hand (merge into any existing \
         '{container}'):\n{snippet}"
    ))
}

pub(super) fn pretty_json(v: &Value) -> String {
    // Trailing newline: editors and git expect files to end with one.
    let mut s = serde_json::to_string_pretty(v).unwrap_or_else(|_| "{}".to_string());
    s.push('\n');
    s
}
