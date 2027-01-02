//! The release of Java that a build file asks its compiler for. It says which API the sources see: a project for Java 17 has
//! no `List.getFirst()`. A compiler for `source` and `target` has the API of its own JDK, which is never an older one, and
//! one for `release` that of the release. So the value is the oldest API that the sources may see.
//! source: maven.apache.org/plugins/maven-compiler-plugin, "compile"; docs.gradle.org, "Building Java & JVM projects",
//! "Targeting a specific Java version"; docs.oracle.com, "javac", `--release`.
use super::build_file::{between, without};
use super::Name;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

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
pub(super) fn number(text: &str) -> Option<u8> {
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

/// How many properties and values one answer may ask. Past them the release counts as unread.
/// source: a policy value, far over what a build has: a `pom.xml` gives the compiler one number, in one property or two.
const MOST_ASKED: usize = 4_096;

/// What one `pom.xml` says of the release, each value once: every module that inherits from it asks it again.
pub(crate) struct Told<'r> {
    is_open: bool,
    has_release: bool,
    asked: Vec<&'r str>,
    in_part: Vec<&'r str>,
    /// The first value that it gives to a property in every case.
    always: HashMap<&'r str, &'r str>,
    /// Those of the profiles.
    maybe: HashMap<&'r str, Vec<&'r str>>,
}

impl<'r> Told<'r> {
    pub(crate) fn of(it: &'r JavaRelease) -> Self {
        let (mut always, mut maybe) = (HashMap::new(), HashMap::<_, Vec<_>>::new());
        let mut seen = HashSet::new();
        for (name, value, is_of_profile) in &it.properties {
            if !is_of_profile {
                always.entry(&**name).or_insert(&**value);
            } else if seen.insert((name, value)) {
                maybe.entry(&**name).or_default().push(&**value);
            }
        }
        Told {
            is_open: it.is_open,
            has_release: it.has_release,
            asked: once_each(&it.asked),
            in_part: once_each(&it.in_part),
            always,
            maybe,
        }
    }
}

fn once_each(texts: &[Name]) -> Vec<&str> {
    let mut seen = HashSet::new();
    let texts = texts.iter().map(|it| &**it);
    texts.filter(|it| seen.insert(*it)).collect()
}

/// The oldest release that the sources of a module of Maven may see. `chain`: what its build file says, then those that it
/// inherits from, the nearest first. None when they do not say.
pub(crate) fn of_maven(chain: &[&Told], parent: Parent) -> Option<u8> {
    if chain.iter().any(|it| it.is_open) {
        return None;
    }
    let always = |name: &str| chain.iter().find_map(|it| it.always.get(name).copied());
    let has = |name: &&str| always(name).is_some();
    let spring = (parent == Parent::Spring).then_some("java.version");
    // By its name, so that a profile that gives it another value counts too.
    let named: Vec<&str> = READ.into_iter().chain(spring).filter(has).collect();
    let mut decides = [READ[0]].into_iter().chain(spring);
    let is_told = chain.iter().any(|it| it.has_release)
        || decides.any(|it| has(&it))
        || parent == Parent::Nothing;
    let asked = || chain.iter().flat_map(|it| &it.asked);
    if !is_told || named.is_empty() && asked().next().is_none() {
        return None;
    }
    let of_tests = READ_BY_TESTS.iter().filter_map(|it| always(it));
    let in_part = chain.iter().flat_map(|it| &it.in_part);
    let texts = asked().chain(in_part).copied().chain(of_tests);
    least(chain, named, texts.take(MOST_ASKED + 1).collect())
}

