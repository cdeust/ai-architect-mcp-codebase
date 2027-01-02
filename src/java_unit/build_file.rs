//! The modules of the project that a build file puts before the compiler. The host system says which compilation units
//! are observable (JLS §7.3): with Maven or Gradle, those of the module and of its dependencies.
//! source: maven.apache.org/pom.html, "Dependencies" and "Inheritance"; docs.gradle.org, "Declaring dependencies between
//! projects", "Type-safe project accessors" and "Sharing build logic".
use super::gradle_release::read_gradle;
use super::java_release::{self, JavaRelease};
use super::Name;
use serde::{Deserialize, Serialize};

/// What one build file declares.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct BuildFile {
    /// What a `pom.xml` makes. Without a name for Gradle, which names a module by its directory.
    pub(crate) artifact: Artifact,
    /// The `pom.xml` whose dependencies it inherits.
    pub(crate) parent: Artifact,
    /// What it asks for, in the order of the text.
    pub(crate) uses: Vec<Use>,
    /// The artifacts of which it gives the version to the dependencies that write none. Maven tells them by their type and
    /// their classifier too: those that are not the classes of a module are left out, as they give no version to one.
    pub(crate) managed: Vec<Use>,
    /// The lists of versions that it imports: what one of them manages counts here too.
    /// source: maven.apache.org, "Introduction to the Dependency Mechanism", "Importing Dependencies"
    pub(crate) lists: Vec<Artifact>,
    /// The modules that it takes away from what its dependencies bring, by name; `*` for all.
    pub(crate) excluded: Vec<Name>,
    /// It may ask for others: it adds sources of its own choice, or computes a name.
    pub(crate) is_open: bool,
    /// The release of Java that it asks for.
    pub(crate) java: JavaRelease,
}

impl BuildFile {
    /// What stands for a file that was not read: it may ask for anything.
    pub(super) fn of_any() -> Self {
        BuildFile {
            is_open: true,
            java: JavaRelease {
                is_open: true,
                ..JavaRelease::default()
            },
            ..Self::default()
        }
    }
}

/// The coordinates of an artifact, each empty when it is not written.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Artifact {
    pub(crate) group: Name,
    pub(crate) name: Name,
    pub(crate) version: Name,
}

/// One dependency.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Use {
    /// For Gradle, only the name: the [`key`] of the module.
    pub(crate) of: Artifact,
    /// Only the tests see it.
    pub(crate) is_of_tests: bool,
    /// A module that depends on this one does not see it.
    pub(crate) is_kept: bool,
    /// It names another thing than the classes of the module: those of its tests, or a file of another kind. Or only some
    /// profile asks for it.
    pub(crate) is_special: bool,
}

/// Whether the file declares the dependencies of a module.
pub(super) fn is_one(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name == "pom.xml" || is_gradle(name)
}

/// Whether it does so in the language of Gradle.
pub(crate) fn is_gradle(path: &str) -> bool {
    path.ends_with(".gradle") || path.ends_with(".gradle.kts")
}

pub(super) fn read(path: &str, text: &str) -> BuildFile {
    if is_gradle(path) {
        gradle(text)
    } else {
        maven(text)
    }
}

fn maven(text: &str) -> BuildFile {
    let text = without(text, "<!--", "-->");
    let parent = between(&text, "<parent>", "</parent>").map(|it| artifact(it, None));
    let parent = parent.unwrap_or_default();
    let mut own = without(&text, "<parent>", "</parent>");
    let is_open = own.contains("<sourceDirectory>") || own.contains("add-source");
    for tag in ["build", "reporting", "exclusions", "properties"] {
        own = without(&own, &format!("<{tag}>"), &format!("</{tag}>"));
    }
    let profiles = between(&own, "<profiles>", "</profiles>").unwrap_or_default();
    let profiles = without(profiles, MANAGED.0, MANAGED.1);
    let managed = between(&own, MANAGED.0, MANAGED.1).unwrap_or_default();
    let (managed, own) = (dependencies(managed), without(&own, MANAGED.0, MANAGED.1));
    let own = without(&own, "<profiles>", "</profiles>");
    let head = own.split("<dependencies>").next().unwrap_or(&own);
    // A module has the group and the version of its parent, unless it writes its own.
    let found = artifact(head, None);
    let artifact = Artifact {
        group: some(&found.group, &parent.group),
        version: some(&found.version, &parent.version),
        name: found.name,
    };
    let places = (&artifact, &parent);
    let excluded = text.split("<exclusion>").skip(1).map(|it| {
        let it = it.split("</exclusion>").next().unwrap_or(it);
        between(it, "<artifactId>", "</artifactId>").map_or("*", str::trim)
    });
    let (lists, managed): (Vec<_>, Vec<_>) =
        managed.partition(|it| between(it, "<scope>", "</scope>").map(str::trim) == Some("import"));
    let managed = managed.into_iter().map(|it| dependency(it, places));
    let lists = lists.into_iter().map(|it| self::artifact(it, Some(places)));
    let mut uses: Vec<Use> = dependencies(&own)
        .map(|it| dependency(it, places))
        .collect();
    uses.extend(dependencies(&profiles).map(|it| Use {
        is_special: true,
        ..dependency(it, places)
    }));
    BuildFile {
        java: java_release::read_maven(&text),
        is_open: is_open || uses.iter().any(|it| it.of.name.contains('$')),
        managed: managed.filter(|it| !it.is_special).collect(),
        lists: lists.collect(),
        excluded: excluded.map(Name::from).collect(),
        uses,
        artifact,
        parent,
    }
}

