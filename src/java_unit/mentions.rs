//! The names that a text holding Java writes, where the parser does not read the Java in it. A call spells the name of
//! its method (JLS §15.12), and a creation that of its class (JLS §15.9): a method whose name is not there has no caller
//! there.
use super::{Name, Unit};
use std::collections::BTreeSet;

/// Files that a compiler of the JVM turns into calls of the Java around them, and that no parser here reads as a compiler
/// does: grammars with actions in Java, server pages, and the other languages that name Java methods as Java does.
const EMBEDDERS: [&str; 23] = [
    "jj", "jjt", "jtb", "g", "g3", "g4", "y", "flex", "jflex", "cup", // grammars
    "jsp", "jspx", "jspf", "tag", "tagx", // server pages
    "groovy", "scala", "clj", "aj", "xtend", "kt", "kts", "gradle",
];

/// Those of them where `it.name` is a call of `it.getName()`, and `it.name = value` one of `it.setName(value)`.
/// source: groovy-lang.org/objectorientation.html, "Properties"; kotlinlang.org/docs/java-interop.html, "Getters and
/// setters"; Jakarta Expression Language 5.0 §1.5, on the page.
const WITH_PROPERTIES: [&str; 9] = [
    "gradle", "groovy", "kt", "kts", "jsp", "jspx", "jspf", "tag", "tagx",
];

/// Those of them where an operator is a call: `it[0]` one of `it.get(0)`.
const WITH_OPERATORS: [&str; 4] = ["gradle", "groovy", "kt", "kts"];
/// source: kotlinlang.org/docs/operator-overloading.html, kotlinlang.org/docs/delegated-properties.html;
/// groovy-lang.org/operators.html, "Operator overloading"
const OPERATORS: [&str; 50] = [
    "and",
    "asBoolean",
    "asType",
    "bitwiseNegate",
    "call",
    "compareTo",
    "contains",
    "dec",
    "div",
    "divAssign",
    "equals",
    "get",
    "getAt",
    "getValue",
    "implies",
    "inc",
    "invoke",
    "isCase",
    "isNotCase",
    "leftShift",
    "minus",
    "minusAssign",
    "mod",
    "modAssign",
    "multiply",
    "negative",
    "next",
    "not",
    "or",
    "plus",
    "plusAssign",
    "positive",
    "power",
    "previous",
    "provideDelegate",
    "putAt",
    "rangeTo",
    "rangeUntil",
    "rem",
    "remAssign",
    "remainder",
    "rightShift",
    "rightShiftUnsigned",
    "set",
    "setValue",
    "times",
    "timesAssign",
    "unaryMinus",
    "unaryPlus",
    "xor",
];

/// How many values a declaration of Kotlin may take apart: `val (a, b) = it` calls `component1()` and `component2()`.
/// source: a policy value; kotlinlang.org/docs/destructuring-declarations.html gives no bound.
const MOST_COMPONENTS: usize = 64;

/// Files that say to a build or to a framework which classes of the project to use: a jOOQ converter or a JAXB binding
/// in the generated code, a bean of Spring.
const SETTINGS: [&str; 4] = ["xml", "xjb", "xsd", "wsdl"];

/// A template of Java sources, by the end of its name: `Client.java.ftl`.
const TEMPLATE: &str = ".java.";

/// What stands for every name: the text could not be read.
pub(crate) const ANY: &str = "*";

/// What stands for every name with a letter outside of ASCII: the text held bytes that are no UTF-8, and each of them
/// left this mark. The encodings that a mended text comes from keep the ASCII letters.
pub(crate) const LOST: &str = "\u{FFFD}";

/// Whether the text shows none of its names: each character of UTF-16 or UTF-32 puts a NUL beside an ASCII letter.
pub(crate) fn is_of_wide_characters(text: &str) -> bool {
    text.contains('\0')
}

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

/// Whether the index reads this path, or the source of the node with this id, as one of Java: by its extension, in any case.
pub(crate) fn is_source(path_or_id: &str) -> bool {
    let path = path_or_id.split("::").next().unwrap_or(path_or_id);
    extension(path).eq_ignore_ascii_case("java")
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
    let text = text.filter(|it| !is_of_wide_characters(it));
    let extension = extension(path);
    let is_settings = SETTINGS.contains(&extension);
    let read = if is_settings { settings } else { names };
    let mut mentions = text.map_or_else(|| vec![ANY.into()], read);
    if WITH_PROPERTIES.contains(&extension) {
        with_accessors(&mut mentions);
    }
    if WITH_OPERATORS.contains(&extension) {
        mentions.extend(OPERATORS.map(Name::from));
        mentions.extend((1..=MOST_COMPONENTS).map(|it| Name::from(format!("component{it}"))));
    }
    let build = super::build_file::is_one(path).then(|| {
        text.map_or_else(super::BuildFile::of_any, |it| {
            super::build_file::read(path, it)
        })
    });
    Unit {
        mentions,
        build,
        ..Unit::default()
    }
}

impl Unit {
    /// Whether it stands for a file that was not read, as [`unread`] gives it without a text.
    pub(crate) fn is_unread(&self) -> bool {
        self.types.is_empty() && matches!(&self.mentions[..], [it] if **it == *ANY)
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
    // XML allows space on both sides of the sign (XML 1.0 §2.3, `Eq`).
    for (at, end) in text.match_indices("ethod") {
        let Some(value) = text[at + end.len()..].trim_start().strip_prefix('=') else {
            continue;
        };
        let value = value.trim_start().trim_start_matches(['"', '\'']);
        let length = value.find(|c: char| !is_part(c)).unwrap_or(value.len());
        found.extend(value[..length].split('.'));
    }
    let is_other = |c: char| !c.is_ascii() && !c.is_alphanumeric();
    found.extend(text.contains(is_other).then_some(LOST));
    found
        .into_iter()
        .filter(|it| !it.is_empty())
        .map(Name::from)
        .collect()
}

/// The text with each `\\u006d` as the letter that it stands for (JLS §3.3): a backslash after an even number of others, one
/// `u` or more, and four digits.
pub(super) fn unescaped(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains("\\u") {
        return text.into();
    }
    let (mut found, mut rest) = (String::with_capacity(text.len()), text);
    while let Some(at) = rest.find('\\') {
        found.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let digits = after.trim_start_matches('u');
        let code = digits.get(..4).filter(|_| digits.len() < after.len());
        let letter = code.and_then(|it| u32::from_str_radix(it, 16).ok());
        if let Some(letter) = letter.and_then(char::from_u32) {
            found.push(letter);
            rest = &digits[4..];
            continue;
        }
        // The one after it is escaped, and starts nothing.
        let pair = after.strip_prefix('\\');
        found.push_str(if pair.is_some() { "\\\\" } else { "\\" });
        rest = pair.unwrap_or(after);
    }
    found.push_str(rest);
    found.into()
}

/// Every identifier (JLS §3.8) of the text, sorted, and the names that a statement may leave out.
pub(super) fn names(text: &str) -> Vec<Name> {
    let is_part = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let words = text.split(|c| !is_part(c));
    let named = words.filter(|it| it.starts_with(|c: char| !c.is_ascii_digit()));
    // An accent of its own, as in `n\u{303}`, is a part of a name for Java, and none here: a name may have lost it.
    let is_other = |c: char| !c.is_ascii() && !c.is_alphanumeric();
    let lost = text.contains(is_other).then_some(LOST);
    let all: BTreeSet<&str> = named.chain(UNNAMED).chain(lost).collect();
    all.into_iter().map(Name::from).collect()
}
