//! The release of Java in a build script of Gradle (see `java_release`).
use super::java_release::{number, JavaRelease};
use super::Name;

/// What stands before a value in a build file of Gradle.
const KEYS: [&str; 6] = [
    "sourceCompatibility",
    "targetCompatibility",
    "JavaLanguageVersion.of",
    "jvmToolchain",
    "options.release",
    "--release",
];
/// The blocks whose settings are those of every source of a module.
const WHOLE: [&str; 15] = [
    "java",
    "kotlin",
    "toolchain",
    "options",
    "project",
    "tasks",
    "compileJava",
    "tasks.compileJava",
    "tasks.withType(JavaCompile)",
    "tasks.withType<JavaCompile>",
    "plugins.withId(java)",
    "pluginManager.withPlugin(java)",
    "configure<JavaPluginExtension>",
    "extensions.configure<JavaPluginExtension>",
    "extensions.configure(JavaPluginExtension)",
];
/// What may stand before one of [`KEYS`] in its statement, when that is for every source of a module.
const BEFORE_A_KEY: [&str; 7] = [
    "",
    "java.",
    "project.",
    "compileJava.",
    "tasks.compileJava.",
    "languageVersion=",
    "languageVersion.set(",
];
/// Those whose settings are also those of the modules below; of the second, only those.
pub(super) const ALL: &str = "allprojects";
pub(super) const BELOW: &str = "subprojects";

pub(super) fn read_gradle(text: &str) -> JavaRelease {
    let text = code_of(text);
    // The API of Android is another one, whatever the language.
    let mut found = JavaRelease {
        is_open: text.contains("android"),
        ..JavaRelease::default()
    };
    let mut blocks: Vec<Block> = Vec::new();
    let mut from = 0;
    for (at, it) in text.match_indices(ends_a_statement) {
        let statement = &text[from..at];
        found.of_statement(statement, blocks.last());
        from = at + 1;
        match it {
            "{" => blocks.push(Block::of(&head(statement), blocks.last())),
            "}" => drop(blocks.pop()),
            _ => {}
        }
    }
    found.of_statement(&text[from..], blocks.last());
    found
}

fn ends_a_statement(it: char) -> bool {
    "{};\n".contains(it)
}

/// The head of a block in the one form that [`WHOLE`] has.
pub(super) fn head(text: &str) -> String {
    let kept = text.trim().chars();
    let kept: String = kept
        .filter(|it| !it.is_whitespace() && !matches!(it, '"' | '\''))
        .collect();
    let kept = kept.trim_end_matches(".configureEach");
    kept.trim_end_matches(".all")
        .trim_end_matches("()")
        .to_owned()
}

/// A launcher runs what another compiler has made.
fn is_run(text: &str) -> bool {
    text.contains("launcherFor") || text.contains("Launcher")
}

/// A block of a script, with what those around it say. It is made once from the one around it: to ask each of them at
/// each statement would grow with the square of a script of many `{`.
#[derive(Debug, Clone, Copy)]
struct Block {
    is_of_options: bool,
    is_run: bool,
    /// The outermost one that speaks of the modules below.
    below: Option<&'static str>,
    /// Each block speaks of every source of a module.
    is_whole: bool,
}

impl Block {
    const NONE: Block = Block {
        is_of_options: false,
        is_run: false,
        below: None,
        is_whole: true,
    };

    fn of(head: &str, around: Option<&Block>) -> Block {
        let around = around.copied().unwrap_or(Block::NONE);
        let below = [ALL, BELOW].into_iter().find(|it| *it == head);
        Block {
            is_of_options: head.ends_with("options"),
            is_run: around.is_run || is_run(head),
            below: around.below.or(below),
            is_whole: around.is_whole && (below.is_some() || WHOLE.contains(&head)),
        }
    }
}

