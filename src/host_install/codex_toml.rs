//! Codex, whose config is TOML: edited through toml_edit, which preserves comments and format.

use super::{MergeOutcome, ServerSpec};

pub(super) fn merge_install_toml(existing: Option<&str>, spec: &ServerSpec) -> MergeOutcome {
    use toml_edit::{Array, DocumentMut, Item, Value as TomlValue};
    let mut doc: DocumentMut = match existing {
        None => DocumentMut::new(),
        Some(text) if text.trim().is_empty() => DocumentMut::new(),
        Some(text) => match text.parse::<DocumentMut>() {
            Ok(d) => d,
            Err(_) => {
                return MergeOutcome::Refuse(format!(
                    "not editing in place: config.toml is not valid TOML. Add by hand:\n\
                     [mcp_servers.{}]\ncommand = {:?}\nargs = []",
                    spec.name, spec.command
                ))
            }
        },
    };

    // Desired args array.
    let mut args = Array::new();
    for a in &spec.args {
        args.push(a.as_str());
    }

    // Idempotence: if the existing entry already matches, no change.
    let already = doc
        .get("mcp_servers")
        .and_then(|m| m.get(&spec.name))
        .map(|entry| {
            let cmd_ok = entry
                .get("command")
                .and_then(|c| c.as_str())
                .map(|c| c == spec.command)
                .unwrap_or(false);
            let args_ok = entry
                .get("args")
                .and_then(|a| a.as_array())
                .map(|a| {
                    a.len() == spec.args.len()
                        && a.iter()
                            .zip(&spec.args)
                            .all(|(x, y)| x.as_str() == Some(y.as_str()))
                })
                .unwrap_or(spec.args.is_empty() && entry.get("args").is_none());
            cmd_ok && args_ok
        })
        .unwrap_or(false);
    if already {
        return MergeOutcome::NoChange;
    }

    // Ensure [mcp_servers] table exists (implicit so it prints as
    // `[mcp_servers.<name>]`), then set our sub-table.
    let servers = doc
        .entry("mcp_servers")
        .or_insert(Item::Table(toml_edit::Table::new()));
    if let Item::Table(t) = servers {
        t.set_implicit(true);
    }
    let mut entry = toml_edit::Table::new();
    entry.insert(
        "command",
        Item::Value(TomlValue::from(spec.command.as_str())),
    );
    entry.insert("args", Item::Value(TomlValue::Array(args)));
    doc["mcp_servers"][&spec.name] = Item::Table(entry);

    MergeOutcome::Write(doc.to_string())
}

pub(super) fn merge_uninstall_toml(existing: &str, name: &str) -> MergeOutcome {
    use toml_edit::DocumentMut;
    let mut doc: DocumentMut = match existing.parse::<DocumentMut>() {
        Ok(d) => d,
        Err(_) => {
            return MergeOutcome::Refuse(format!(
                "cannot parse config.toml to uninstall; remove [mcp_servers.{name}] by hand"
            ))
        }
    };
    let removed = doc
        .get_mut("mcp_servers")
        .and_then(|m| m.as_table_mut())
        .map(|t| t.remove(name).is_some())
        .unwrap_or(false);
    if !removed {
        return MergeOutcome::NoChange;
    }
    MergeOutcome::Write(doc.to_string())
}
