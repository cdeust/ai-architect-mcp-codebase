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
        format!("<project><parent><artifactId>root</artifactId><version>1</version></parent><artifactId>{name}</artifactId><dependencies>{uses}</dependencies></project>")
    };
    let on = |it: &str| {
        format!("<dependency><artifactId>{it}</artifactId><version>1</version></dependency>")
    };
    let root = "<project><artifactId>root</artifactId><version>1</version></project>";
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
    assert_eq!(with("", ""), [OUT, OUT]);
    // Review of #679: what the root asks for itself is not on the class path of the modules below. `b?`: it may be.
    for (root, expected) in [
        ("%", [OUT; 2]),
        ("afterEvaluate { % }", [OUT; 2]),
        ("allprojects { % }", ["b true"; 2]),
        (
            "subprojects { // a }\n apply plugin: 'java'\n % }",
            ["b true"; 2],
        ),
        ("configure(subprojects) { % }", ["b true"; 2]),
        ("configure([project(':app')]) { % }", ["b false"; 2]),
        (
            "configure(subprojects.findAll { it.wide }) { % }",
            ["b false"; 2],
        ),
        ("subprojects { if (it.wide) { % } }", ["b false"; 2]),
        ("subprojects { def a = \"}\"\n % }", ["b true"; 2]),
        ("ext.wide = { % }", ["b false"; 2]),
        ("project(':app') { % }", ["b false"; 2]),
        ("subprojects { }\n%", [OUT; 2]),
    ] {
        let root = root.replace('%', on_b);
        assert_eq!(with("", &root), expected, "{root}");
    }
    // Nor is what a script says of the modules below for its own.
    assert_eq!(with(&format!("subprojects {{ {on_b} }}"), ""), [OUT, OUT]);
    assert_eq!(
        with(&format!("allprojects {{ {on_b} }}"), ""),
        ["b true", "b true"]
    );
    assert_eq!(calls(&[]), ["a false", "a false"]);
    // Review of #679: the compiler of the main sources does not read what the tests or the program ask for.
    for other in ["testImplementation", "runtimeOnly", "jmh"] {
        let on_b = format!("dependencies {{ {other}(project(':b')) }}");
        assert_eq!(with(&on_b, ""), ["b false", "b false"], "{other}");
    }
}

/// Review of #679: only what is not transitive leaves open what a dependency brings.
#[test]
fn a_gradle_dependency_brings_its_own_unless_it_says_no() {
    let of = |app: &str| {
        calls(&[
            ("app/build.gradle", app),
            ("mid/build.gradle", "dependencies { api(project(':b')) }"),
            ("b/build.gradle", ""),
            ("a/build.gradle", ""),
        ])
    };
    let on_mid = "api(project(':mid'))";
    assert_eq!(of(on_mid), ["b true", "b true"]);
    for (more, is_sure) in [
        ("isTransitive = true", true),
        ("isTransitive = true && wanted", false),
        ("transitive = false", false),
    ] {
        let found = of(&format!("{on_mid} {{ {more} }}"));
        assert_eq!(
            found,
            [format!("b {is_sure}"), format!("b {is_sure}")],
            "{more}"
        );
    }
}

/// Review of #679: a module that is taken away from what a dependency brings is not seen through it.
#[test]
fn an_exclusion_leaves_open_what_a_dependency_brings() {
    let pom = |name: &str, more: &str| {
        format!("<project><artifactId>{name}</artifactId><version>1</version><dependencies>{more}</dependencies></project>")
    };
    let of = |excluded: &str| {
        let on = |it: &str, more: &str| {
            format!(
                "<dependency><artifactId>{it}</artifactId><version>1</version>{more}</dependency>"
            )
        };
        let without = format!("<exclusions><exclusion><groupId>g</groupId><artifactId>{excluded}</artifactId></exclusion></exclusions>");
        let (app, mid) = (pom("app", &on("mid", &without)), pom("mid", &on("b", "")));
        calls(&[
            ("app/pom.xml", &app),
            ("mid/pom.xml", &mid),
            ("b/pom.xml", &pom("b", "")),
            ("a/pom.xml", &pom("a", "")),
        ])
    };
    assert_eq!(of("slf4j"), ["b true", "b true"]);
    assert_eq!(of("b"), ["b false", "b false"]);
    assert_eq!(of("*"), ["b false", "b false"]);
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
            "<version>1</version>",
            "<version>${project.version}</version>",
        ] {
            assert_eq!(of(&asked("g", more)), "certain certain", "{more}");
            assert_eq!(of(&asked("${project.groupId}", more)), "certain certain");
            // An artifact of somebody else, whatever its classes.
            assert_eq!(of(&asked("vendor", more)), "outside outside", "{more}");
        }
        assert_eq!(of(&asked("g", "")), "likely likely");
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
            let more = format!("<version>1</version><scope>{scope}</scope>");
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
    // The version comes from a list of versions or a parent that the project does not hold: it can be another one.
    assert_eq!(of(""), "likely likely");
}

