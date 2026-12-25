// git_diff::command — the `git diff` that is read: the refs that it accepts, and the one textual form that the parser
// reads.

use std::path::Path;
use std::process::Command;

/// Validates a git ref for safe use as a positional argument.
/// Rejects refs starting with `-` (which git would treat as an option flag)
/// and refs containing newlines or NUL bytes.
/// source: C2 fix — git CVE-2018-17456 class vulnerability prevention.
fn validate_git_ref(r: &str, field: &str) -> Result<(), String> {
    if r.is_empty() {
        return Err(format!("invalid_ref: {field} must not be empty"));
    }
    if r.starts_with('-') {
        return Err(format!(
            "invalid_ref: {field} must not start with '-' (got {r:?})"
        ));
    }
    if r.contains('\n') || r.contains('\0') {
        return Err(format!(
            "invalid_ref: {field} must not contain newline or NUL (got {r:?})"
        ));
    }
    Ok(())
}

/// `git diff base_ref..head_ref` in `codebase_path`, in the one textual form
/// the parser reads.
pub(super) fn git_diff_text(
    codebase_path: &Path,
    base_ref: &str,
    head_ref: &str,
) -> Result<String, String> {
    validate_git_ref(base_ref, "base_ref")?;
    validate_git_ref(head_ref, "head_ref")?;
    // The combined `base..head` string now starts with whatever base_ref
    // starts with (which validate_git_ref guarantees is NOT `-`).
    // The trailing `--` tells git no pathspecs follow, so an adversarial
    // head_ref cannot smuggle a path-based side effect either.
    // source: C2 fix — git-diff(1) synopsis `git diff [<commit>] [--] [<path>…]`.
    let output = Command::new("git")
        // Non-ASCII paths stay unquoted, so `+++ b/<path>` matches the File.
        .args(["-c", "core.quotePath=false"])
        .arg("diff")
        // The parser reads `a/`/`b/` paths and plain `+`/`-` lines: pin them
        // against `diff.noprefix`, `color.diff=always` and `diff.external`, under
        // which every file would be dropped (issue #446 review).
        // A textconv driver would shift the line numbers away from the
        // indexed file. Renames stay detected (`--find-renames`, whatever
        // `diff.renames` says): a pure rename is one hunk-less section that is
        // reported as a `lower-bound` reason, where `--no-renames` would print
        // the whole file twice, and a large renamed file would inflate the
        // buffered output (Codex security review of PR #482).
        .args([
            "--no-color",
            "--no-ext-diff",
            "--find-renames",
            "--no-textconv",
            "--src-prefix=a/",
            "--dst-prefix=b/",
        ])
        .arg(format!("{base_ref}..{head_ref}"))
        .arg("--")
        .current_dir(codebase_path)
        .output()
        .map_err(|e| format!("failed to run git diff: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git diff failed: {stderr}"));
    }

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
