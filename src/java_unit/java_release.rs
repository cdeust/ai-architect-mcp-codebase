//! The release of Java that a build file asks its compiler for. It says which API the sources see: a project for Java 17 has
//! no `List.getFirst()`. A compiler for `source` and `target` has the API of its own JDK, which is never an older one, and
//! one for `release` that of the release. So the value is the oldest API that the sources may see.
//! source: maven.apache.org/plugins/maven-compiler-plugin, "compile"; docs.gradle.org, "Building Java & JVM projects",
//! "Targeting a specific Java version"; docs.oracle.com, "javac", `--release`.
use super::build_file::{between, without};
use super::Name;
use serde::{Deserialize, Serialize};

/// What one build file says of it, each value as it is written: `17`, `1.8`, `${java.version}`.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct JavaRelease {
    /// For every source of the module.
    pub(crate) asked: Vec<Name>,
    /// One of these is what the plugin of Maven calls `release`.
    pub(crate) has_release: bool,
    /// For some of them, or under a condition: these only lower the answer.
    pub(crate) in_part: Vec<Name>,
    /// For the modules below this one, when that is another list: Gradle has `subprojects { .. }`.
    pub(crate) below: Vec<Name>,
    /// The properties of Maven that may give a value, and whether only some profile sets it.
    pub(crate) properties: Vec<(Name, Name, bool)>,
    /// It asks in a way that is not read.
    pub(crate) is_open: bool,
}

/// A release before 8 is this one: no table has its API.
const BEFORE: u8 = 0;
/// The first release that the table of the API tells from the others.
const FIRST: u8 = 8;
/// The properties that the plugin of the compiler reads, those of the sources of the module first.
const READ: [&str; 3] = [
    "maven.compiler.release",
    "maven.compiler.source",
    "maven.compiler.target",
];
const READ_BY_TESTS: [&str; 3] = [
    "maven.compiler.testRelease",
    "maven.compiler.testSource",
    "maven.compiler.testTarget",
];

/// `17`, `"17"` and `1.8`.
fn number(text: &str) -> Option<u8> {
    let text = text.trim().trim_matches(['"', '\'']);
    let text = text.strip_prefix("1.").unwrap_or(text);
    let found: u8 = text.strip_suffix(".0").unwrap_or(text).parse().ok()?;
    Some(if found < FIRST { BEFORE } else { found })
}

/// What the last `pom.xml` of a chain inherits from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Parent {
    Nothing,
    /// The one of Spring Boot, which gives `java.version` to the compiler as its `release`.
    Spring,
    /// One that is not in the repository. It may ask for a `release`, which counts before every `source` and `target`.
    Unread,
}

/// The oldest release that the sources of a module of Maven may see. `chain`: what its build file says, then those that it
/// inherits from, the nearest first. None when they do not say.
pub(crate) fn of_maven(chain: &[&JavaRelease], parent: Parent) -> Option<u8> {
    let mut asked: Vec<u8> = Vec::new();
    for it in chain {
        if it.is_open {
            return None;
        }
        for it in &it.asked {
            asked.push(value(chain, it, 0)?);
        }
    }
    let spring = (parent == Parent::Spring).then_some("java.version");
    for name in READ.into_iter().chain(spring) {
        if let Some(text) = property(chain, name) {
            asked.push(value(chain, text, 0)?);
        }
    }
    let mut decides = [READ[0]].into_iter().chain(spring);
    let is_told = chain.iter().any(|it| it.has_release)
        || decides.any(|it| property(chain, it).is_some())
        || parent == Parent::Nothing;
    let least = asked.iter().min().copied().filter(|_| is_told)?;
    let of_tests = READ_BY_TESTS.iter().filter_map(|it| property(chain, it));
    let in_part = chain
        .iter()
        .flat_map(|it| it.in_part.iter().map(|it| &**it));
    let mut all = in_part.chain(of_tests).map(|it| value(chain, it, 0));
    all.try_fold(least, |least, it| Some(least.min(it?)))
}

/// The value that the nearest build file gives to a property in every case.
fn property<'c>(chain: &[&'c JavaRelease], name: &str) -> Option<&'c str> {
    let mut all = chain.iter().flat_map(|it| &it.properties);
    let found = all.find(|it| *it.0 == *name && !it.2)?;
    Some(&found.1)
}

/// How many properties may stand between one and its value.
const DEEPEST: u8 = 8;

