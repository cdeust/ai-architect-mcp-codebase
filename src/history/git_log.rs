//! What the temporal layer reads of git: the commits of HEAD, and the patches of some of them.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};

/// ASCII Unit Separator: a control character that commit metadata does not hold.
const FIELD_SEP: char = '\u{1f}';

/// ASCII Record Separator. A line of a patch starts with one of `+-@\ ` or a keyword of the diff format, never with
/// this byte, so it marks the commit a patch belongs to.
const RECORD_SEP: u8 = 0x1e;

#[derive(Debug)]
pub(super) struct CommitMeta {
    pub sha: String,
    pub author: String,
    pub email: String,
    pub committed_at: i64,
    pub parents: Vec<String>,
    pub message: String,
}

/// Every commit of HEAD, newest first; none in a repository without a commit.
pub(super) fn read_commits(codebase: &Path) -> Result<Vec<CommitMeta>, String> {
    // %H sha, %an author, %ae email, %at author date, %P parents, %s subject (one line).
    let format = "--pretty=format:%H%x1f%an%x1f%ae%x1f%at%x1f%P%x1f%s";
    let git = git(codebase, &["log", "--no-color", format]).output();
    let out = git.map_err(|e| format!("failed to run git log: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        if stderr.contains("does not have any commits") {
            return Ok(Vec::new());
        }
        return Err(format!("git log failed: {stderr}"));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(text.lines().filter_map(parse_log_line).collect())
}

fn parse_log_line(line: &str) -> Option<CommitMeta> {
    let mut fields = line.split(FIELD_SEP);
    let sha = fields.next()?.trim().to_string();
    if sha.is_empty() {
        return None;
    }
    Some(CommitMeta {
        sha,
        author: fields.next()?.to_string(),
        email: fields.next()?.to_string(),
        committed_at: fields.next()?.trim().parse().ok()?,
        parents: fields
            .next()?
            .split_whitespace()
            .map(String::from)
            .collect(),
        message: fields.next().unwrap_or("").to_string(),
    })
}

/// Calls `each` with the patch of every commit of `shas`, in their order. One git process answers for all of them,
/// and one patch at a time is in memory. A merge has no patch here: its combined diff is not what `git_diff` reads.
pub(super) fn read_patches(
    codebase: &Path,
    shas: Vec<String>,
    mut each: impl FnMut(&str, &str) -> Result<(), String>,
) -> Result<(), String> {
    let mut command = git(codebase, &["diff-tree", "--stdin", "--root", "-r", "-M"]);
    command.args([
        "-p",
        "--unified=3",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
    ]);
    command.arg("--format=%x1e%H");
    command.stdin(Stdio::piped()).stdout(Stdio::piped());
    let failed = |e: std::io::Error| format!("git diff-tree: {e}");
    let mut run = command.spawn().map_err(failed)?;
    let (stdin, stdout) = (run.stdin.take(), run.stdout.take());
    // Written beside the reads: git answers before it has read the whole list, and a full pipe would hold both.
    let ask = std::thread::spawn(move || {
        let list: String = shas.iter().flat_map(|sha| [sha.as_str(), "\n"]).collect();
        stdin.map_or(Ok(()), |mut stdin| stdin.write_all(list.as_bytes()))
    });
    let read = stdout.map_or(Ok(()), |out| split_patches(BufReader::new(out), &mut each));
    if read.is_err() {
        let _ = run.kill();
    }
    let status = run.wait().map_err(failed)?;
    read?;
    ask.join()
        .map_err(|_| "git diff-tree: the list of commits was not written")?
        .map_err(failed)?;
    if !status.success() {
        return Err(format!("git diff-tree: {status}"));
    }
    Ok(())
}

fn split_patches(
    mut out: impl BufRead,
    each: &mut impl FnMut(&str, &str) -> Result<(), String>,
) -> Result<(), String> {
    let (mut sha, mut patch, mut line) = (String::new(), Vec::new(), Vec::new());
    loop {
        line.clear();
        let read = out.read_until(b'\n', &mut line);
        let ended = read.map_err(|e| format!("git diff-tree: {e}"))? == 0;
        if ended || line.first() == Some(&RECORD_SEP) {
            if !sha.is_empty() {
                each(&sha, &String::from_utf8_lossy(&patch))?;
            } else if !patch.is_empty() {
                return Err("git diff-tree: a patch without its commit".to_string());
            }
            if ended {
                return Ok(());
            }
            sha = String::from_utf8_lossy(&line[1..]).trim().to_string();
            patch.clear();
        } else {
            patch.extend_from_slice(&line);
        }
    }
}

/// The path of `codebase` in its repository, `""` at the root. Git writes paths from the root; the ids of the File
/// nodes start at the indexed directory.
pub(super) fn repo_root_prefix(codebase: &Path) -> Result<String, String> {
    let out = git(codebase, &["rev-parse", "--show-toplevel"]).output();
    let out = out.map_err(|e| format!("failed to run git rev-parse: {e}"))?;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr);
        return Err(format!("not a git repository: {why}"));
    }
    let root = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let codebase = codebase.canonicalize();
    let codebase = codebase.map_err(|e| format!("canonicalize the codebase path: {e}"))?;
    let rel = codebase.strip_prefix(Path::new(&root));
    Ok(rel.map_or(String::new(), |p| p.to_string_lossy().to_string()))
}

fn git(codebase: &Path, args: &[&str]) -> Command {
    let mut git = Command::new("git");
    git.arg("-C").arg(codebase).args(args);
    git
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_log_line_is_read_in_its_fields() {
        let line = "abc123\u{1f}Ada Lovelace\u{1f}ada@x.org\u{1f}1700000000\u{1f}def456 789aaa\u{1f}fix: don't crash";
        let c = parse_log_line(line).expect("must parse");
        assert_eq!(
            (c.sha.as_str(), c.author.as_str()),
            ("abc123", "Ada Lovelace")
        );
        assert_eq!(
            (c.email.as_str(), c.committed_at),
            ("ada@x.org", 1_700_000_000)
        );
        assert_eq!(c.parents, ["def456", "789aaa"]);
        assert_eq!(c.message, "fix: don't crash");
    }

    #[test]
    fn a_root_commit_has_no_parents() {
        let line = "root1\u{1f}A\u{1f}a@x\u{1f}1700000000\u{1f}\u{1f}initial";
        let c = parse_log_line(line).expect("must parse");
        assert!(c.parents.is_empty());
        assert_eq!(c.message, "initial");
    }

    #[test]
    fn each_patch_goes_with_its_commit() {
        let out = b"\x1eaaa\n\ndiff --git a/x b/x\n+one\n\x1ebbb\n\x1eccc\n\n+two\n".as_slice();
        let mut seen = Vec::new();
        let mut each = |sha: &str, patch: &str| {
            seen.push((sha.to_string(), patch.to_string()));
            Ok(())
        };
        split_patches(out, &mut each).unwrap();
        let expected = [
            ("aaa", "\ndiff --git a/x b/x\n+one\n"),
            ("bbb", ""),
            ("ccc", "\n+two\n"),
        ];
        assert_eq!(seen, expected.map(|(s, p)| (s.to_string(), p.to_string())));
        let unnamed = split_patches(b"diff --git a/x b/x\n".as_slice(), &mut |_, _| Ok(()));
        assert!(unnamed.unwrap_err().contains("without its commit"));
    }
}
