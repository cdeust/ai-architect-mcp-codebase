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

/// Those of them where `it.name` is a call of `it.getName()`, and `it.name = value` one of `it.setName(value)`.
/// source: groovy-lang.org/objectorientation.html, "Properties"; Jakarta Expression Language 5.0 §1.5, on the page.
const WITH_PROPERTIES: [&str; 6] = ["groovy", "jsp", "jspx", "jspf", "tag", "tagx"];

/// What stands for every name: the text could not be read.
pub(crate) const ANY: &str = "*";

/// The methods that a statement calls without their names (JLS §14.14.2, §14.20.3).
const UNNAMED: [&str; 4] = ["iterator", "hasNext", "next", "close"];

/// The file that gives the annotations of Lombok other defaults, for its directory and those below.
/// source: projectlombok.org/features/configuration
const LOMBOK_CONFIG: &str = "lombok.config";

/// The parts of its keys, in small letters, after which Lombok writes an accessor under another name, or none; `import`
/// brings the keys of a file that is not read.
const RENAMING: [&str; 6] = [
    "fluent",
    "prefix",
    "capitalization",
    "javabeansspeccapitalization",
    "noisprefix",
    "import",
];

/// Whether the graph keeps the names in a file that is no Java source.
pub(crate) fn is_kept(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let extension = name.rsplit_once('.').map(|it| it.1);
    name == LOMBOK_CONFIG || extension.is_some_and(|it| EMBEDDERS.contains(&it))
}

/// The directory of a `lombok.config`, with its last `/`.
pub(crate) fn configured_by(path: &str) -> Option<&str> {
    let directory = path.strip_suffix(LOMBOK_CONFIG)?;
    (directory.is_empty() || directory.ends_with('/')).then_some(directory)
}

/// Whether a `lombok.config` with these names may give an accessor another name than its annotations say.
pub(crate) fn renames_accessors(names: &[Name]) -> bool {
    let renames = |it: &Name| **it == *ANY || RENAMING.contains(&&*it.to_lowercase());
    names.iter().any(renames)
}

/// The facts of a file that no parser reads: its names alone, or every name when it cannot be read.
pub(crate) fn unread(path: &str, text: Option<&str>) -> Unit {
    let mut mentions = text.map_or_else(|| vec![ANY.into()], names);
    let extension = path.rsplit_once('.').map_or("", |it| it.1);
    if WITH_PROPERTIES.contains(&extension) {
        let accessors = mentions.iter().flat_map(|it| {
            let name = super::lombok::capitalized(it);
            ["get", "is", "set"].map(|prefix| Name::from(prefix.to_owned() + &name))
        });
        let accessors: Vec<Name> = accessors.collect();
        mentions.extend(accessors);
    }
    Unit {
        mentions,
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