/// The least number that a text stands for, whichever profile is active.
fn value(chain: &[&JavaRelease], text: &str, depth: u8) -> Option<u8> {
    let text = text.trim();
    let Some(name) = text.strip_prefix("${").and_then(|it| it.strip_suffix('}')) else {
        return number(text);
    };
    if depth >= DEEPEST {
        return None;
    }
    let least = value(chain, property(chain, name)?, depth + 1)?;
    let all = chain.iter().flat_map(|it| &it.properties);
    let mut maybe = all.filter(|it| it.2 && *it.0 == *name);
    maybe.try_fold(least, |least, it| {
        Some(least.min(value(chain, &it.1, depth + 1)?))
    })
}

/// The oldest release that the sources of a module of Gradle may see. `own`: what its build files say. `around`: what those
/// of the directories above say, and the scripts that any build file may apply.
pub(crate) fn of_gradle(own: &[&JavaRelease], around: &[&JavaRelease]) -> Option<u8> {
    let all = || own.iter().chain(around);
    if all().any(|it| it.is_open) {
        return None;
    }
    let asked = own.iter().flat_map(|it| &it.asked);
    let asked = asked.chain(around.iter().flat_map(|it| &it.below));
    let least = asked.map(|it| number(it)).min()??;
    let in_part = all().flat_map(|it| it.in_part.iter().chain(&it.below));
    let in_part = in_part.chain(around.iter().flat_map(|it| &it.asked));
    in_part
        .map(|it| number(it))
        .try_fold(least, |least, it| Some(least.min(it?)))
}

/// `text`: a `pom.xml` without its comments.
pub(super) fn read_maven(text: &str) -> JavaRelease {
    let (start, end) = ("<profiles>", "</profiles>");
    let (own, profiles) = (without(text, start, end), between(text, start, end));
    let mut found = JavaRelease {
        is_open: text.contains("--release"),
        ..JavaRelease::default()
    };
    found.of_poms(&own, false);
    found.of_poms(profiles.unwrap_or_default(), true);
    found
}

impl JavaRelease {
    fn of_poms(&mut self, text: &str, is_of_profile: bool) {
        for block in text.split("<properties>").skip(1) {
            let block = block.split("</properties>").next().unwrap_or(block);
            for (name, value) in elements(block) {
                if number(value).is_some() || value.starts_with("${") || is_read(name) {
                    let property = (name.into(), value.into(), is_of_profile);
                    self.properties.push(property);
                    // A profile may set what no build file sets otherwise.
                    if is_of_profile && is_read(name) {
                        self.in_part.push(value.into());
                    }
                }
            }
        }
        for block in text.split("<plugin>").skip(1) {
            let block = block.split("</plugin>").next().unwrap_or(block);
            if !block.contains("<artifactId>maven-compiler-plugin</artifactId>") {
                continue;
            }
            let (start, end) = ("<executions>", "</executions>");
            let always = without(block, start, end);
            let main = ["release", "source", "target"];
            let of_tests = ["testRelease", "testSource", "testTarget"];
            let some = between(block, start, end).unwrap_or_default();
            let asked = written(&always, main);
            if is_of_profile {
                self.in_part.extend(asked);
            } else {
                self.has_release |= elements(&always).any(|it| it.0 == "release");
                self.asked.extend(asked);
            }
            self.in_part.extend(written(&always, of_tests));
            self.in_part.extend(written(some, main));
            self.in_part.extend(written(some, of_tests));
        }
    }
}

fn is_read(name: &str) -> bool {
    READ.contains(&name) || READ_BY_TESTS.contains(&name)
}

fn written<'t>(text: &'t str, names: [&'t str; 3]) -> impl Iterator<Item = Name> + 't {
    elements(text)
        .filter(move |it| names.contains(&it.0))
        .map(|it| it.1.into())
}

/// Each `<name>text</name>` without an element inside.
fn elements(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.split('<')
        .zip(text.split('<').skip(1))
        .filter_map(|(open, close)| {
            let (name, value) = open.split_once('>')?;
            let close = close.strip_prefix('/')?;
            close.starts_with(name).then_some((name, value.trim()))
        })
}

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
const ALL: &str = "allprojects";
const BELOW: &str = "subprojects";

pub(super) fn read_gradle(text: &str) -> JavaRelease {
    let text = without(text, "/*", "*/");
    let code = |line: &'_ str| -> String {
        // `https://` starts no comment.
        let mut starts = line.match_indices("//");
        let end = starts.find(|it| !line[..it.0].ends_with(':'));
        line[..end.map_or(line.len(), |it| it.0)].to_owned() + "\n"
    };
    let text: String = text.lines().map(code).collect();
    // The API of Android is another one, whatever the language.
    let mut found = JavaRelease {
        is_open: text.contains("android"),
        ..JavaRelease::default()
    };
    let mut blocks: Vec<String> = Vec::new();
    let mut from = 0;
    for (at, it) in text.match_indices(ends_a_statement) {
        let statement = &text[from..at];
        found.of_statement(statement, &blocks);
        from = at + 1;
        match it {
            "{" => blocks.push(head(statement)),
            "}" => drop(blocks.pop()),
            _ => {}
        }
    }
    found.of_statement(&text[from..], &blocks);
    found
}