const MANAGED: (&str, &str) = ("<dependencyManagement>", "</dependencyManagement>");

fn dependencies(text: &str) -> impl Iterator<Item = &str> {
    text.split("<dependency>").skip(1)
}

fn some(one: &Name, other: &Name) -> Name {
    if one.is_empty() { other } else { one }.clone()
}

/// The coordinates written in `text`. `places`: the module that writes them and its parent, for the properties that name
/// those of either.
/// source: maven.apache.org, "Introduction to the POM", "Project Interpolation and Variables"
fn artifact(text: &str, places: Option<(&Artifact, &Artifact)>) -> Artifact {
    let of = |tag: &str| {
        let found = between(text, &format!("<{tag}>"), &format!("</{tag}>"));
        found.map(str::trim).unwrap_or_default()
    };
    let (group, version) = (of("groupId"), of("version"));
    let read = |it: &str, one: fn(&Artifact) -> &Name| -> Name {
        let Some((own, parent)) = places else {
            return it.into();
        };
        match it {
            "${project.groupId}" | "${pom.groupId}" | "${groupId}" => one(own).clone(),
            "${project.version}" | "${pom.version}" | "${version}" => one(own).clone(),
            "${project.parent.groupId}" | "${project.parent.version}" => one(parent).clone(),
            _ => it.into(),
        }
    };
    Artifact {
        group: read(group, |it| &it.group),
        name: of("artifactId").into(),
        version: read(version, |it| &it.version),
    }
}

/// source: maven.apache.org, "Introduction to the Dependency Mechanism", "Dependency Scope": what is compiled sees all but
/// `test` and `runtime`, and only `compile` and `runtime` go on to who depends on it.
fn dependency(text: &str, places: (&Artifact, &Artifact)) -> Use {
    let text = text.split("</dependency>").next().unwrap_or(text);
    let of = |tag: &str| between(text, &format!("<{tag}>"), &format!("</{tag}>")).map(str::trim);
    let scope = of("scope").unwrap_or("compile");
    Use {
        of: artifact(text, Some(places)),
        is_of_tests: scope != "compile" && scope != "provided",
        is_kept: scope != "compile" || of("optional").is_some_and(|it| it != "false"),
        is_special: of("classifier").is_some() || of("type").is_some_and(|it| it != "jar"),
    }
}

fn gradle(text: &str) -> BuildFile {
    let mut found = BuildFile {
        java: read_gradle(text),
        ..BuildFile::default()
    };
    let is_path = |c: char| c.is_alphanumeric() || matches!(c, ':' | '-' | '_' | '.' | '/');
    let mut last = Use::default();
    for (at, start) in text.match_indices("project(") {
        let rest = text[at + start.len()..].trim_start();
        let rest = rest
            .strip_prefix("path")
            .map_or(rest, |it| it.trim_start_matches([' ', ':', '=']));
        match rest.strip_prefix(['"', '\'']) {
            Some(quoted) => {
                let end = quoted.find(|c| !is_path(c)).unwrap_or(quoted.len());
                found.is_open |= quoted[end..].starts_with('$');
                last = configured(&text[..at], &last);
                // `project(path: ':a', configuration: 'tests')` is another thing than the classes of the module.
                let more = quoted[end..].split(')').next().unwrap_or_default();
                last.is_special |= more.contains("configuration");
                found.uses.push(module(&quoted[..end], &last));
            }
            None => found.is_open = true,
        }
    }
    for (at, start) in text.match_indices("projects.") {
        let is_name = |c: char| c.is_alphanumeric() || c == '.' || c == '_';
        if text[..at].ends_with(is_name) {
            continue;
        }
        let rest = &text[at + start.len()..];
        let end = rest.find(|c| !is_name(c)).unwrap_or(rest.len());
        last = configured(&text[..at], &last);
        found
            .uses
            .push(module(&rest[..end].replace('.', ":"), &last));
    }
    found.is_open |= text.contains("srcDir");
    found.excluded = excluded(text);
    found
}

