//! Process-wide runtime boundary policy for host-driven execution (e.g.
//! `architect-os` under `srt`).
//!
//! Resolved once at startup from CLI flags (`--read-only-repo`,
//! `--state-dir <abs_dir>`):
//! - `--read-only-repo`: forbids any write or git-config mutation inside the
//!   target repository (`migrate_legacy_dir`, `export_artifact`, `.gitattributes`,
//!   `git config`).
//! - `--state-dir <abs_dir>`: confines every write (graphs, sidecars, search
//!   indices, wiki skeletons, reports, run artifacts) strictly inside the
//!   canonicalized `<abs_dir>`, rejecting symlinks and paths outside it.
//!
//! Single-threaded process invariant (`tests/single_thread_graph_handles.rs`):
//! stored in a `thread_local!` `RefCell` initialized once before `serve_stdio`.
//! Layer: shared/common (`std` only).

use std::cell::RefCell;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

/// CLI flag forbidding any mutation inside target repositories.
pub const READ_ONLY_REPO_FLAG: &str = "--read-only-repo";

/// CLI flag confining all server writes inside one private state directory.
pub const STATE_DIR_FLAG: &str = "--state-dir";
const STATE_DIR_FLAG_EQ: &str = "--state-dir=";

/// System roots that must never serve as a graph output directory, state dir,
/// or freshness root. Checked in both literal and platform-canonical forms
/// (on macOS `/etc` -> `/private/etc`, `/tmp` -> `/private/tmp`, `/var` -> `/private/var`).
pub const FORBIDDEN_SYSTEM_ROOTS: &[&str] = &[
    "/", "/Users", "/home", "/root", "/tmp", "/var", "/etc", "/usr", "/bin", "/sbin", "/dev",
    "/opt", "/System", "/Library",
];

/// Returns literal and canonical forms of [`FORBIDDEN_SYSTEM_ROOTS`], resolved once.
pub fn forbidden_roots() -> &'static [PathBuf] {
    static ROOTS: OnceLock<Vec<PathBuf>> = OnceLock::new();
    ROOTS.get_or_init(|| {
        let mut roots = Vec::new();
        for entry in FORBIDDEN_SYSTEM_ROOTS {
            let literal = PathBuf::from(entry);
            if let Ok(canonical) = fs::canonicalize(&literal) {
                if canonical != literal {
                    roots.push(canonical);
                }
            }
            roots.push(literal);
        }
        roots
    })
}

/// Rejects any path containing `..` (`ParentDir`) or `.` (`CurDir`), or not absolute.
/// Inspects both raw path segments and `Path::components()` because `Path::components()`
/// normalizes away interior `.` segments on absolute paths.
pub fn validate_clean_absolute(path: &Path, label: &str) -> Result<(), String> {
    if !path.is_absolute() {
        return Err(format!("{label}: must be absolute (got {:?})", path));
    }
    if let Some(raw) = path.to_str() {
        if raw.split(['/', '\\']).any(|seg| seg == "." || seg == "..") {
            return Err(format!(
                "{label}: must not contain '.' or '..' components (got {:?})",
                path
            ));
        }
    }
    for comp in path.components() {
        if matches!(comp, Component::ParentDir | Component::CurDir) {
            return Err(format!(
                "{label}: must not contain '.' or '..' components (got {:?})",
                path
            ));
        }
    }
    Ok(())
}

/// Resolves the deepest existing ancestor of `path` via `canonicalize`, then
/// re-attaches the non-existent tail components. Fails closed if any ancestor
/// cannot be canonicalized.
pub fn canonicalize_with_tail(path: &Path) -> Result<PathBuf, String> {
    let mut existing = path;
    let mut tail: Vec<&std::ffi::OsStr> = Vec::new();
    while !existing.exists() && fs::symlink_metadata(existing).is_err() {
        let Some(name) = existing.file_name() else {
            break;
        };
        tail.push(name);
        match existing.parent() {
            Some(parent) => existing = parent,
            None => break,
        }
    }
    let mut resolved = fs::canonicalize(existing)
        .map_err(|e| format!("cannot canonicalize ancestor {:?}: {e}", existing))?;
    for segment in tail.into_iter().rev() {
        resolved.push(segment);
    }
    Ok(resolved)
}

/// True if `path` (or its canonicalized form) equals a forbidden system root.
pub fn is_forbidden_system_root(path: &Path) -> bool {
    let roots = forbidden_roots();
    if roots.iter().any(|r| r == path) {
        return true;
    }
    if let Ok(canon) = canonicalize_with_tail(path) {
        if roots.iter().any(|r| r == &canon) {
            return true;
        }
    }
    false
}

/// Startup boundary policy.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuntimePolicy {
    pub read_only_repo: bool,
    pub state_dir: Option<PathBuf>,
}

