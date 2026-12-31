//! What the reader keeps of a source. What the resolver makes of it is tested in `resolver::calls::java_types`.
use super::*;
use crate::parser::{parse_file_for_index, Language};

#[track_caller]
fn unit(source: &str) -> Unit {
    let indexed =
        parse_file_for_index(source, "p/A.java", Language::Java).expect("the case parses");
    indexed.java_unit.expect("a Java file has a unit")
}

/// The members of a type that `keep` holds for, with the number of their parameters.
fn members(unit: &Unit, name: &str, keep: impl Fn(&Method) -> bool) -> Vec<String> {
    let decl = unit.types.iter().find(|it| &*it.name == name);
    let methods = decl.map_or(&[][..], |it| &it.methods);
    let mut found: Vec<String> = methods
        .iter()
        .filter(|it| keep(it))
        .map(|it| format!("{}/{}", it.name, it.params.len()))
        .collect();
    found.sort();
    found
}

fn is_generated(it: &Method) -> bool {
    it.mods.has(Mods::GENERATED)
}

#[test]
fn a_unit_comes_back_from_its_bytes() {
    let source = "package p;
import java.util.*;
class A<T extends Number & Comparable<T>> {
  int[] a = {1, 2}, b[];
  <X> List<? super X> m(Map<String, ? extends T>... all) throws Exception {
    for (var it : all) { switch (it.size()) { case 1 -> m(); default -> { break; } } }
    return new ArrayList<>() { public int size() { return super.size(); } };
  }
}";
    let unit = unit(source);
    let bytes = pack(&unit).expect("a unit is written");
    assert_eq!(unpack(&bytes), Some(unit));
    assert_eq!(unpack(b"another form"), None);
}

#[test]
fn a_deep_chain_of_calls_is_read_and_written() {
    // source: more links than a recursive format of serde_json accepts (its limit is 128 levels).
    let chain = ".a()".repeat(400);
    let unit = unit(&format!("class A {{ A a() {{ return this{chain}; }} }}"));
    let calls = unit.exprs.iter().filter(|it| matches!(it, Expr::Call(_)));
    assert_eq!(calls.count(), 400);
    assert_eq!(unpack(&pack(&unit).expect("a unit is written")), Some(unit));
}

#[test]
fn a_record_and_an_enum_have_the_members_that_the_language_writes() {
    let unit = unit(
        "record P(int x, String... y) { public int x() { return 1; } P { } }
enum E { A; }",
    );
    assert_eq!(members(&unit, "P", is_generated), ["y/0"]);
    assert_eq!(
        members(&unit, "P", |it| !is_generated(it)),
        ["<init>/2", "x/0"]
    );
    assert_eq!(members(&unit, "E", is_generated), ["valueOf/1", "values/0"]);
}

#[test]
fn lombok_writes_no_member_that_the_source_has() {
    let unit = unit(
        "import lombok.*;
@Getter @Setter @NoArgsConstructor @AllArgsConstructor
class A {
  private final int id;
  private boolean isReady;
  @Setter(AccessLevel.NONE) private String name;
  static int count;
  public String getName() { return name; }
}",
    );
    assert_eq!(
        members(&unit, "A", is_generated),
        ["<init>/0", "<init>/3", "getId/0", "isReady/0", "setReady/1"]
    );
}

#[test]
fn an_annotation_of_that_name_from_elsewhere_writes_nothing() {
    let unit = unit("import org.other.Getter;\n@Getter class A { int id; }");
    assert!(members(&unit, "A", is_generated).is_empty());
}

#[test]
fn a_type_with_an_error_inside_is_marked() {
    let unit = unit("class A { void m() { } } class B { void ( } ");
    let broken = |name: &str| {
        let decl = unit.types.iter().find(|it| &*it.name == name);
        decl.map(|it| it.mods.has(Mods::BROKEN))
    };
    assert_eq!(broken("A"), Some(false));
    assert_ne!(broken("B"), Some(false));
}

