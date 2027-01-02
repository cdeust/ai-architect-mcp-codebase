//! The id of each symbol: its file, then the names around it, and its own.
use sha2::{Digest, Sha256};
use std::fmt::Write;

/// How many bytes of names an id may hold. Each symbol and each call holds the names of all that is around it: one class
/// with a name of 30 KB around 2,700 methods took 5.5 GB. The names of an id past it are their beginning and a digest.
/// source: a policy value. A file name has 255 bytes at most (NAME_MAX, Linux `limits.h`), and a class of Java is a file:
/// that is a class and a method with the longest of names.
const LONGEST: usize = 512;

/// How much of them is left to read: with the digest, less than half of `LONGEST`, so that what is inside keeps its name.
const SHOWN: usize = 128;

/// Builds a qualified name with `::` separator (normalized form).
pub(crate) fn qual(scope: &str, name: &str) -> String {
    let (file, names) = scope.split_once("::").unwrap_or((scope, ""));
    if names.len() + name.len() <= LONGEST {
        return format!("{scope}::{name}");
    }
    let names = if names.is_empty() {
        name.to_owned()
    } else {
        format!("{names}::{name}")
    };
    format!("{file}::{}~{}", beginning(&names), digest(&names))
}

/// The name that a call has of its class, which does not write it: read at each call, so that no byte past the beginning is.
/// What is left is the name of no symbol, for `~` is of no identifier.
pub(crate) fn shortened(name: &str) -> String {
    if name.len() <= LONGEST {
        return name.to_owned();
    }
    format!("{}~{}", beginning(name), name.len())
}

fn beginning(name: &str) -> &str {
    &name[..name.floor_char_boundary(SHOWN)]
}

pub(crate) fn digest(text: &str) -> String {
    let mut found = String::new();
    for byte in Sha256::digest(text.as_bytes()) {
        // Writing to a text does not fail.
        let _ = write!(found, "{byte:02x}");
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_has_no_more_names_than_its_bound() {
        assert_eq!(qual("a/b.rs", "f"), "a/b.rs::f");
        let most = "é".repeat(LONGEST / 2);
        assert_eq!(qual("a.rs", &most), format!("a.rs::{most}"));
        let path = "d/".repeat(2_000);
        let (one, other) = (format!("{most}1"), format!("{most}2"));
        let scope = qual(&path, &one);
        assert!(scope.starts_with(&format!("{path}::éé")) && scope.len() < path.len() + 256);
        assert_ne!(scope, qual(&path, &other));
        // What is inside keeps its name.
        assert_eq!(qual(&scope, "m"), format!("{scope}::m"));
        let deep = (0..200).fold(scope, |it, _| qual(&it, "n234567890"));
        assert!(deep.len() <= path.len() + 2 + LONGEST + 20);
        assert_eq!(shortened(&most), most);
        assert_eq!(shortened(&one), format!("{}~513", "é".repeat(SHOWN / 2)));
    }
}