impl RuntimePolicy {
    /// Parses `--read-only-repo` and `--state-dir <path>` from CLI args
    /// (program name already stripped). Unknown flags are left for other
    /// parsers (e.g. `--profile`).
    pub fn from_args(args: &[String]) -> Result<Self, String> {
        let mut read_only_repo = false;
        let mut raw_state_dir: Option<String> = None;
        let mut iter = args.iter();
        while let Some(arg) = iter.next() {
            if arg == READ_ONLY_REPO_FLAG {
                read_only_repo = true;
            } else if arg.starts_with("--read-only-repo=") {
                return Err(format!(
                    "{READ_ONLY_REPO_FLAG} takes no value (got {:?})",
                    arg
                ));
            } else if arg == STATE_DIR_FLAG {
                match iter.next() {
                    Some(v) => raw_state_dir = Some(v.clone()),
                    None => {
                        return Err(format!(
                            "{STATE_DIR_FLAG} requires an absolute directory path"
                        ))
                    }
                }
            } else if let Some(v) = arg.strip_prefix(STATE_DIR_FLAG_EQ) {
                raw_state_dir = Some(v.to_string());
            }
        }
        let state_dir = match raw_state_dir {
            Some(raw) => Some(validate_state_dir(Path::new(&raw))?),
            None => None,
        };
        Ok(Self {
            read_only_repo,
            state_dir,
        })
    }

    /// Fails closed when `self.read_only_repo` is active.
    pub fn check_repo_mutation_allowed(&self, action: &str) -> Result<(), String> {
        if self.read_only_repo {
            return Err(format!(
                "read_only_repo: '{action}' mutates the target repository and is refused under {READ_ONLY_REPO_FLAG}"
            ));
        }
        Ok(())
    }

    /// When `self.state_dir` is set, verifies that `target` resolves strictly
    /// inside `state_dir` and is not a symlink.
    pub fn check_write_allowed(&self, target: &Path) -> Result<(), String> {
        let Some(ref root) = self.state_dir else {
            return Ok(());
        };
        validate_clean_absolute(target, "write_target")?;
        if let Ok(meta) = fs::symlink_metadata(target) {
            if meta.file_type().is_symlink() {
                return Err(format!(
                    "state_dir_violation: refusing to write through symlink {:?}",
                    target
                ));
            }
        }
        let resolved = canonicalize_with_tail(target)?;
        if !resolved.starts_with(root) || resolved == *root {
            return Err(format!(
                "state_dir_violation: {:?} (resolved {:?}) escapes confined state_dir {:?}",
                target, resolved, root
            ));
        }
        Ok(())
    }

    /// When `self.read_only_repo` is active, refuses any `output_dir` that
    /// equals or sits inside `repo_path` (even when `--state-dir` is unset).
    pub fn check_output_outside_repo(
        &self,
        output_dir: &Path,
        repo_path: &Path,
    ) -> Result<(), String> {
        if !self.read_only_repo {
            return Ok(());
        }
        validate_clean_absolute(output_dir, "output_dir")?;
        let resolved_repo =
            fs::canonicalize(repo_path).or_else(|_| canonicalize_with_tail(repo_path))?;
        let resolved_out = canonicalize_with_tail(output_dir)?;
        if resolved_out == resolved_repo || resolved_out.starts_with(&resolved_repo) {
            return Err(format!(
                "read_only_repo: output_dir {:?} resolves inside target repository {:?} \
                 and is refused under {READ_ONLY_REPO_FLAG}",
                output_dir, resolved_repo
            ));
        }
        Ok(())
    }
}

fn validate_state_dir(path: &Path) -> Result<PathBuf, String> {
    validate_clean_absolute(path, STATE_DIR_FLAG)?;
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(format!(
                "{STATE_DIR_FLAG}: must not be a symlink (got {:?})",
                path
            ));
        }
    }
    if is_forbidden_system_root(path) {
        return Err(format!(
            "{STATE_DIR_FLAG}: forbidden system root (got {:?})",
            path
        ));
    }
    if !path.exists() {
        fs::create_dir_all(path)
            .map_err(|e| format!("{STATE_DIR_FLAG}: create {:?}: {e}", path))?;
    }
    let canonical = fs::canonicalize(path)
        .map_err(|e| format!("{STATE_DIR_FLAG}: canonicalize {:?}: {e}", path))?;
    if !canonical.is_dir() {
        return Err(format!(
            "{STATE_DIR_FLAG}: must be a directory (got {:?})",
            canonical
        ));
    }
    if is_forbidden_system_root(&canonical) {
        return Err(format!(
            "{STATE_DIR_FLAG}: resolves to forbidden system root {:?}",
            canonical
        ));
    }
    Ok(canonical)
}

thread_local! {
    static ACTIVE_POLICY: RefCell<RuntimePolicy> = RefCell::new(RuntimePolicy::default());
}

/// Installs the startup [`RuntimePolicy`] for the current thread.
#[allow(dead_code)]
pub fn set_active(policy: RuntimePolicy) {
    ACTIVE_POLICY.with(|cell| {
        *cell.borrow_mut() = policy;
    });
}

/// Returns whether `--read-only-repo` is active on this thread.
pub fn is_read_only_repo() -> bool {
    ACTIVE_POLICY.with(|cell| cell.borrow().read_only_repo)
}

/// Checks whether a target-repository mutation is permitted by the active policy.
pub fn check_repo_mutation_allowed(action: &str) -> Result<(), String> {
    ACTIVE_POLICY.with(|cell| cell.borrow().check_repo_mutation_allowed(action))
}