/// The script without its comments. A text in quotes starts none: `'**/*.java'`, `"https://a.b"`.
/// source: docs.groovy-lang.org, "Syntax", §1 and §4; kotlinlang.org, "Strings".
pub(super) fn code_of(text: &str) -> String {
    let mut code = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(['/', '"', '\'']) {
        let (before, from) = rest.split_at(at);
        code.push_str(before);
        let (end, is_comment) = if let Some(inside) = from.strip_prefix("/*") {
            let end = inside.find("*/").map_or(from.len(), |it| it + 4);
            (end, true)
        } else if from.starts_with("//") {
            (from.find('\n').unwrap_or(from.len()), true)
        } else {
            (end_of_quoted(from), false)
        };
        code.push_str(if is_comment { " " } else { &from[..end] });
        rest = &from[end..];
    }
    code + rest
}

/// Where what `from` starts with ends: a text in quotes, or a sign that is no quote.
pub(super) fn end_of_quoted(from: &str) -> usize {
    let long = ["\"\"\"", "'''"];
    match long.into_iter().find(|it| from.starts_with(it)) {
        Some(quotes) => {
            let inside = from[quotes.len()..].find(quotes);
            inside.map_or(from.len(), |it| it + 2 * quotes.len())
        }
        None => end_of_text(from),
    }
}

/// Where the text in quotes that `from` starts with ends, at the latest with its line; after the first sign when it is
/// no quote.
fn end_of_text(from: &str) -> usize {
    let mut signs = from.char_indices();
    let quote = signs.next().map(|it| it.1).filter(|it| *it != '/');
    let mut is_escaped = false;
    for (at, it) in signs.take_while(|_| quote.is_some()) {
        match it {
            '\n' => return at,
            _ if is_escaped => is_escaped = false,
            '\\' => is_escaped = true,
            _ if Some(it) == quote => return at + 1,
            _ => {}
        }
    }
    if quote.is_some() {
        from.len()
    } else {
        1
    }
}

impl JavaRelease {
    fn of_statement(&mut self, text: &str, block: Option<&Block>) {
        let block = block.copied().unwrap_or(Block::NONE);
        let of_options = text.trim_start().strip_prefix("release");
        let of_options = of_options.filter(|_| block.is_of_options);
        let keyed = KEYS.iter().filter_map(|it| Some(text.split_once(it)?.1));
        if block.is_run || is_run(text) {
            return;
        }
        let start = KEYS.iter().filter_map(|it| text.find(it)).min();
        let before = head(&text[..start.unwrap_or(0)]);
        let is_whole = block.is_whole && BEFORE_A_KEY.contains(&&*before);
        for value in keyed.chain(of_options) {
            let Some(value) = gradle_value(value) else {
                self.is_open = true;
                continue;
            };
            match block.below {
                _ if !is_whole => self.in_part.push(value),
                Some(it) => {
                    self.below.push(value.clone());
                    if it == ALL {
                        self.asked.push(value);
                    }
                }
                None => self.asked.push(value),
            }
        }
    }
}

/// `= JavaVersion.VERSION_1_8`, `.set(17)`, `('11')`.
fn gradle_value(text: &str) -> Option<Name> {
    let text = text.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '=' | '(' | ','));
    let text = text.strip_prefix(".set(").unwrap_or(text);
    let text = ["JavaVersion.toVersion(", "JavaVersion.", "VERSION_"]
        .iter()
        .fold(text, |text, it| text.strip_prefix(it).unwrap_or(text));
    let text = text.trim_start_matches(['"', '\'']);
    let end = text.find(|c: char| !c.is_ascii_digit() && !matches!(c, '_' | '.'));
    let (value, rest) = text.split_at(end.unwrap_or(text.len()));
    let value = value.replace('_', ".");
    number(&value)?;
    let rest = rest.trim_start_matches(['"', '\'', ')', ' ', '\t', '\r', ';', ']', ',']);
    // An expression goes on after it.
    rest.is_empty().then(|| value.as_str().into())
}
