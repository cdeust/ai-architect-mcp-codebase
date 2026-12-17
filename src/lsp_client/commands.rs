// lsp_client::commands — which language server to run, and whether it is
// there.
//
// Split from `lsp_client` when that file crossed the §4.1 500-line cap. This
// is the security-critical half of the module's input handling: `lsp_command`
// is a caller-supplied MCP tool argument that reaches `Command::new`.

use std::env;
use std::path::Path;

// ---------------------------------------------------------------------------
// LSP command auto-detection
// ---------------------------------------------------------------------------

pub fn detect_lsp_command(language: &str) -> Option<(&'static str, &'static [&'static str])> {
    match language {
        "rust" => Some(("rust-analyzer", &[])),
        "python" => Some(("pyright-langserver", &["--stdio"])),
        "typescript" => Some(("typescript-language-server", &["--stdio"])),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// LSP command allowlist — security-critical.
//
// source: C3 fix — `lsp_command` is caller-controlled (MCP tool argument)
// and is passed to `Command::new`. Without an allowlist this is pure RCE:
// `lsp_command: "rm"` or `lsp_command: "/tmp/evil"` would execute anything.
//
// Only bare binary names from a fixed list may be used. No absolute paths
// (anything containing `/`), no relative paths with `..`, no shell metachars.
// ---------------------------------------------------------------------------

/// Names approved for caller-provided `lsp_command` overrides.
/// Callers may NOT pass absolute paths; they must rely on PATH lookup.
pub const LSP_COMMAND_ALLOWLIST: &[&str] = &[
    "rust-analyzer",
    "pyright",
    "pyright-langserver",
    "typescript-language-server",
];

/// Validates that `cmd` is an allowed bare binary name. Returns Err with
/// the reason code expected by callers on rejection.
pub fn validate_lsp_command(cmd: &str) -> Result<(), String> {
    if cmd.contains('/') || cmd.contains('\\') {
        return Err(format!(
            "lsp_command_not_allowed: path separators are forbidden (got {cmd:?})"
        ));
    }
    if !LSP_COMMAND_ALLOWLIST.contains(&cmd) {
        return Err(format!(
            "lsp_command_not_allowed: {cmd:?} not in allowlist {:?}",
            LSP_COMMAND_ALLOWLIST
        ));
    }
    Ok(())
}

/// Cross-platform executable lookup on `PATH` without spawning POSIX `which`
/// (`CB-08`: works on native Windows, macOS, and Linux).
pub fn is_command_available(command: &str) -> bool {
    if command.is_empty() || command.contains('/') || command.contains('\\') {
        return false;
    }
    let Some(path_var) = env::var_os("PATH") else {
        return false;
    };
    is_command_in_path_list(command, env::split_paths(&path_var))
}

fn is_command_in_path_list<I, P>(command: &str, dirs: I) -> bool
where
    I: IntoIterator<Item = P>,
    P: AsRef<Path>,
{
    for dir in dirs {
        let dir = dir.as_ref();
        if dir.as_os_str().is_empty() {
            continue;
        }
        #[cfg(windows)]
        {
            let exts: Vec<String> = env::var("PATHEXT")
                .unwrap_or_else(|_| ".EXE;.CMD;.BAT;.COM".to_string())
                .split(';')
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .collect();
            let direct = dir.join(command);
            if direct.is_file() {
                return true;
            }
            for ext in &exts {
                let cand = dir.join(format!("{command}{ext}"));
                if cand.is_file() {
                    return true;
                }
            }
        }
        #[cfg(not(windows))]
        {
            use std::os::unix::fs::PermissionsExt;
            let cand = dir.join(command);
            if let Ok(meta) = std::fs::metadata(&cand) {
                if meta.is_file() && (meta.permissions().mode() & 0o111 != 0) {
                    return true;
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn test_detect_lsp_command() {
        assert!(detect_lsp_command("rust").is_some());
        assert!(detect_lsp_command("python").is_some());
        assert!(detect_lsp_command("typescript").is_some());
        assert!(detect_lsp_command("cobol").is_none());
    }

    #[test]
    fn test_lsp_command_allowlist() {
        // source: C3 fix — only bare names from LSP_COMMAND_ALLOWLIST are OK.
        // Arbitrary binaries, absolute paths, and relative paths are rejected.

        // Rejected: bare command NOT in allowlist.
        let err = validate_lsp_command("rm").expect_err("rm must be rejected");
        assert!(err.contains("lsp_command_not_allowed"), "got: {err}");

        // Rejected: absolute path (contains '/').
        let err = validate_lsp_command("/tmp/evil").expect_err("absolute path must be rejected");
        assert!(err.contains("lsp_command_not_allowed"), "got: {err}");

        // Rejected: relative path with separator.
        let err = validate_lsp_command("./evil").expect_err("relative path must be rejected");
        assert!(err.contains("lsp_command_not_allowed"), "got: {err}");

        // Rejected: path with backslash (Windows-style).
        let err = validate_lsp_command("evil\\bin").expect_err("backslash path must be rejected");
        assert!(err.contains("lsp_command_not_allowed"), "got: {err}");

        // Accepted: allowlisted bare names.
        assert!(validate_lsp_command("rust-analyzer").is_ok());
        assert!(validate_lsp_command("pyright").is_ok());
        assert!(validate_lsp_command("pyright-langserver").is_ok());
        assert!(validate_lsp_command("typescript-language-server").is_ok());
    }

    #[test]
    fn test_is_command_in_path_list_finds_executable_without_which() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bin_path = tmp.path().join("fake-lsp-tool");
        fs::write(&bin_path, b"#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // Non-executable file must not be treated as available on Unix.
            fs::set_permissions(&bin_path, fs::Permissions::from_mode(0o644)).unwrap();
            assert!(!is_command_in_path_list("fake-lsp-tool", [tmp.path()]));
            fs::set_permissions(&bin_path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert!(is_command_in_path_list("fake-lsp-tool", [tmp.path()]));
        assert!(!is_command_in_path_list("missing-lsp-tool", [tmp.path()]));
        assert!(!is_command_available("/bin/sh"));
    }
}
