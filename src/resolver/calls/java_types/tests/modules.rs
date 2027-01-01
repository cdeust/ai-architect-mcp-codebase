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
const OUT_RAW: &str = "Outside { proved: false }";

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

/// Maven and Gradle compile `src/main` without `src/test`: a class of that name is then another one, of an
/// artifact. A build may hand the tests to another source set, or to another module.
#[test]
fn the_main_sources_never_see_a_class_of_the_tests() {
    let of = |from: &str, item: &str| {
        let (found, ..) = resolved(&[(from, CLIENT), (item, ITEM)]);
        let mut answers: Vec<(&u32, &Answer)> = found.answers[from].iter().collect();
        answers.sort_by_key(|it| *it.0);
        let sure = answers.iter().map(|it| match it.1 {
            Answer::Node { certain, .. } => certain.to_string(),
            it => format!("{it:?}"),
        });
        sure.collect::<Vec<_>>()
    };
    let (main, test) = ("src/main/java/p", "src/test/java/p");
    let file = |root: &str, name: &str| format!("{root}/{name}.java");
    let between = |from: &str, item: &str| of(&file(from, "Use"), &file(item, "Item"));
    assert_eq!(between(main, test), [OUT_RAW, OUT_RAW]);
    assert_eq!(between(test, main), ["true", "true"]);
    assert_eq!(between(test, test), ["true", "true"]);
    assert_eq!(between(main, main), ["true", "true"]);
    assert_eq!(between("src/jmh/java/p", test), ["false", "false"]);
    assert_eq!(
        between(&format!("app/{main}"), &format!("lib/{test}")),
        ["false", "false"]
    );
}

/// The class of another module, and not its double in the tests of this one.
#[test]
fn a_double_of_the_tests_does_not_stand_for_the_class_of_another_module() {
    let from = "app/src/main/java/p/Use.java";
    let (found, ..) = resolved(&[
        (from, CLIENT),
        ("app/src/test/java/p/Item.java", ITEM),
        ("lib/src/main/java/p/Item.java", ITEM),
    ]);
    let is_of_lib = |it: &Answer| matches!(it, Answer::Node { id, .. } if id.starts_with("lib/"));
    assert_eq!(found.answers[from].len(), 2);
    assert!(found.answers[from].values().all(is_of_lib));
}

/// What `Use` calls when one module alone has the class `Item`, by the coordinates that its own build file asks for and by
/// those of that module. Review of #677: the name of the artifact said all.
fn of_one(asked: &str, app: &str, util: &str, item: &str) -> String {
    let app = format!("<project><groupId>g</groupId><artifactId>app</artifactId><version>1</version>{app}<dependencies><dependency>{asked}</dependency></dependencies></project>");
    let util = format!("<project>{util}<artifactId>util</artifactId></project>");
    let item = format!("util/src/{item}/java/p/Item.java");
    let use_of = |set: &str| format!("app/src/{set}/java/p/Use.java");
    let sources = [use_of("main"), use_of("test")];
    let (found, ..) = resolved(&[
        ("app/pom.xml", &app),
        ("util/pom.xml", &util),
        (&sources[0], CLIENT),
        (&sources[1], CLIENT),
        (&item, ITEM),
    ]);
    let of = |path: &String| {
        let one = |it: &Answer| match it {
            Answer::Node { certain: true, .. } => "certain",
            Answer::Node { .. } => "likely",
            _ => "outside",
        };
        let mut all: Vec<&str> = found.answers[path].values().map(one).collect();
        all.dedup();
        all.join("|")
    };
    format!("{} {}", of(&sources[0]), of(&sources[1]))
}

#[test]
fn a_dependency_is_a_module_by_all_of_its_coordinates() {
    let own = "<groupId>g</groupId><version>1</version>";
    let inherited =
        "<parent><groupId>g</groupId><artifactId>up</artifactId><version>1</version></parent>";
    let asked = |group: &str, more: &str| {
        format!("<groupId>{group}</groupId><artifactId>util</artifactId>{more}")
    };
    let version = |it: &str| format!("<version>{it}</version>");
    for util in [own, inherited] {
        let of = |asked: &str| of_one(asked, "", util, "main");
        for more in [
            "",
            "<version>1</version>",
            "<version>${project.version}</version>",
        ] {
            assert_eq!(of(&asked("g", more)), "certain certain", "{more}");
            assert_eq!(of(&asked("${project.groupId}", more)), "certain certain");
            // An artifact of somebody else, whatever its classes.
            assert_eq!(of(&asked("vendor", more)), "outside outside", "{more}");
        }
        for more in [
            &version("2"),
            &version("${util}"),
            "<classifier>tests</classifier>",
            "<type>test-jar</type>",
        ] {
            assert_eq!(of(&asked("g", more)), "likely likely", "{more}");
        }
        assert_eq!(of(&asked("${g}", "")), "likely likely");
        for scope in ["test", "runtime"] {
            let more = format!("<scope>{scope}</scope>");
            assert_eq!(of(&asked("g", &more)), "likely certain", "{more}");
        }
    }
    let managed = |it: &str| {
        let one = asked("g", &version(it));
        format!("<dependencyManagement><dependencies><dependency>{one}</dependency></dependencies></dependencyManagement>")
    };
    let of = |app: &str| of_one(&asked("g", ""), app, own, "main");
    assert_eq!(of(&managed("1")), "certain certain");
    assert_eq!(of(&managed("2")), "likely likely");
}
