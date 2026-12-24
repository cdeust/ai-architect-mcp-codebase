// tests/common — shared integration-test-only tempdir guard.
//
// Mirrors `src/test_support.rs` (see that file's doc comment for the root
// cause and the fix). Duplicated rather than exposed from the library crate
// because `cfg(test)` is never set when integration tests in `tests/*.rs`
// link the library — Cargo builds the lib crate those tests depend on
// WITHOUT `--cfg test`, so a `#[cfg(test)]` item in the library is invisible
// here regardless of `pub`. `tests/common/mod.rs` is Rust's own idiom for
// sharing code between integration test binaries without it being picked up
// as an integration test target itself.
#![allow(dead_code, unused_imports)] // not every integration test file uses every item here.

#[path = "../../src/test_support/needs.rs"]
mod needs;
pub use needs::needs;
#[cfg(unix)]
pub use needs::without_roots_access;
#[path = "../../src/test_support/work_time.rs"]
mod work_time;
pub use work_time::work_time;

use std::ops::Deref;
use std::path::Path;

pub struct TestTempDir(Option<tempfile::TempDir>);

impl TestTempDir {
    pub fn path(&self) -> &Path {
        self.0
            .as_ref()
            .expect("TestTempDir inner guard only taken in Drop")
            .path()
    }
}

impl Deref for TestTempDir {
    type Target = Path;
    fn deref(&self) -> &Path {
        self.path()
    }
}

impl AsRef<Path> for TestTempDir {
    fn as_ref(&self) -> &Path {
        self.path()
    }
}

impl Drop for TestTempDir {
    fn drop(&mut self) {
        if let Some(dir) = self.0.take() {
            if std::thread::panicking() {
                let _ = dir.keep();
                return;
            }
            // Mirror of src/test_support.rs: a DB fixture path re-created as
            // a FILE (LadybugDB single-file layout) defeats TempDir's
            // remove_dir_all, which fails silently in Drop and leaks ~368 MB
            // per fixture. Remove the file form explicitly.
            if dir.path().is_file() {
                let path = dir.keep();
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

pub trait TempDirExt {
    fn keep_managed(self) -> TestTempDir;
}

impl TempDirExt for tempfile::TempDir {
    fn keep_managed(self) -> TestTempDir {
        TestTempDir(Some(self))
    }
}

/// `commits` commits of `main`, each with the files that `files` gives for its number, checked out. One git process
/// writes them all.
#[allow(dead_code)]
pub fn fast_import(
    repo: &std::path::Path,
    commits: usize,
    files: impl Fn(usize) -> Vec<(&'static str, String)>,
) {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut stream = String::new();
    for i in 0..commits {
        stream += "commit refs/heads/main\ncommitter T <t@ap.dev> now\ndata 1\nc\n";
        for (path, body) in files(i) {
            stream += &format!("M 644 inline {path}\ndata {}\n{body}\n", body.len());
        }
    }
    let git = |args: &[&str]| {
        let mut git = Command::new("git");
        git.arg("-C").arg(repo).args(args).stdin(Stdio::piped());
        git
    };
    let mut run = git(&["fast-import", "--quiet", "--date-format=now"])
        .spawn()
        .expect("run git");
    run.stdin
        .take()
        .unwrap()
        .write_all(stream.as_bytes())
        .unwrap();
    assert!(run.wait().unwrap().success());
    let checkout = git(&["checkout", "-q", "-f", "main"]).status();
    assert!(checkout.unwrap().success());
}
