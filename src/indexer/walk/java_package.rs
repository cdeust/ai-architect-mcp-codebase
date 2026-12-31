//! A directory whose name is that of a build output can be a Java package: `com/acme/port/out`, `org/x/build`. Its
//! sources say so. A compiler reads the package that a file declares (JLS §7.4.1), and by the convention that every build
//! follows the directories have the names of its identifiers (§7.2.1). What a build writes under `build/` declares a
//! package that does not name `build`.
use std::io::Read;
use std::path::{Path, PathBuf};

/// A policy value: the directories listed before the answer is no. A package holds a source near its top.
const LISTED: usize = 64;
/// A policy value: the sources asked. One that a tool copied to a wrong place does not decide alone.
const ASKED: usize = 4;
/// The bytes read of each source: the package stands before every import (JLS §7.3), after a licence at most.
/// source: policy value; the longest header of the twelve repositories of the tuning corpus has 1,551 bytes (2026-12-31).
const HEAD: u64 = 65_536;

/// Whether a source under `dir` declares a package in which `dir` stands for an identifier.
pub(super) fn is_package(dir: &Path) -> bool {
    let mut open = std::collections::VecDeque::from([dir.to_path_buf()]);
    let mut asked = 0;
    for _ in 0..LISTED {
        let Some(at) = open.pop_front() else {
            return false;
        };
        let (sources, below) = listed(&at);
        for source in sources {
            if depth_in_package(&source) > depth_below(dir, &source) {
                return true;
            }
            asked += 1;
            if asked == ASKED {
                return false;
            }
        }
        open.extend(below);
    }
    false
}

/// How many of the directories right above a source its package names.
pub(super) fn depth_in_package(source: &Path) -> usize {
    let Some(package) = package_of(source) else {
        return 0;
    };
    let above = source.parent().into_iter().flat_map(Path::iter).rev();
    let pairs = package.rsplit('.').zip(above);
    pairs.take_while(|(name, dir)| **dir == **name).count()
}

fn depth_below(dir: &Path, source: &Path) -> usize {
    let below = source.strip_prefix(dir).map(|it| it.iter().count());
    below.map_or(0, |it| it.saturating_sub(1))
}

/// The Java sources of a directory and its directories, each in the order of the names. What cannot be read is not there.
fn listed(dir: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let (mut sources, mut below) = (Vec::new(), Vec::new());
    for it in entries {
        // The type of the entry itself: a link is followed nowhere in this walk.
        let Ok(kind) = it.file_type() else {
            continue;
        };
        let path = it.path();
        if kind.is_dir() {
            below.push(path);
        } else if kind.is_file() && is_java(&path) {
            sources.push(path);
        }
    }
    sources.sort_unstable();
    below.sort_unstable();
    (sources, below)
}

pub(super) fn is_java(path: &Path) -> bool {
    path.extension().is_some_and(|it| it == "java")
}

/// The package that a source declares, without space.
fn package_of(source: &Path) -> Option<String> {
    let mut head = Vec::new();
    let file = std::fs::File::open(source).ok()?;
    file.take(HEAD).read_to_end(&mut head).ok()?;
    declared(&String::from_utf8_lossy(&head))
}

/// Reads up to the declaration: comments and annotations may stand before it (JLS §7.4.1), and nothing else.
fn declared(text: &str) -> Option<String> {
    let mut code = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('/') {
        code.push_str(&rest[..at]);
        let end = match rest.as_bytes().get(at + 1) {
            Some(b'*') => rest[at + 2..].find("*/").map(|it| at + it + 4),
            Some(b'/') => rest[at..].find('\n').map(|it| at + it),
            _ => Some(at + 1),
        };
        code.push(' ');
        rest = end.map_or("", |it| &rest[it..]);
        if code.contains(';') {
            break;
        }
    }
    code.push_str(rest);
    let first = code.split(';').next()?;
    let mut words = first.split_whitespace().skip_while(|it| *it != "package");
    words.next()?;
    let name: String = words.collect();
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_package_is_read_past_comments_and_annotations() {
        let read = |it: &str| declared(it).unwrap_or_default();
        assert_eq!(read("package a.b;"), "a.b");
        assert_eq!(
            read("/* package x; */\n// package y;\npackage a . /* z */ b ;\nimport c;"),
            "a.b"
        );
        assert_eq!(read("@Deprecated\npackage a;"), "a");
        assert_eq!(read("import a.b;\npackage c;"), "");
        assert_eq!(read("class A { /"), "");
    }

    #[test]
    fn a_directory_is_a_package_when_a_source_in_it_says_so() {
        let root = tempfile::tempdir().expect("a directory");
        let write = |path: &str, text: &str| {
            let path = root.path().join(path);
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("directories");
            std::fs::write(path, text).expect("a file");
        };
        write("src/a/port/out/in/Save.java", "package a.port.out.in;");
        write("app/build/generated/a/port/Made.java", "package a.port;");
        write("app/target/readme.md", "package target;");
        let is = |path: &str| is_package(&root.path().join(path));
        assert!(is("src/a/port/out"));
        assert!(!is("app/build") && !is("app/target") && !is("app/none"));
    }
}
