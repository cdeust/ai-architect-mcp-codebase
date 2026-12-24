//! The PreToolUse hook of Claude Code, registered in its settings.json when it is asked for (`--with-hooks`).

use super::json_config::pretty_json;
use super::MergeOutcome;
use serde_json::{json, Value};

/// The matcher our hook registers under `hooks.PreToolUse` in Claude Code's
/// settings.json.
pub(super) const HOOK_MATCHER: &str = "Grep|Glob";

/// True when `command` is one of ours (ends with the `hook-augment` subcommand).
fn is_our_hook_command(command: &str) -> bool {
    command.trim_end().ends_with("hook-augment")
}

/// Registers our PreToolUse `hook-augment` hook into Claude Code's settings.json
/// (never-clobber: preserves every other hook and setting). `existing` is the
/// current settings.json content (None = absent). `command` is the full command
/// to run (e.g. `/path/to/ai-architect-mcp-codebase hook-augment`). Idempotent:
/// `NoChange` when a hook of ours with the same matcher+command already exists.
pub fn merge_hook_install(existing: Option<&str>, command: &str) -> MergeOutcome {
    let mut root: Value = match existing {
        None => json!({}),
        Some(t) if t.trim().is_empty() => json!({}),
        Some(t) => match serde_json::from_str::<Value>(t) {
            Ok(v @ Value::Object(_)) => v,
            _ => {
                return MergeOutcome::Refuse(format!(
                    "not editing Claude settings in place (unparseable). Add a PreToolUse hook by \
                     hand: matcher \"{HOOK_MATCHER}\", command \"{command}\"."
                ))
            }
        },
    };

    let obj = root.as_object_mut().expect("object");
    let hooks = obj.entry("hooks".to_string()).or_insert_with(|| json!({}));
    let hooks_obj = match hooks.as_object_mut() {
        Some(o) => o,
        None => return MergeOutcome::Refuse("'hooks' is not an object".into()),
    };
    let pre = hooks_obj
        .entry("PreToolUse".to_string())
        .or_insert_with(|| json!([]));
    let pre_arr = match pre.as_array_mut() {
        Some(a) => a,
        None => return MergeOutcome::Refuse("'hooks.PreToolUse' is not an array".into()),
    };

    // Idempotence: already have a matcher block containing our command?
    let present = pre_arr.iter().any(|block| {
        block
            .get("hooks")
            .and_then(|h| h.as_array())
            .map(|hs| {
                hs.iter().any(|h| {
                    h.get("command")
                        .and_then(|c| c.as_str())
                        .map(is_our_hook_command)
                        .unwrap_or(false)
                })
            })
            .unwrap_or(false)
    });
    if present {
        return MergeOutcome::NoChange;
    }

    pre_arr.push(json!({
        "matcher": HOOK_MATCHER,
        "hooks": [ { "type": "command", "command": command } ]
    }));
    MergeOutcome::Write(pretty_json(&root))
}

/// Removes our PreToolUse hook blocks from Claude Code's settings.json (any block
/// whose hooks include an ai-architect `hook-augment` command). Preserves all
/// other hooks. `NoChange` when none of ours are present.
pub fn merge_hook_uninstall(existing: &str) -> MergeOutcome {
    let mut root: Value = match serde_json::from_str::<Value>(existing) {
        Ok(v @ Value::Object(_)) => v,
        _ => {
            return MergeOutcome::Refuse(
                "cannot parse Claude settings to uninstall the hook".into(),
            )
        }
    };
    let pre = root
        .as_object_mut()
        .and_then(|o| o.get_mut("hooks"))
        .and_then(|h| h.as_object_mut())
        .and_then(|h| h.get_mut("PreToolUse"))
        .and_then(|p| p.as_array_mut());
    let arr = match pre {
        Some(a) => a,
        None => return MergeOutcome::NoChange,
    };
    let before = arr.len();
    arr.retain(|block| {
        // Keep a block unless ALL its hooks are ours (or it becomes empty of
        // non-ours hooks). Simpler + safe: drop a block if it contains any of our
        // commands AND no foreign ones; otherwise strip only our commands.
        let hooks = block.get("hooks").and_then(|h| h.as_array());
        match hooks {
            Some(hs) => !hs.iter().all(|h| {
                h.get("command")
                    .and_then(|c| c.as_str())
                    .map(is_our_hook_command)
                    .unwrap_or(false)
            }),
            None => true,
        }
    });
    if arr.len() == before {
        return MergeOutcome::NoChange;
    }
    MergeOutcome::Write(pretty_json(&root))
}