/// A project may keep its versions in a module of its own, which a `pom.xml` imports.
#[test]
fn a_list_of_versions_of_the_project_gives_them() {
    let one = |name: &str, version: &str, more: &str| {
        format!("<dependency><groupId>g</groupId><artifactId>{name}</artifactId>{version}{more}</dependency>")
    };
    let managed = |it: &str| {
        format!("<dependencyManagement><dependencies>{it}</dependencies></dependencyManagement>")
    };
    let imported = "<type>pom</type><scope>import</scope>";
    let of = |list: &str, version: &str| {
        let import = one("bom", &format!("<version>{version}</version>"), imported);
        let app =
            managed(&import) + &format!("<dependencies>{}</dependencies>", one("util", "", ""));
        let (app, bom) = (pom("app", "up", &app), pom("bom", "up", &managed(list)));
        let up = "<project><groupId>g</groupId><artifactId>up</artifactId><version>1</version></project>";
        let (found, ..) = resolved(&[
            ("pom.xml", up),
            ("app/pom.xml", &app),
            ("bom/pom.xml", &bom),
            ("util/pom.xml", &pom("util", "up", "")),
            ("app/src/main/java/p/Use.java", CLIENT),
            ("util/src/main/java/p/Item.java", ITEM),
        ]);
        let mut all = found.answers["app/src/main/java/p/Use.java"].values();
        all.all(|it| matches!(it, Answer::Node { certain: true, .. }))
    };
    let (own, other) = (
        "<version>${project.version}</version>",
        "<version>2</version>",
    );
    assert!(of(&one("util", own, ""), "1"));
    assert!(!of(&one("util", other, ""), "1"));
    assert!(!of(&one("util", own, ""), "2"));
    assert!(!of("", "1"));
}

