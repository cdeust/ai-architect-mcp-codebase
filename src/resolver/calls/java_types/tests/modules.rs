//! Copies of a class in several modules (JLS §7.3).
use super::*;

const CLIENT: &str = "package p; class Use { void t() { new Item().go(); } }";
const ITEM: &str = "package p; class Item {
  void go() {} }";

/// What `Use` in the module `app` calls, when `a` and `b` each have the class `Item`.
fn calls(builds: &[(&str, &str)]) -> Vec<String> {
    let sources = [
        ("app/src/main/java/p/Use.java", CLIENT),
        ("a/src/main/java/p/Item.java", ITEM),
        ("b/src/main/java/p/Item.java", ITEM),
    ];
    let all: Vec<(&str, &str)> = builds.iter().copied().chain(sources).collect();
    let (found, sites, _) = resolved(&all);
    let answers = &found.answers["app/src/main/java/p/Use.java"];
    let of = |(_, site): &Site| {
        let number = site.qualified_name.rsplit_once('#').map(|it| it.1);
        let number = number.and_then(|it| it.parse().ok()).unwrap_or(0);
        match answers.get(&number) {
            Some(Answer::Node { id, certain, .. }) => format!("{} {}", &id[..1], certain),
            it => format!("{it:?}"),
        }
    };
    let mine = sites.iter().filter(|it| it.0.starts_with("app"));
    mine.map(of).collect()
}

const OUT: &str = "Some(Outside { proved: false })";

#[test]
fn a_dependency_of_the_module_says_which_copy_is_meant() {
    let module = |name: &str, uses: &str| {
        format!("<project><parent><artifactId>root</artifactId></parent><artifactId>{name}</artifactId><dependencies>{uses}</dependencies></project>")
    };
    let on = |it: &str| format!("<dependency><artifactId>{it}</artifactId></dependency>");
    let root = "<project><artifactId>root</artifactId></project>";
    let with = |uses: &str, of_b: &str| {
        let (app, a, b) = (module("app", uses), module("a", ""), module("b", of_b));
        calls(&[
            ("pom.xml", root),
            ("app/pom.xml", &app),
            ("a/pom.xml", &a),
            ("b/pom.xml", &b),
        ])
    };
    assert_eq!(with(&on("b"), ""), ["b true", "b true"]);
    // Both are on the class path, and the first one hides the other.
    assert_eq!(with(&(on("b") + &on("a")), ""), ["b false", "b false"]);
    assert_eq!(with(&on("b"), &on("a")), ["b false", "b false"]);
    // The class is that of an artifact, or a build generates it.
    assert_eq!(with(&on("spring"), ""), [OUT, OUT]);
    assert_eq!(with(&on("${x}"), ""), ["a false", "a false"]);
}

#[test]
fn a_gradle_build_says_it_by_the_path_of_the_project() {
    let with = |app: &str, root: &str| {
        calls(&[
            ("build.gradle", root),
            ("app/build.gradle", app),
            ("a/build.gradle", ""),
            ("b/build.gradle", ""),
        ])
    };
    let on_b = "dependencies { implementation(project(':b')) }";
    assert_eq!(with(on_b, ""), ["b true", "b true"]);
    assert_eq!(with("", on_b), ["b true", "b true"]);
    assert_eq!(with("", ""), [OUT, OUT]);
    assert_eq!(calls(&[]), ["a false", "a false"]);
}

/// Gradle 8.14 ran this script: `next` was called from it.
#[test]
fn a_script_of_gradle_calls_the_java_of_build_src_alone() {
    let source =
        "package a;\npublic class Version {\n  public String next(String it) { return it; }\n}\n";
    let (found, ..) = resolved(&[
        ("build.gradle", "version = new a.Version().next('1')"),
        ("buildSrc/src/main/java/a/Version.java", source),
        ("src/main/java/a/Version.java", source),
    ]);
    let doubted: Vec<&String> = found.doubts.keys().collect();
    assert_eq!(
        doubted,
        ["buildSrc/src/main/java/a/Version.java::Version::next#1"]
    );
}
