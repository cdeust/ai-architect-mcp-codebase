//! The names that a text holding Java writes, where the parser does not read the Java in it. A call spells the name of
//! its method (JLS §15.12), and a creation that of its class (JLS §15.9): a method whose name is not there has no caller
//! there.
use super::{Name, Unit};
use std::collections::BTreeSet;

/// Files that a compiler of the JVM turns into calls of the Java around them, and that no parser here reads as a compiler
/// does: grammars with actions in Java, server pages, and the other languages that name Java methods as Java does.
const EMBEDDERS: [&str; 22] = [
    "jj", "jjt", "jtb", "g", "g3", "g4", "y", "flex", "jflex", "cup", // grammars
    "jsp", "jspx", "jspf", "tag", "tagx", // server pages
    "groovy", "scala", "clj", "aj", "xtend", "kt", "kts",
];

/// Those of them where `it.name` is a call of `it.getName()`, and `it.name = value` one of `it.setName(value)`.
/// source: groovy-lang.org/objectorientation.html, "Properties"; kotlinlang.org/docs/java-interop.html, "Getters and
/// setters"; Jakarta Expression Language 5.0 §1.5, on the page.
const WITH_PROPERTIES: [&str; 8] = ["groovy", "kt", "kts", "jsp", "jspx", "jspf", "tag", "tagx"];

/// Those of them where an operator is a call: `it[0]` one of `it.get(0)`.
const WITH_OPERATORS: [&str; 3] = ["groovy", "kt", "kts"];
/// source: kotlinlang.org/docs/operator-overloading.html; groovy-lang.org/operators.html, "Operator overloading"
const OPERATORS: [&str; 30] = [
    "and",
    "asBoolean",
    "call",
    "compareTo",
    "contains",
    "dec",
    "div",
    "equals",
    "get",
    "getAt",
    "inc",
    "invoke",
    "isCase",
    "leftShift",
    "minus",
    "mod",
    "multiply",
    "negative",
    "next",
    "not",
    "or",
    "plus",
    "positive",
    "power",
    "previous",
    "putAt",
    "rem",
    "rightShift",
    "set",
    "times",
];

/// Files that say to a build or to a framework which classes of the project to use: a jOOQ converter or a JAXB binding
/// in the generated code, a bean of Spring.
const SETTINGS: [&str; 5] = ["xml", "xjb", "xsd", "wsdl", "gradle"];

/// A template of Java sources, by the end of its name: `Client.java.ftl`.
const TEMPLATE: &str = ".java.";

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
    let among = |list: &[&str]| list.contains(&extension(path));
    name == LOMBOK_CONFIG || name.contains(TEMPLATE) || among(&EMBEDDERS) || among(&SETTINGS)
}

fn extension(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.').map_or("", |it| it.1)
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
    let extension = extension(path);
    let is_build = super::build_file::is_one(path);
    let is_settings = is_build || SETTINGS.contains(&extension);
    let read = if is_settings { settings } else { names };
    let mut mentions = text.map_or_else(|| vec![ANY.into()], read);
    if !is_settings && WITH_PROPERTIES.contains(&extension) {
        with_accessors(&mut mentions);
    }
    if !is_settings && WITH_OPERATORS.contains(&extension) {
        mentions.extend(OPERATORS.map(Name::from));
    }
    let build = text.filter(|_| is_build);
    Unit {
        mentions,
        build: build.map(|it| super::build_file::read(path, it)),
        ..Unit::default()
    }
}

/// Adds the accessors that each of the names may stand for, as a property.
pub(super) fn with_accessors(names: &mut Vec<Name>) {
    let accessors = names.iter().flat_map(|it| {
        let named = |prefix: &str, name: &str| Name::from(prefix.to_owned() + name);
        let first = super::lombok::capitalized(it);
        // Kotlin: `url` for `getURL()`, and `isOn = true` for `setOn(true)`.
        let end = it.find(|c: char| !c.is_lowercase()).unwrap_or(it.len());
        let word = it[..end].to_uppercase() + &it[end..];
        let after_is = it
            .strip_prefix("is")
            .filter(|it| it.starts_with(char::is_uppercase));
        let plain = [&first, &word]
            .into_iter()
            .flat_map(|name| ["get", "is", "set"].map(|it| named(it, name)));
        plain
            .chain(after_is.map(|it| named("set", it)))
            .collect::<Vec<Name>>()
    });
    let accessors: Vec<Name> = accessors.collect();
    names.extend(accessors);
}

/// The names that settings give in full, `com.acme.StatusConverter`, from that of the class on (JLS §6.1: a package is
/// written in small letters); and the values of the attributes that name a method, `init-method="start"`.
fn settings(text: &str) -> Vec<Name> {
    let mut found: BTreeSet<&str> = BTreeSet::new();
    let is_part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$' | '.');
    for word in text.split(|c| !is_part(c)) {
        let parts: Vec<&str> = word.split(['.', '$']).collect();
        let is_type = |it: &&str| it.starts_with(char::is_uppercase);
        let class = parts.iter().position(is_type).filter(|it| *it > 0);
        found.extend(class.map_or(&[][..], |it| &parts[it..]));
    }
    for (at, end) in text.match_indices("ethod=") {
        let value = text[at + end.len()..].trim_start_matches(['"', '\'']);
        let length = value.find(|c: char| !is_part(c)).unwrap_or(value.len());
        found.extend(value[..length].split('.'));
    }
    found
        .into_iter()
        .filter(|it| !it.is_empty())
        .map(Name::from)
        .collect()
}

/// What a tool writes above the code that it makes, in small letters.
/// source: the headers of xjc, protoc, the Avro, Thrift and OpenAPI compilers, ANTLR, JavaCC and MyBatis Generator
const GENERATED: [&str; 6] = [
    "generated by",
    "auto generated",
    "auto-generated",
    "autogenerated",
    "automatically generated",
    "do not edit",
];

/// Whether a comment says that a tool wrote the file: the next build may write another one, with other calls.
pub(super) fn says_generated(comment: &str) -> bool {
    let text = comment.to_lowercase();
    GENERATED.iter().any(|it| text.contains(it))
}

/// Every identifier (JLS §3.8) of the text, sorted, and the names that a statement may leave out.
pub(super) fn names(text: &str) -> Vec<Name> {
    let is_part = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let words = text.split(|c| !is_part(c));
    let named = words.filter(|it| it.starts_with(|c: char| !c.is_ascii_digit()));
    let all: BTreeSet<&str> = named.chain(UNNAMED).collect();
    all.into_iter().map(Name::from).collect()
}