/// The least number that these properties and these texts stand for, whichever profile is active. Each property is asked
/// once: with each of its values at each use, a few profiles made more steps than an index has time for.
fn least<'r>(chain: &[&Told<'r>], mut names: Vec<&'r str>, mut texts: Vec<&'r str>) -> Option<u8> {
    let (mut seen, mut read) = (HashSet::new(), 0);
    let mut least: Option<u8> = None;
    loop {
        while let Some(text) = texts.pop() {
            read += 1;
            if read > MOST_ASKED {
                return None;
            }
            let text = text.trim();
            match text.strip_prefix("${").and_then(|it| it.strip_suffix('}')) {
                Some(name) => names.push(name),
                None => {
                    let found = number(text)?;
                    least = Some(least.map_or(found, |it| it.min(found)));
                }
            }
        }
        let Some(name) = names.pop() else {
            return least;
        };
        if seen.insert(name) {
            // The value that the nearest build file gives.
            texts.push(chain.iter().find_map(|it| it.always.get(name))?);
            let maybe = chain.iter().filter_map(|it| it.maybe.get(name));
            texts.extend(maybe.flatten().take(MOST_ASKED + 1));
        }
    }
}

/// The oldest release of a list. None for an empty one, and no number when one of its values is not read.
#[derive(Debug, Default, Clone, Copy)]
struct Least(Option<Option<u8>>);

impl Least {
    fn of(values: &[Name]) -> Self {
        Least(values.iter().map(|it| number(it)).min())
    }

    fn and(self, other: Least) -> Self {
        match (self.0, other.0) {
            // What is not read comes before every number.
            (Some(a), Some(b)) => Least(Some(a.min(b))),
            (a, b) => Least(a.or(b)),
        }
    }
}

/// What the build files of Gradle of one directory, or of several, say of the release.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Oldest {
    is_open: bool,
    asked: Least,
    below: Least,
    in_part: Least,
}

impl Oldest {
    pub(crate) fn of(it: &JavaRelease) -> Self {
        Oldest {
            is_open: it.is_open,
            asked: Least::of(&it.asked),
            below: Least::of(&it.below),
            in_part: Least::of(&it.in_part),
        }
    }

    pub(crate) fn and(self, other: Oldest) -> Self {
        Oldest {
            is_open: self.is_open || other.is_open,
            asked: self.asked.and(other.asked),
            below: self.below.and(other.below),
            in_part: self.in_part.and(other.in_part),
        }
    }
}