/// The modules that the script excludes, and everything for a dependency that brings nothing.
/// source: docs.gradle.org, "Excluding transitive dependencies"
fn excluded(text: &str) -> Vec<Name> {
    let of_line = |it: &str| it.split('\n').next().unwrap_or_default().to_owned();
    let lines = text.split("exclude").skip(1).map(of_line);
    let named = lines.filter_map(|it| {
        let rest = it.split_once("module")?.1;
        let quoted = rest.split(['"', '\'']).nth(1)?;
        Some(Name::from(quoted))
    });
    let brings_nothing = text.contains("ransitive").then(|| "*".into());
    named.chain(brings_nothing).collect()
}

/// What the configuration written before a dependency says of who sees it: `testImplementation(`. After a comma it is the
/// one of the dependency before. One that is not known here may be anything.
/// source: docs.gradle.org, "The Java Library Plugin", "The Java Library plugin configurations"
fn configured(before: &str, last: &Use) -> Use {
    let line = before.trim_end_matches([' ', '\t']);
    let inner = before.trim_end().strip_suffix('(').map(str::trim_end);
    let before = inner.unwrap_or(line);
    if before.ends_with(',') && before.trim_end_matches(',').trim_end().ends_with(')') {
        return last.clone();
    }
    let before = before.strip_suffix("rootProject.").unwrap_or(before);
    let before = before.trim_end_matches([' ', '\t', '(', '"', '\'']);
    let is_name = |c: char| c.is_alphanumeric() || c == '_';
    let start = before.trim_end_matches(is_name).len();
    let name = &before[start..];
    let is_of_tests = name.starts_with("test") || name.contains("Test");
    let goes_on = matches!(name, "api" | "compile" | "compileOnlyApi");
    let is_compiled = goes_on || matches!(name, "implementation" | "compileOnly");
    Use {
        is_of_tests,
        is_kept: !goes_on,
        is_special: name.ends_with("untimeOnly") || !is_compiled && !is_of_tests,
        ..Use::default()
    }
}

/// A module of the same build of Gradle, seen as `configured` says.
fn module(path: &str, configured: &Use) -> Use {
    Use {
        of: Artifact {
            name: key(path).into(),
            ..Artifact::default()
        },
        ..configured.clone()
    }
}

/// `:core:data-api`, `core/data-api` and `core.dataApi` name one module.
pub(crate) fn key(path: &str) -> String {
    let kept = path.trim_start_matches([':', '/']).chars();
    let kept = kept.filter(|it| !matches!(it, '-' | '_' | '.'));
    let one = kept.map(|it| {
        if it == ':' {
            '/'
        } else {
            it.to_ascii_lowercase()
        }
    });
    one.collect()
}

pub(super) fn between<'t>(text: &'t str, start: &str, end: &str) -> Option<&'t str> {
    let rest = text.split_once(start)?.1;
    Some(rest.split_once(end)?.0)
}