#[test]
fn a_file_that_no_parser_reads_gives_the_names_in_it() {
    use super::{is_kept, unread, ANY};
    let unit = unread(
        "a/P.jj",
        Some("void f(): { builder.addMethod(1, \"x2\"); 3d }"),
    );
    let names: Vec<&str> = unit.mentions.iter().map(AsRef::as_ref).collect();
    let expected = "addMethod builder close f hasNext iterator next void x2";
    assert_eq!(names.join(" "), expected);
    assert_eq!(unread("a/P.jj", None).mentions, vec![ANY.into()]);
    let page = unread("x.jsp", Some("user.name"));
    let has = |name: &str| page.mentions.iter().any(|it| **it == *name);
    assert!(has("name") && has("getName") && has("setName") && has("isName"));
    assert!(is_kept("a/P.jj") && is_kept("x.jsp") && is_kept("a/lombok.config"));
    assert!(!is_kept("a/jj") && !is_kept("a.md") && !is_kept("a/web.config"));
}

/// `members.txt` lists what Lombok 1.18.36 wrote for this source, read with `javap -p` on 31 December 2026. It leaves out
/// what nothing calls by name or what this reader does not hold: the default constructors, the parts of `@SuperBuilder`
/// that only its own code calls, the methods that `@Delegate` takes from the interface, those of a record and of an enum.
#[test]
fn lombok_writes_the_members_that_its_own_compiler_plugin_writes() {
    let unit = unit(include_str!("tests/lombok/annotations.java"));
    let mut found = Vec::new();
    for decl in &unit.types {
        let mut name = decl.name.to_string();
        let mut at = decl.parent;
        while let Some(id) = at {
            let outer = &unit.types[id as usize];
            name = format!("{}.{name}", outer.name);
            at = outer.parent;
        }
        let each = decl.methods.iter();
        found.extend(each.map(|it| format!("{name}.{}/{}", it.name, it.params.len())));
    }
    found.sort();
    let expected = include_str!("tests/lombok/members.txt");
    assert_eq!(found, expected.lines().collect::<Vec<_>>());
    let delegating = unit.types.iter().find(|it| &*it.name == "Deleg");
    assert!(delegating.is_some_and(|it| it.mods.has(Mods::BROKEN)));
}

/// Compiled with Kotlin 2.0.21 on 31 December 2026: each of these names is a call in the bytecode.
#[test]
fn a_property_or_an_operator_of_kotlin_names_the_methods_that_it_calls() {
    let unit = super::unread("K.kt", Some("j.name = \"x\"; j.isOn = true; j.url; j[0]"));
    let has = |name: &str| unit.mentions.iter().any(|it| **it == *name);
    let called = [
        "setName", "getName", "setOn", "isOn", "getURL", "get", "plus",
    ];
    assert!(called.into_iter().all(has));
    assert!(!has("getSize"));
}

#[test]
fn settings_name_a_class_in_full() {
    use super::{is_kept, unread};
    let text = "<bean id=\"start\" class=\"com.acme.Dates\" init-method=\"open\"/><version>1.2.Final</version>";
    let unit = unread("src/beans.xml", Some(text));
    let names: Vec<&str> = unit.mentions.iter().map(AsRef::as_ref).collect();
    assert_eq!(names, ["Dates", "Final", "open"]);
    assert!(is_kept("a/Api.java.ftl") && is_kept("build.gradle.kts") && is_kept("pom.xml"));
}

#[test]
fn a_source_that_a_tool_wrote_and_a_text_that_calls_give_their_names() {
    let mentions = |source: &str| -> Vec<String> {
        unit(source)
            .mentions
            .iter()
            .map(|it| it.to_string())
            .collect()
    };
    let has = |source: &str, name: &str| mentions(source).iter().any(|it| it == name);
    assert!(has(
        "// Generated by the compiler. DO NOT EDIT!\nclass A { void m() { f(); } }",
        "f"
    ));
    assert!(has(
        "@javax.annotation.Generated(\"x\") class A { void m() { f(); } }",
        "f"
    ));
    assert!(mentions("// Creates an A.\nclass A { void m() { f(); } }").is_empty());
    let rule = "class A { @PreAuthorize(\"@rights.may(#user.name)\") void m() { f(); } }";
    assert!(has(rule, "may") && has(rule, "getName") && !has(rule, "f"));
}