/// The oldest release that the sources of a module of Gradle may see. `own`: what its build files say. `around`: what those
/// of the directories above say, and the scripts that any build file may apply.
pub(crate) fn of_gradle(own: Oldest, around: Oldest) -> Option<u8> {
    if own.is_open || around.is_open {
        return None;
    }
    let least = own.asked.and(around.below).0??;
    let in_part = own.in_part.and(own.below).and(around.in_part);
    match in_part.and(around.below).and(around.asked).0 {
        Some(it) => Some(least.min(it?)),
        None => Some(least),
    }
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

#[cfg(test)]
mod tests {
    use super::super::gradle_release::read_gradle;
    use super::*;

    fn of_chain(chain: &[&JavaRelease], parent: Parent) -> Option<u8> {
        let told: Vec<Told> = chain.iter().map(|it| Told::of(it)).collect();
        of_maven(&told.iter().collect::<Vec<_>>(), parent)
    }

    fn maven(pom: &str) -> Option<u8> {
        of_chain(&[&read_maven(pom)], Parent::Nothing)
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

    /// Review of #678: each property was asked again at each use, in as many steps as profiles to the power of the depth.
    #[test]
    fn a_property_is_asked_once_whatever_the_profiles() {
        let chain = |last: &str| -> String {
            let each = (0..60).map(|it| format!("<p{it}>${{p{}}}</p{it}>", it + 1));
            each.collect::<String>() + &format!("<p60>{last}</p60>")
        };
        let properties = |it: &str| format!("<properties>{it}</properties>");
        let of = |own: &str, last: &str| {
            let head = "<maven.compiler.release>${p0}</maven.compiler.release>";
            let profile = format!("<profile>{}</profile>", properties(&chain(last)));
            let profiles = format!("<profiles>{}</profiles>", profile.repeat(100));
            maven(&(properties(&format!("{head}{}", chain(own))) + &profiles))
        };
        assert_eq!([of("17", "17"), of("17", "11")], [Some(17), Some(11)]);
        assert_eq!([of("${p0}", "${p3}"), of("17", "${absent}")], [None; 2]);
    }

    #[test]
    fn a_pom_inherits_the_release_and_may_give_another() {
        let parent = "<properties><jdk>11</jdk><maven.compiler.release>${jdk}</maven.compiler.release></properties>";
        let own = "<properties><jdk>17</jdk></properties>";
        let (parent, own) = (read_maven(parent), read_maven(own));
        assert_eq!(of_chain(&[&parent], Parent::Nothing), Some(11));
        assert_eq!(of_chain(&[&own, &parent], Parent::Nothing), Some(17));
        let boot = read_maven("<properties><java.version>21</java.version></properties>");
        assert_eq!(of_chain(&[&boot], Parent::Spring), Some(21));
        assert_eq!(of_chain(&[&boot], Parent::Unread), None);
        // Maven gives `java.version` of the active profile to the same `release`.
        let profile = "<properties><java.version>21</java.version></properties><profiles><profile><properties><java.version>17</java.version></properties></profile></profiles>";
        assert_eq!(of_chain(&[&read_maven(profile)], Parent::Spring), Some(17));
    }

    /// Maven 3 with `spring-boot-starter-parent` 3: `release` is 17 there when no one writes `java.version`, and `javac`
    /// reads no `source` beside a `release`.
    #[test]
    fn a_parent_that_is_not_read_may_ask_for_an_older_release() {
        let source = read_maven(
            "<properties><maven.compiler.source>21</maven.compiler.source></properties>",
        );
        assert_eq!(of_chain(&[&source], Parent::Nothing), Some(21));
        assert_eq!(of_chain(&[&source], Parent::Spring), None);
        assert_eq!(of_chain(&[&source], Parent::Unread), None);
        let release = read_maven(
            "<properties><maven.compiler.release>21</maven.compiler.release></properties>",
        );
        assert_eq!(of_chain(&[&release], Parent::Unread), Some(21));
        let plugin = read_maven(&compiler(
            "<configuration><release>21</release></configuration>",
        ));
        assert_eq!(of_chain(&[&plugin], Parent::Unread), Some(21));
    }

    fn gradle(text: &str) -> Option<u8> {
        of_gradle(Oldest::of(&read_gradle(text)), Oldest::default())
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
            ("include '**/*.java'\nsourceCompatibility = 17\nexclude '**/*.kt'\ntasks.withType(JavaCompile) { options.release = 11 } /* 8 */", 11),
            ("/* it's */ sourceCompatibility = 17 // it's\ndef a = \"\\\"/*\"\ncompileTestJava { options.release = 11 }", 11),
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

    /// Review of #677: each statement asked every block around it, and a glob in quotes started a comment.
    #[test]
    fn a_script_of_many_blocks_is_read_once() {
        let deep = "java {\n".repeat(200_000);
        assert_eq!(
            gradle(&format!("{deep} sourceCompatibility = 17")),
            Some(17)
        );
        assert_eq!(
            gradle(&format!("x {{ {deep} sourceCompatibility = 17")),
            None
        );
    }

    #[test]
    fn a_script_above_says_the_release_of_the_modules_below() {
        let above = |text: &str| of_gradle(Oldest::default(), Oldest::of(&read_gradle(text)));
        assert_eq!(above("subprojects { sourceCompatibility = 17 }"), Some(17));
        assert_eq!(
            above("allprojects { java { sourceCompatibility = 17 } }"),
            Some(17)
        );
        assert_eq!(above("sourceCompatibility = 17"), None);
        let own = read_gradle("sourceCompatibility = 21");
        let outer = read_gradle("subprojects { sourceCompatibility = 11 }");
        assert_eq!(of_gradle(Oldest::of(&own), Oldest::of(&outer)), Some(11));
    }
}