/// Checks whether writing to `target` is permitted by the active policy.
pub fn check_write_allowed(target: &Path) -> Result<(), String> {
    ACTIVE_POLICY.with(|cell| cell.borrow().check_write_allowed(target))
}

/// Checks whether `output_dir` is outside `repo_path` when `--read-only-repo` is active.
pub fn check_output_outside_repo(output_dir: &Path, repo_path: &Path) -> Result<(), String> {
    ACTIVE_POLICY.with(|cell| {
        cell.borrow()
            .check_output_outside_repo(output_dir, repo_path)
    })
}

#[cfg(test)]
pub struct PolicyGuard {
    previous: RuntimePolicy,
}

#[cfg(test)]
impl PolicyGuard {
    pub fn install(policy: RuntimePolicy) -> Self {
        let previous = ACTIVE_POLICY.with(|cell| {
            let prev = cell.borrow().clone();
            *cell.borrow_mut() = policy;
            prev
        });
        Self { previous }
    }
}

#[cfg(test)]
impl Drop for PolicyGuard {
    fn drop(&mut self) {
        ACTIVE_POLICY.with(|cell| {
            *cell.borrow_mut() = self.previous.clone();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_args_defaults_to_permissive() {
        let p = RuntimePolicy::from_args(&[]).unwrap();
        assert!(!p.read_only_repo);
        assert!(p.state_dir.is_none());
    }

    #[test]
    fn from_args_parses_read_only_and_state_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let state = tmp.path().join("private-state");
        let args = vec![
            "--profile".to_string(),
            "core".to_string(),
            "--read-only-repo".to_string(),
            "--state-dir".to_string(),
            state.to_string_lossy().to_string(),
        ];
        let p = RuntimePolicy::from_args(&args).unwrap();
        assert!(p.read_only_repo);
        assert_eq!(p.state_dir.unwrap(), fs::canonicalize(&state).unwrap());
    }

    #[test]
    fn from_args_rejects_relative_and_forbidden_state_dir() {
        let rel = vec!["--state-dir=relative/dir".to_string()];
        assert!(RuntimePolicy::from_args(&rel).is_err());

        let forbidden = vec!["--state-dir=/etc".to_string()];
        assert!(RuntimePolicy::from_args(&forbidden).is_err());

        let dot = vec!["--state-dir=/tmp/.".to_string()];
        assert!(RuntimePolicy::from_args(&dot).is_err());
    }

    #[test]
    fn state_dir_confines_writes_and_rejects_symlink_escape() {
        let tmp = tempfile::tempdir().unwrap();
        let state = tmp.path().join("state");
        let outside = tmp.path().join("outside");
        fs::create_dir_all(&state).unwrap();
        fs::create_dir_all(&outside).unwrap();

        let p = RuntimePolicy::from_args(&[
            "--read-only-repo".to_string(),
            format!("--state-dir={}", state.display()),
        ])
        .unwrap();

        assert!(p.check_repo_mutation_allowed("export_artifact").is_err());
        assert!(p.check_write_allowed(&state.join("run1/graph")).is_ok());
        assert!(p.check_write_allowed(&outside.join("escape.json")).is_err());
        assert!(p
            .check_write_allowed(&state.join("../outside/escape.json"))
            .is_err());

        #[cfg(unix)]
        {
            let link = state.join("link-out");
            std::os::unix::fs::symlink(&outside, &link).unwrap();
            assert!(
                p.check_write_allowed(&link.join("clobber.json")).is_err(),
                "symlink ancestor escaping state_dir must be refused"
            );
            let file_link = state.join("file-link.json");
            std::os::unix::fs::symlink(outside.join("target.json"), &file_link).unwrap();
            assert!(
                p.check_write_allowed(&file_link).is_err(),
                "symlink target must be refused"
            );
        }
    }

    #[test]
    fn read_only_repo_blocks_output_inside_repo_without_state_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        let external = tmp.path().join("external-out");
        fs::create_dir_all(&repo).unwrap();

        let p = RuntimePolicy::from_args(&["--read-only-repo".to_string()]).unwrap();
        assert!(p.check_output_outside_repo(&repo, &repo).is_err());
        assert!(p
            .check_output_outside_repo(&repo.join(".ai-cache"), &repo)
            .is_err());
        assert!(p.check_output_outside_repo(&external, &repo).is_ok());
        #[cfg(unix)]
        {
            fs::create_dir_all(&external).unwrap();
            let repo_graph = repo.join("existing-graph");
            fs::create_dir_all(&repo_graph).unwrap();
            let graph_link = external.join("graph");
            std::os::unix::fs::symlink(&repo_graph, &graph_link).unwrap();
            assert!(
                p.check_output_outside_repo(&graph_link, &repo).is_err(),
                "symlinked graph pointing into repo must be refused under --read-only-repo"
            );
        }
        assert!(RuntimePolicy::from_args(&["--read-only-repo=true".to_string()]).is_err());
        assert!(validate_clean_absolute(Path::new("/nonexistent/./sub"), "p").is_err());
    }
}
