//! The modules of the project that a build file puts before the compiler. The host system says which compilation units
//! are observable (JLS §7.3): with Maven or Gradle, those of the module and of its dependencies.
//! source: maven.apache.org/pom.html, "Dependencies" and "Inheritance"; docs.gradle.org, "Declaring dependencies between
//! projects", "Type-safe project accessors" and "Sharing build logic".
use super::Name;
use serde::{Deserialize, Serialize};

/// What one build file declares.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct BuildFile {
    /// The artifact of a `pom.xml`; empty for Gradle, which names a module by its directory.
    pub(crate) name: Name,
    /// The `pom.xml` whose dependencies it inherits.
    pub(crate) parent: Name,
    /// The modules that it asks for, in the order of the text.
    pub(crate) uses: Vec<Name>,
    /// It may ask for others: it adds sources of its own choice, or computes a name.
    pub(crate) is_open: bool,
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
    let parent = between(&text, "<parent>", "</parent>").and_then(|it| artifact(it));
    let mut own = without(&text, "<parent>", "</parent>");
    let is_open = own.contains("<sourceDirectory>") || own.contains("add-source");
    for tag in ["build", "dependencyManagement", "reporting", "exclusions"] {
        own = without(&own, &format!("<{tag}>"), &format!("</{tag}>"));
    }
    let head = own.split("<dependencies>").next().unwrap_or(&own);
    let name = artifact(head).unwrap_or_default().into();
    let uses = own.split("<dependency>").skip(1).filter_map(artifact);
    let uses: Vec<Name> = uses.map(Name::from).collect();
    BuildFile {
        name,
        parent: parent.unwrap_or_default().into(),
        is_open: is_open || uses.iter().any(|it| it.contains('$')),
        uses,
    }
}

fn artifact(text: &str) -> Option<&str> {
    between(text, "<artifactId>", "</artifactId>").map(str::trim)
}

fn gradle(text: &str) -> BuildFile {
    let mut found = BuildFile::default();
    let is_path = |c: char| c.is_alphanumeric() || matches!(c, ':' | '-' | '_' | '.' | '/');
    for (at, start) in text.match_indices("project(") {
        let rest = text[at + start.len()..].trim_start();
        let rest = rest
            .strip_prefix("path")
            .map_or(rest, |it| it.trim_start_matches([' ', ':', '=']));
        match rest.strip_prefix(['"', '\'']) {
            Some(quoted) => {
                let end = quoted.find(|c| !is_path(c)).unwrap_or(quoted.len());
                found.is_open |= quoted[end..].starts_with('$');
                found.uses.push(key(&quoted[..end]).into());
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
        found.uses.push(key(&rest[..end].replace('.', ":")).into());
    }
    found.is_open |= text.contains("srcDir");
    found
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

fn between<'t>(text: &'t str, start: &str, end: &str) -> Option<&'t str> {
    let rest = text.split_once(start)?.1;
    Some(rest.split_once(end)?.0)
}

/// `text` without each part from `start` to `end`.
fn without(text: &str, start: &str, end: &str) -> String {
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

    #[test]
    fn a_build_file_names_the_modules_that_it_asks_for() {
        let pom = "<project><!-- <dependency><artifactId>old</artifactId></dependency> --><parent><artifactId>root</artifactId></parent>
<artifactId>shop</artifactId><dependencyManagement><dependencies><dependency><artifactId>no</artifactId></dependency></dependencies></dependencyManagement>
<dependencies><dependency><groupId>g</groupId><artifactId> core </artifactId><exclusions><exclusion><artifactId>x</artifactId></exclusion></exclusions></dependency></dependencies>
<build><plugins><plugin><artifactId>p</artifactId></plugin></plugins></build></project>";
        let found = read("shop/pom.xml", pom);
        assert_eq!((&*found.name, &*found.parent), ("shop", "root"));
        assert_eq!((found.uses, found.is_open), (vec!["core".into()], false));
        let gradle =
            "dependencies { api(project(\":a:data-api\")); implementation project(path: ':b')
 api(projects.a.dataApi); testApi(subprojects.x) }";
        let found = read("a/build.gradle.kts", gradle);
        let uses: Vec<Name> = ["a/dataapi", "b", "a/dataapi"].map(Name::from).into();
        assert_eq!((found.uses, found.is_open), (uses, false));
        assert!(read("build.gradle", "api project(name)").is_open);
        assert!(read("pom.xml", "<dependency><artifactId>${x}</artifactId>").is_open);
    }
}
