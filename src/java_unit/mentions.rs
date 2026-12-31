//! The names that a text holding Java writes, where the parser does not read the Java in it. A call spells the name of
//! its method (JLS §15.12), and a creation that of its class (JLS §15.9): a method whose name is not there has no caller
//! there.
use super::{Name, Unit};
use std::collections::BTreeSet;

/// Files that a compiler of the JVM turns into calls of the Java around them, and that no parser here reads: grammars
/// with actions in Java, server pages, and the other languages that name Java methods as Java does.
const EMBEDDERS: [&str; 20] = [
    "jj", "jjt", "jtb", "g", "g3", "g4", "y", "flex", "jflex", "cup", // grammars
    "jsp", "jspx", "jspf", "tag", "tagx", // server pages
    "groovy", "scala", "clj", "aj", "xtend",
];

/// What stands for every name: the text could not be read.
pub(crate) const ANY: &str = "*";

/// The methods that a statement calls without their names (JLS §14.14.2, §14.20.3).
const UNNAMED: [&str; 4] = ["iterator", "hasNext", "next", "close"];

pub(crate) fn embeds_java(extension: &str) -> bool {
    EMBEDDERS.contains(&extension)
}

/// The facts of a file that no parser reads: its names alone, or every name when it cannot be read.
pub(crate) fn unread(text: Option<&str>) -> Unit {
    Unit {
        mentions: text.map_or_else(|| vec![ANY.into()], names),
        ..Unit::default()
    }
}

/// Every identifier (JLS §3.8) of the text, sorted, and the names that a statement may leave out.
pub(super) fn names(text: &str) -> Vec<Name> {
    let is_part = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let words = text.split(|c| !is_part(c));
    let named = words.filter(|it| it.starts_with(|c: char| !c.is_ascii_digit()));
    let all: BTreeSet<&str> = named.chain(UNNAMED).collect();
    all.into_iter().map(Name::from).collect()
}