/// `text` without each part from `start` to `end`.
pub(super) fn without(text: &str, start: &str, end: &str) -> String {
    let mut parts = text.split(start);
    let mut kept = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        kept.push_str(part.split_once(end).map_or("", |it| it.1));
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Review of #678: a file of one megabyte made gigabytes of copies of its own group.
    #[test]
    fn a_long_group_is_kept_once_whatever_the_dependencies() {
        let group = "g".repeat(400_000);
        let one = "<dependency><groupId>${groupId}</groupId><artifactId>a</artifactId><version>${parent}</version></dependency>";
        let all = one
            .repeat(5_000)
            .replace("${parent}", "${project.parent.version}");
        let text = format!(
            "<project><parent><groupId>{group}</groupId><artifactId>up</artifactId><version>{group}</version></parent>\
             <artifactId>a</artifactId><dependencies>{all}</dependencies></project>"
        );
        let found = read("pom.xml", &text);
        assert_eq!(found.uses.len(), 5_000);
        for it in &found.uses {
            assert!(Name::ptr_eq(&it.of.group, &found.artifact.group));
            assert!(Name::ptr_eq(&it.of.version, &found.parent.version));
        }
        // The row of the graph would write each of them: the file then proves nothing.
        let unit = super::super::Unit {
            build: Some(found),
            ..super::super::Unit::default()
        };
        let row = super::super::pack("pom.xml", &unit).expect("a row stands for it");
        let kept = super::super::unpack(&row).expect("the row is read");
        assert_eq!(kept.build, Some(BuildFile::of_any()));
    }

    #[test]
    fn a_build_file_names_the_modules_that_it_asks_for() {
        let pom = "<project><!-- <dependency><artifactId>old</artifactId></dependency> --><parent><artifactId>root</artifactId></parent>
<artifactId>shop</artifactId><dependencyManagement><dependencies><dependency><artifactId>no</artifactId></dependency></dependencies></dependencyManagement>
<dependencies><dependency><groupId>g</groupId><artifactId> core </artifactId><exclusions><exclusion><artifactId>x</artifactId></exclusion></exclusions></dependency></dependencies>
<build><plugins><plugin><artifactId>p</artifactId></plugin></plugins></build></project>";
        let found = read("shop/pom.xml", pom);
        assert_eq!(
            (&*found.artifact.name, &*found.parent.name),
            ("shop", "root")
        );
        let names =
            |it: BuildFile| -> Vec<Name> { it.uses.into_iter().map(|it| it.of.name).collect() };
        assert!(!found.is_open);
        assert_eq!(names(found), vec!["core".into()]);
        let gradle =
            "dependencies { api(project(\":a:data-api\")); implementation project(path: ':b')
 api(projects.a.dataApi); testApi(subprojects.x) }";
        let found = read("a/build.gradle.kts", gradle);
        let uses: Vec<Name> = ["a/dataapi", "b", "a/dataapi"].map(Name::from).into();
        assert!(!found.is_open);
        assert_eq!(names(found), uses);
        assert!(read("build.gradle", "api project(name)").is_open);
        assert!(read("pom.xml", "<dependency><artifactId>${x}</artifactId>").is_open);
    }

    /// Review of #679: what a configuration does not put before the compiler.
    #[test]
    fn a_configuration_of_gradle_says_who_sees_a_module() {
        let of = |text: &str| -> Vec<(bool, bool, bool)> {
            let uses = read("build.gradle", text).uses.into_iter();
            uses.map(|it| (it.is_of_tests, it.is_kept, it.is_special))
                .collect()
        };
        let (api, own, tests) = (
            (false, false, false),
            (false, true, false),
            (true, true, false),
        );
        let other = (false, true, true);
        for (text, expected) in [
            ("api project(':a')", vec![api]),
            ("api(project(':a'))", vec![api]),
            ("\"api\"(project(\":a\"))", vec![api]),
            ("implementation(\n  project(':a')\n)", vec![own]),
            ("implementation projects.a", vec![own]),
            ("implementation rootProject.project(':a')", vec![own]),
            ("api project(':a'), project(':b')", vec![api, api]),
            ("testImplementation project(':a')", vec![tests]),
            ("integrationTestImplementation(projects.a)", vec![tests]),
            ("testRuntimeOnly project(':a')", vec![(true, true, true)]),
            ("runtimeOnly(project(':a'))", vec![other]),
            ("annotationProcessor project(':a')", vec![other]),
            ("api\nproject(':a') { }", vec![other]),
            (
                "api project(path: ':a', configuration: 'x')",
                vec![(false, false, true)],
            ),
        ] {
            assert_eq!(of(text), expected, "{text}");
        }
        let excluded = |text: &str| read("build.gradle", text).excluded;
        let text =
            "api(project(':a')) { exclude group: 'g', module: 'b'\n exclude(module = \"c\") }";
        assert_eq!(excluded(text), ["b".into(), "c".into()]);
        assert_eq!(excluded("api(x) { transitive = false }"), ["*".into()]);
    }

    #[test]
    fn a_dependency_keeps_its_coordinates_and_what_sees_it() {
        let pom = "<project><parent><groupId>org.up</groupId><artifactId>root</artifactId><version>3</version></parent>
<artifactId>shop</artifactId><version>2</version><dependencyManagement><dependencies><dependency><groupId>g</groupId><artifactId>m</artifactId><version>7</version></dependency></dependencies></dependencyManagement>
<dependencies><dependency><groupId>${project.groupId}</groupId><artifactId>a</artifactId><version>${project.version}</version></dependency>
<dependency><groupId>g</groupId><artifactId>b</artifactId><version>${b}</version><scope>test</scope></dependency>
<dependency><groupId>${project.parent.groupId}</groupId><artifactId>c</artifactId><version>${project.parent.version}</version><classifier>tests</classifier><optional>true</optional></dependency></dependencies>
<profiles><profile><dependencies><dependency><groupId>g</groupId><artifactId>d</artifactId></dependency></dependencies></profile></profiles></project>";
        let found = read("pom.xml", pom);
        let text = |it: &Artifact| format!("{}:{}:{}", it.group, it.name, it.version);
        assert_eq!(text(&found.artifact), "org.up:shop:2");
        assert_eq!(text(&found.managed[0].of), "g:m:7");
        let uses = found.uses.iter().map(|it| {
            let marks = (it.is_of_tests, it.is_kept, it.is_special);
            (text(&it.of), marks)
        });
        let expected = [
            ("org.up:a:2", (false, false, false)),
            ("g:b:${b}", (true, true, false)),
            ("org.up:c:3", (false, true, true)),
            ("g:d:", (false, false, true)),
        ];
        let expected = expected.map(|it| (it.0.to_owned(), it.1));
        assert_eq!(uses.collect::<Vec<_>>(), expected);
    }
}