/// Which version a dependency without one takes. The version that Maven 3.9 gives to each was read on 1 January 2027 in the
/// output of `mvn help:effective-pom`, with each file in a repository (`one` gives 1, `two` gives 2); where a file is not
/// in the project, it may be either of the two.
#[test]
fn the_first_that_gives_a_version_counts() {
    let one = |name: &str, version: &str, more: &str| {
        let version = Some(version).filter(|it| !it.is_empty());
        let version = version.map_or(String::new(), |it| format!("<version>{it}</version>"));
        format!("<dependency><groupId>g</groupId><artifactId>{name}</artifactId>{version}{more}</dependency>")
    };
    let managed = |all: &[String]| {
        let all = all.concat();
        format!("<dependencyManagement><dependencies>{all}</dependencies></dependencyManagement>")
    };
    let list = |name: &str| one(name, "1", "<type>pom</type><scope>import</scope>");
    let util = |version: &str, more: &str| one("util", version, more);
    let root = |name: &str, more: &str| {
        format!("<project><groupId>g</groupId><artifactId>{name}</artifactId><version>1</version>{more}</project>")
    };
    let of = |parent: &str, more: &[String], asked: &str| {
        let more = managed(more) + &format!("<dependencies>{asked}</dependencies>");
        let app = match parent {
            "" => root("app", &more),
            _ => pom("app", parent, &more),
        };
        let others = [
            ("one", root("one", &managed(&[util("1", "")]))),
            ("two", root("two", &managed(&[util("2", "")]))),
            ("lists_two", root("lists_two", &managed(&[list("two")]))),
            (
                "below_one",
                pom("below_one", "one", &managed(&[list("two")])),
            ),
            (
                "below_unread",
                pom("below_unread", "absent", &managed(&[util("1", "")])),
            ),
            (
                "of_tests",
                root("of_tests", &managed(&[util("1", "<scope>test</scope>")])),
            ),
            (
                "kinds",
                root(
                    "kinds",
                    &managed(&[
                        util("2", "<type>test-jar</type>"),
                        util("2", "<classifier>x</classifier>"),
                    ]),
                ),
            ),
            ("util", root("util", "")),
        ];
        let mut files = vec![("app/pom.xml".to_owned(), app)];
        files.extend(others.map(|(name, text)| (format!("{name}/pom.xml"), text)));
        files.push(("app/src/main/java/p/Use.java".to_owned(), CLIENT.to_owned()));
        files.push(("util/src/main/java/p/Item.java".to_owned(), ITEM.to_owned()));
        let all: Vec<(&str, &str)> = files.iter().map(|it| (&*it.0, &*it.1)).collect();
        let (found, ..) = resolved(&all);
        let mut all = found.answers["app/src/main/java/p/Use.java"].values();
        all.all(|it| matches!(it, Answer::Node { certain: true, .. }))
    };
    let asked = util("", "");
    for (parent, more, is_sure) in [
        ("", vec![list("one"), list("two")], true),
        ("", vec![list("two"), list("one")], false),
        ("", vec![list("two"), util("1", "")], true),
        ("two", vec![list("one")], false),
        ("two", vec![util("1", "")], true),
        ("lists_two", vec![list("one")], true),
        ("", vec![list("below_one")], true),
        ("", vec![list("kinds"), list("one")], true),
        (
            "",
            vec![util("2", "<type>test-jar</type>"), list("one")],
            true,
        ),
        ("", vec![list("kinds")], false),
        ("", vec![list("of_tests")], false),
        // What is not in the project counts where it stands.
        ("", vec![list("one"), list("absent")], true),
        ("", vec![list("absent"), list("one")], false),
        ("", vec![list("absent"), util("1", "")], true),
        ("absent", vec![list("one")], false),
        ("absent", vec![util("1", "")], true),
        ("", vec![list("below_unread")], true),
    ] {
        assert_eq!(of(parent, &more, &asked), is_sure, "{parent} {more:?}");
    }
    // That of Spring Boot is known to give none to a module.
    let spring = list("spring-boot-dependencies")
        .replace("<groupId>g<", "<groupId>org.springframework.boot<");
    assert!(of("", &[spring, list("one")], &asked));
    // A version that the dependency writes counts before all of them.
    for first in ["absent", "two"] {
        assert!(of("", &[list(first)], &util("1", "")), "{first}");
        assert!(!of("", &[list(first)], &util("2", "")), "{first}");
    }
}

/// A module gives their versions to what its dependencies bring too.
#[test]
fn a_dependency_of_a_dependency_takes_the_version_that_the_module_gives() {
    let one = |name: &str, version: &str| {
        format!("<dependency><groupId>g</groupId><artifactId>{name}</artifactId><version>{version}</version></dependency>")
    };
    let of = |version: &str| {
        let managed = one("util", version);
        let app = format!("<dependencyManagement><dependencies>{managed}</dependencies></dependencyManagement><dependencies>{}</dependencies>", one("mid", "1"));
        let mid = format!("<dependencies>{}</dependencies>", one("util", "1"));
        let (app, mid) = (pom("app", "up", &app), pom("mid", "up", &mid));
        let (found, ..) = resolved(&[
            ("app/pom.xml", &app),
            ("mid/pom.xml", &mid),
            ("util/pom.xml", &pom("util", "up", "")),
            ("app/src/main/java/p/Use.java", CLIENT),
            ("util/src/main/java/p/Item.java", ITEM),
        ]);
        let mut all = found.answers["app/src/main/java/p/Use.java"].values();
        all.all(|it| matches!(it, Answer::Node { certain: true, .. }))
    };
    assert_eq!([of("1"), of("2")], [true, false]);
}

