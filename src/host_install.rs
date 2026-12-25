// host_install — never-clobber MCP config merge for the top agent hosts (#59).
//
// Layer: shared/utility. Pure text→text merges (no filesystem, no process): given
// a host's EXISTING config file content (or `None` when absent) and our server
// spec, produce the new content to write — adding or updating ONLY our entry and
// preserving everything else. The CLI layer (`cli.rs`) does the I/O, detection,
// and flag handling; these functions are what the tests pin exactly.
//
// Never-clobber contract:
//   * A file we cannot parse is NEVER overwritten — we `Refuse` and the CLI
//     prints the exact entry to add by hand. This covers Zed's JSONC (comments +
//     trailing commas make it invalid strict JSON) and any hand-corrupted file.
//   * Other servers' entries are carried through untouched (deep-equal) — a JSON
//     reserialize preserves their VALUES; a TOML edit (toml_edit) preserves their
//     bytes, comments, and formatting.
//   * Re-running is idempotent: when our entry already equals the desired one we
//     return `NoChange`.
//
// Per-host dialects (verified against DeusData/codebase-memory-mcp src/cli/cli.c):
//   * Claude Code / Cursor / Gemini → JSON, entry under top-level `mcpServers`.
//   * VS Code                        → JSON, entry under `servers`, `type:"stdio"`.
//   * Zed                            → JSON(C), entry under `context_servers`.
//   * Codex                          → TOML, `[mcp_servers.<name>]`.

mod claude_hook;
mod codex_toml;
mod json_config;

pub use claude_hook::{merge_hook_install, merge_hook_uninstall, HOOK_MATCHER};
use codex_toml::{merge_install_toml, merge_uninstall_toml};
use json_config::{merge_install_json, merge_uninstall_json};

/// The MCP server entry to install (or the name to uninstall).
#[derive(Debug, Clone)]
pub struct ServerSpec {
    /// Server key, e.g. "ai-architect".
    pub name: String,
    /// Absolute path to the server binary.
    pub command: String,
    /// Launch args (usually empty — the binary serves MCP on stdio by default).
    pub args: Vec<String>,
}

/// The per-host config dialect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// JSON, entry under top-level `mcpServers` (Claude Code, Cursor, Gemini CLI).
    JsonMcpServers,
    /// JSON, entry under top-level `servers`, with `"type":"stdio"` (VS Code).
    JsonServersVscode,
    /// JSON, entry under top-level `context_servers` (Zed). JSONC → Refuse.
    JsonContextServersZed,
    /// TOML, `[mcp_servers.<name>]` (Codex), edited comment-preserving.
    TomlCodex,
}

impl Format {
    /// The top-level object key the entry lives under (JSON formats only).
    fn json_container(self) -> Option<&'static str> {
        match self {
            Format::JsonMcpServers => Some("mcpServers"),
            Format::JsonServersVscode => Some("servers"),
            Format::JsonContextServersZed => Some("context_servers"),
            Format::TomlCodex => None,
        }
    }
    fn is_json(self) -> bool {
        self.json_container().is_some()
    }
}

/// Outcome of a merge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeOutcome {
    /// New whole-file content to write.
    Write(String),
    /// Our entry is already present and identical — nothing to do (idempotent).
    NoChange,
    /// The file cannot be edited safely (unparseable / JSONC). The string is a
    /// human-readable reason + the exact entry to add by hand.
    Refuse(String),
}

/// Merges our server entry into `existing` (None = file absent) for `format`.
///
/// Postconditions: `Write(content)` carries the whole new file with only our
/// entry added/updated and every other entry preserved; `NoChange` means our
/// entry already equals the desired one; `Refuse(msg)` means the file could not
/// be parsed (never overwritten). Never panics.
pub fn merge_install(existing: Option<&str>, spec: &ServerSpec, format: Format) -> MergeOutcome {
    if format.is_json() {
        merge_install_json(existing, spec, format)
    } else {
        merge_install_toml(existing, spec)
    }
}

/// Removes our entry `name` from `existing` for `format`. `NoChange` when our
/// entry is absent; `Refuse` when the file cannot be parsed.
pub fn merge_uninstall(existing: &str, name: &str, format: Format) -> MergeOutcome {
    if format.is_json() {
        merge_uninstall_json(existing, name, format)
    } else {
        merge_uninstall_toml(existing, name)
    }
}

#[cfg(test)]
mod tests;
