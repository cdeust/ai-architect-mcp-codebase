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

/// What stands beside the directory that a build writes: the file that tells it what to do.
const BUILD_FILES: [&str; 16] = [
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "settings.gradle",
    "settings.gradle.kts",
    "build.xml",
    "build.sbt",
    ".classpath",
    "Cargo.toml",
    "package.json",
    "composer.json",
    "go.mod",
    "mix.exs",
    "pyproject.toml",
    "Makefile",
    "CMakeLists.txt",
];

/// Whether `dir`, a directory below `root`, is a package: a source under it says so, and no build writes there.
pub(super) fn is_package(root: &Path, dir: &Path) -> bool {
    if is_beside_a_build(root, dir) {
        return false;
    }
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

/// Whether `source` stands in a package of the name of `dir`, one of the directories above it, where no build writes.
pub(super) fn names(root: &Path, dir: &Path, source: &Path) -> bool {
    is_java(source)
        && !is_beside_a_build(root, dir)
        && depth_in_package(source) > depth_below(dir, source)
}

/// Maven writes `target` beside `pom.xml`, Gradle `build` beside `build.gradle`, and at the root of a repository no source
/// has to say which tool does. A package stands deeper, below the directory that holds the sources.
/// source: maven.apache.org, "Introduction to the Standard Directory Layout"; docs.gradle.org, "The Java Plugin"
fn is_beside_a_build(root: &Path, dir: &Path) -> bool {
    dir.parent()
        .is_none_or(|above| above == root || BUILD_FILES.iter().any(|it| above.join(it).is_file()))
}

/// How many of the directories right above a source its package names: each of its identifiers, or none. A package of
/// which only the end is found has no directory of sources above it, and says nothing of where it stands.
fn depth_in_package(source: &Path) -> usize {
    let Some(package) = package_of(source) else {
        return 0;
    };
    let mut above = source.parent().into_iter().flat_map(Path::iter).rev();
    let mut names = package.rsplit('.');
    if names.all(|name| above.next().is_some_and(|dir| *dir == *name)) {
        package.split('.').count()
    } else {
        0
    }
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
        // What a comment holds ends nothing, and `code` is read once.
        let is_declared = rest[..at].contains(';');
        let end = match rest.as_bytes().get(at + 1) {
            Some(b'*') => rest[at + 2..].find("*/").map(|it| at + it + 4),
            Some(b'/') => rest[at..].find('\n').map(|it| at + it),
            _ => Some(at + 1),
        };
        code.push(' ');
        rest = end.map_or("", |it| &rest[it..]);
        if is_declared {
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

    /// The files of a repository, and what is asked of it.
    struct Repository(tempfile::TempDir);

    impl Repository {
        fn of(files: &[(&str, &str)]) -> Self {
            let root = tempfile::tempdir().expect("a directory");
            for (path, text) in files {
                let path = root.path().join(path);
                std::fs::create_dir_all(path.parent().expect("a parent")).expect("directories");
                std::fs::write(path, text).expect("a file");
            }
            Repository(root)
        }

        fn is(&self, path: &str) -> bool {
            is_package(self.0.path(), &self.0.path().join(path))
        }

        fn names(&self, dir: &str, source: &str) -> bool {
            let at = |it: &str| self.0.path().join(it);
            names(self.0.path(), &at(dir), &at(source))
        }
    }

    #[test]
    fn a_directory_is_a_package_when_a_source_in_it_says_so() {
        let on = Repository::of(&[
            ("src/a/port/out/in/Save.java", "package a.port.out.in;"),
            ("app/build/generated/a/port/Made.java", "package a.port;"),
            ("app/target/readme.md", "package target;"),
            ("app/src/main/java/build/Top.java", "package build;"),
        ]);
        assert!(on.is("src/a/port/out") && on.is("app/src/main/java/build"));
        assert!(!on.is("app/build") && !on.is("app/target") && !on.is("app/none"));
    }

    /// Review of #677: one source with the right package opened the whole output of a build.
    #[test]
    fn no_source_makes_a_package_of_what_a_build_writes() {
        let on = Repository::of(&[
            ("target/A.java", "package target;"),
            ("module/pom.xml", "<project/>"),
            ("module/target/A.java", "package module.target;"),
            ("app/build.gradle.kts", ""),
            ("app/build/A.java", "package build;"),
            ("lib/dist/A.java", "package org.lib.dist;"),
            ("lib/a/out/A.java", "package lib.a.out;"),
        ]);
        for (dir, source) in [
            ("target", "target/A.java"),
            ("module/target", "module/target/A.java"),
            ("app/build", "app/build/A.java"),
            // The package names directories that are not there.
            ("lib/dist", "lib/dist/A.java"),
        ] {
            assert!(!on.is(dir) && !on.names(dir, source), "{dir}");
        }
        assert!(on.is("lib/a/out") && on.names("lib/a/out", "lib/a/out/A.java"));
    }
}