/// Review of #678: a list that was not read may give another version to what a dependency brings, whatever this one writes.
/// That one counts before the version of the dependency (maven.apache.org, "Dependency Management").
#[test]
fn what_was_not_read_may_change_the_version_of_what_a_dependency_brings() {
    let one = |name: &str, more: &str| {
        format!("<dependency><groupId>g</groupId><artifactId>{name}</artifactId><version>1</version>{more}</dependency>")
    };
    let list = |name: &str| one(name, "<type>pom</type><scope>import</scope>");
    let root = |name: &str, more: &str| {
        format!("<project><groupId>g</groupId><artifactId>{name}</artifactId><version>1</version>{more}</project>")
    };
    let of = |managed: &[String], asked: &str| {
        let managed = managed.concat();
        let app = format!("<dependencyManagement><dependencies>{managed}</dependencies></dependencyManagement><dependencies>{}</dependencies>", one(asked, ""));
        let mid = format!("<dependencies>{}</dependencies>", one("util", ""));
        let util = format!(
            "<dependencyManagement><dependencies>{}</dependencies></dependencyManagement>",
            one("util", "")
        );
        let (found, ..) = resolved(&[
            ("app/pom.xml", &root("app", &app)),
            ("mid/pom.xml", &root("mid", &mid)),
            ("known/pom.xml", &root("known", &util)),
            ("util/pom.xml", &root("util", "")),
            ("app/src/main/java/p/Use.java", CLIENT),
            ("util/src/main/java/p/Item.java", ITEM),
        ]);
        let mut all = found.answers["app/src/main/java/p/Use.java"].values();
        all.all(|it| matches!(it, Answer::Node { certain: true, .. }))
    };
    for (managed, is_sure) in [
        (vec![], true),
        (vec![list("known")], true),
        (vec![list("absent")], false),
        (vec![list("absent"), list("known")], false),
        (vec![list("known"), list("absent")], true),
        (vec![list("absent"), one("util", "")], true),
    ] {
        assert_eq!(of(&managed, "mid"), is_sure, "{managed:?}");
        // A version that the module itself writes counts before all of them.
        assert!(of(&managed, "util"), "{managed:?}");
    }
}

/// Counter-review of #677: the type of a static field hid that its class has two copies.
#[test]
fn a_static_field_of_a_class_with_two_copies_proves_nothing() {
    let of = |ty: &str| format!("package p; public class Settings {{ public static {ty} VALUE; }}");
    let (text, number) = (of("String"), of("Integer"));
    let uses = [
        ("package q; class A { ", "p.Settings.VALUE"),
        (
            "package q; import static p.Settings.VALUE; class A { ",
            "VALUE",
        ),
        ("package q; import static p.Settings.*; class A { ", "VALUE"),
        ("package q; import p.*; class A { ", "Settings.VALUE"),
    ];
    for (head, value) in uses {
        let source = format!("{head}void t() {{ pick({value}); }}\n void pick(String s) {{}}\n void pick(Integer i) {{}} }}");
        let user = ("c/src/main/java/q/A.java", &*source);
        let copies = [
            ("a/src/main/java/p/Settings.java", &*text),
            ("b/src/main/java/p/Settings.java", &*number),
        ];
        let two = bound(&[copies[0], copies[1], user]);
        assert!(two[0].ends_with('?'), "{value}: {two:?}");
        assert_eq!(bound(&[copies[0], user]), ["1 pick -> A.pick:2"], "{value}");
    }
}

/// Review of #677: each module of a chain of parents walked all those above it.
#[test]
fn a_chain_of_parents_past_its_bound_says_no_class_path() {
    let of = |count: usize| {
        let mut files = vec![("util/pom.xml".to_owned(), pom("util", "up", ""))];
        for it in 0..count {
            let above = format!("p{}", it + 1);
            files.push((format!("p{it}/pom.xml"), pom(&format!("p{it}"), &above, "")));
        }
        let on = "<dependencies><dependency><groupId>g</groupId><artifactId>util</artifactId><version>1</version></dependency></dependencies>";
        files.push(("app/pom.xml".to_owned(), pom("app", "p0", on)));
        let (user, item) = (
            "app/src/main/java/p/Use.java",
            "util/src/main/java/p/Item.java",
        );
        files.push((user.to_owned(), CLIENT.to_owned()));
        files.push((item.to_owned(), ITEM.to_owned()));
        files.push((item.replace("util", "other"), ITEM.to_owned()));
        let all: Vec<(&str, &str)> = files.iter().map(|it| (&*it.0, &*it.1)).collect();
        let (found, ..) = resolved(&all);
        let mut all = found.answers[user].values();
        all.all(|it| matches!(it, Answer::Node { certain: true, .. }))
    };
    assert_eq!([of(3), of(200)], [true, false]);
}

fn pom(name: &str, parent: &str, more: &str) -> String {
    format!("<project><parent><groupId>g</groupId><artifactId>{parent}</artifactId><version>1</version></parent><artifactId>{name}</artifactId>{more}</project>")
}