fn ends_a_statement(it: char) -> bool {
    "{};\n".contains(it)
}

/// The head of a block in the one form that [`WHOLE`] has.
fn head(text: &str) -> String {
    let kept = text.trim().chars();
    let kept: String = kept
        .filter(|it| !it.is_whitespace() && !matches!(it, '"' | '\''))
        .collect();
    let kept = kept.trim_end_matches(".configureEach");
    kept.trim_end_matches(".all")
        .trim_end_matches("()")
        .to_owned()
}

impl JavaRelease {
    fn of_statement(&mut self, text: &str, blocks: &[String]) {
        let is_of_options = blocks.last().is_some_and(|it| it.ends_with("options"));
        let of_options = text.trim_start().strip_prefix("release");
        let of_options = of_options.filter(|_| is_of_options);
        let keyed = KEYS.iter().filter_map(|it| Some(text.split_once(it)?.1));
        // A launcher runs what another compiler has made.
        let is_run = |it: &str| it.contains("launcherFor") || it.contains("Launcher");
        if is_run(text) || blocks.iter().any(|it| is_run(it)) {
            return;
        }
        let is_below = |it: &String| it == ALL || it == BELOW;
        let below = blocks.iter().find(|it| is_below(it));
        let mut around = blocks.iter();
        let is_whole = around.all(|it| is_below(it) || WHOLE.contains(&&**it));
        let start = KEYS.iter().filter_map(|it| text.find(it)).min();
        let before = head(&text[..start.unwrap_or(0)]);
        let is_whole = is_whole && BEFORE_A_KEY.contains(&&*before);
        for value in keyed.chain(of_options) {
            let Some(value) = gradle_value(value) else {
                self.is_open = true;
                continue;
            };
            match below {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn maven(pom: &str) -> Option<u8> {
        of_maven(&[&read_maven(pom)], Parent::Nothing)
    }

    fn compiler(settings: &str) -> String {
        format!("<build><plugins><plugin><artifactId>maven-compiler-plugin</artifactId>{settings}</plugin></plugins></build>")
    }

    #[test]
    fn a_pom_says_the_release_in_each_of_its_ways() {
        let property = |name: &str, value: &str| {
            maven(&format!(
                "<properties><{name}>{value}</{name}></properties>"
            ))
        };
        assert_eq!(property("maven.compiler.release", "17"), Some(17));
        assert_eq!(property("maven.compiler.source", "1.8"), Some(8));
        assert_eq!(property("maven.compiler.target", "1.6"), Some(0));
        assert_eq!(property("maven.compiler.release", "${unread}"), None);
        assert_eq!(property("maven.compiler.testRelease", "17"), None);
        assert_eq!(property("java.version", "17"), None);
        let own = compiler("<configuration><source>11</source><target>11</target></configuration>");
        assert_eq!(maven(&own), Some(11));
        let named = "<properties><jdk>17</jdk></properties>".to_owned()
            + &compiler("<configuration><release>${jdk}</release></configuration>");
        assert_eq!(maven(&named), Some(17));
        // Another plugin has a `source` too, and an execution is for some sources.
        let other = "<plugin><artifactId>maven-javadoc-plugin</artifactId><configuration><source>17</source></configuration></plugin>";
        assert_eq!(maven(other), None);
        let some = "<executions><execution><configuration><release>9</release></configuration></execution></executions>";
        assert_eq!(maven(&compiler(some)), None);
        let both = compiler(&format!(
            "<configuration><release>17</release></configuration>{some}"
        ));
        assert_eq!(maven(&both), Some(9));
    }

    #[test]
    fn a_profile_only_lowers_the_release() {
        let profile = "<profiles><profile><properties><jdk>11</jdk><maven.compiler.release>17</maven.compiler.release></properties></profile></profiles>";
        assert_eq!(maven(profile), None);
        let own = "<properties><jdk>21</jdk><maven.compiler.source>${jdk}</maven.compiler.source></properties>";
        assert_eq!(maven(own), Some(21));
        assert_eq!(maven(&format!("{own}{profile}")), Some(11));
    }

    #[test]
    fn a_pom_inherits_the_release_and_may_give_another() {
        let parent = "<properties><jdk>11</jdk><maven.compiler.release>${jdk}</maven.compiler.release></properties>";
        let own = "<properties><jdk>17</jdk></properties>";
        let (parent, own) = (read_maven(parent), read_maven(own));
        assert_eq!(of_maven(&[&parent], Parent::Nothing), Some(11));
        assert_eq!(of_maven(&[&own, &parent], Parent::Nothing), Some(17));
        let boot = read_maven("<properties><java.version>21</java.version></properties>");
        assert_eq!(of_maven(&[&boot], Parent::Spring), Some(21));
        assert_eq!(of_maven(&[&boot], Parent::Unread), None);
    }

    /// Maven 3 with `spring-boot-starter-parent` 3: `release` is 17 there when no one writes `java.version`, and `javac`
    /// reads no `source` beside a `release`.
    #[test]
    fn a_parent_that_is_not_read_may_ask_for_an_older_release() {
        let source = read_maven(
            "<properties><maven.compiler.source>21</maven.compiler.source></properties>",
        );
        assert_eq!(of_maven(&[&source], Parent::Nothing), Some(21));
        assert_eq!(of_maven(&[&source], Parent::Spring), None);
        assert_eq!(of_maven(&[&source], Parent::Unread), None);
        let release = read_maven(
            "<properties><maven.compiler.release>21</maven.compiler.release></properties>",
        );
        assert_eq!(of_maven(&[&release], Parent::Unread), Some(21));
        let plugin = read_maven(&compiler(
            "<configuration><release>21</release></configuration>",
        ));
        assert_eq!(of_maven(&[&plugin], Parent::Unread), Some(21));
    }

    fn gradle(text: &str) -> Option<u8> {
        of_gradle(&[&read_gradle(text)], &[])
    }

    #[test]
    fn a_script_of_gradle_says_the_release_in_each_of_its_ways() {
        for (text, release) in [
            ("sourceCompatibility = 17", 17),
            ("repositories { maven { url 'https://a.b/c' } }\nsourceCompatibility = '1.8' // 21", 8),
            ("java { sourceCompatibility = JavaVersion.VERSION_1_8; targetCompatibility = JavaVersion.VERSION_11 }", 8),
            ("java {\n toolchain {\n languageVersion = JavaLanguageVersion.of(21)\n }\n}", 21),
            ("java { toolchain { languageVersion.set(JavaLanguageVersion.of(17)) } }", 17),
            ("kotlin { jvmToolchain(17) }", 17),
            ("tasks.withType<JavaCompile>().configureEach { options.release.set(11) }", 11),
            ("tasks.withType(JavaCompile) { options { release = 11 } }", 11),
            ("sourceCompatibility = 17\ncompileTestJava { options.release = 11 }", 11),
            ("allprojects { sourceCompatibility = 17 }", 17),
        ] {
            assert_eq!(gradle(text), Some(release), "{text}");
        }
        for text in [
            "",
            "sourceCompatibility = javaVersion",
            "sourceCompatibility = 17 + x",
            "compileTestJava { options.release = 17 }",
            "compileTestJava.sourceCompatibility = 17",
            "if (wide) { sourceCompatibility = 17 }",
            "sourceCompatibility = wide ? 17 : 11",
            "subprojects { sourceCompatibility = 17 }",
            "sourceCompatibility = 17\noptions.compilerArgs += ['--release', '8']",
            "android { compileOptions { sourceCompatibility = 17 } }",
            "sourceCompatibility = 17\nandroid { }",
            "run { javaLauncher = javaToolchains.launcherFor { languageVersion = JavaLanguageVersion.of(21) } }",
        ] {
            assert_eq!(gradle(text), None, "{text}");
        }
    }

    #[test]
    fn a_script_above_says_the_release_of_the_modules_below() {
        let above = |text: &str| of_gradle(&[], &[&read_gradle(text)]);
        assert_eq!(above("subprojects { sourceCompatibility = 17 }"), Some(17));
        assert_eq!(
            above("allprojects { java { sourceCompatibility = 17 } }"),
            Some(17)
        );
        assert_eq!(above("sourceCompatibility = 17"), None);
        let own = read_gradle("sourceCompatibility = 21");
        let outer = read_gradle("subprojects { sourceCompatibility = 11 }");
        assert_eq!(of_gradle(&[&own], &[&outer]), Some(11));
    }
}
