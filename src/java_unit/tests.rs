//! What the reader keeps of a source. What the resolver makes of it is tested in `resolver::calls::java_types`.
use super::*;

mod stored;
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

/// Third review of #679: `javac` 21 says "too many parameters" of the 256th, and each call read all of them.
#[test]
fn no_method_has_more_parameters_than_a_class_file_can_hold() {
    let many = |count: usize| -> String {
        let all = (0..count).map(|it| format!("int c{it}"));
        all.collect::<Vec<_>>().join(",")
    };
    for (count, is_broken) in [(255, false), (256, true), (40_000, true)] {
        let params = many(count);
        for text in [
            format!("class A {{ void m({params}) {{}} }}"),
            format!("class A {{ A({params}) {{}} }}"),
            format!("record R({params}) {{ public int c7() {{ return 1; }} }}"),
        ] {
            let found = unit(&text);
            let decl = &found.types[0];
            let most = decl.methods.iter().map(|it| it.params.len()).max();
            assert_eq!(decl.mods.has(Mods::BROKEN), is_broken, "{count} {text:.20}");
            assert_eq!(most, Some(count.min(256)), "{count} {text:.20}");
        }
    }
    // An accessor for each component, and the canonical constructor.
    let record = unit(&format!("record R({}) {{ }}", many(255)));
    assert_eq!(record.types[0].methods.len(), 256);
    let fields = many(256).replace(',', ";");
    let lombok = |mark: &str| {
        let found = unit(&format!("import lombok.*; @{mark} class A {{ {fields}; }}"));
        found.types[0].mods.has(Mods::BROKEN)
    };
    assert_eq!(
        [lombok("AllArgsConstructor"), lombok("Data")],
        [true, false]
    );
}

/// Third review of #679: the work of each `@Builder` was compared alone with what a class may ask, and builders of one name
/// each kept the same setters.
#[test]
fn the_builders_of_a_file_are_counted_together() {
    let params: Vec<String> = (0..200).map(|it| format!("int a{it}")).collect();
    let builder = |index: usize, more: &str| {
        let types = params.join(",").replacen("int", &format!("M{index}"), 1);
        format!("@Builder(builderClassName = \"All\"{more}) static A of{index}({types}) {{ return null; }}")
    };
    let of = |count: usize, more: &str| {
        let all: String = (0..count).map(|it| builder(it, more)).collect();
        let found = unit(&format!("import lombok.*; class A {{ {all} }}"));
        let all = found.types.iter().find(|it| &*it.name == "All");
        let count = all.map_or(0, |it| it.methods.len());
        (count, found.types[0].mods.has(Mods::BROKEN))
    };
    // A setter for each value, `build` and `toString`.
    assert_eq!(of(100, ""), (202, false));
    let prefix = format!(", setterPrefix = \"{}\"", "s".repeat(4_000));
    assert!(!of(50, &prefix).1);
    assert!(of(100, &prefix).1);
}

/// Review of #679: `values[]` is an array, whatever the type before it.
#[test]
fn an_accessor_has_the_dimensions_of_its_field() {
    let found =
        unit("import lombok.*; class A { @Getter private String values[], one, grid[][]; }");
    let results = found.types[0].methods.iter().map(|it| it.result.clone());
    let string = || TypeRef::named("String");
    let expected = [string().array(1), string(), string().array(2)];
    assert_eq!(results.collect::<Vec<_>>(), expected);
}

/// Review of #679: a loop ends only by a `break` when its condition is a constant expression of the value `true` (JLS
/// §14.22, §15.29). `true`: `javac` 21 takes the lambda for a function that gives a value, and for one that gives none.
#[test]
fn a_constant_condition_ends_no_loop() {
    let of = |condition: &str| {
        let source = format!(
            "class A {{ static final boolean GO = true; boolean go; int n; Object f = (F) () -> {{ while ({condition}) {{ }} }}; }}"
        );
        let found = unit(&source);
        let mut all = found.exprs.iter();
        let gives = all.find_map(|it| match it {
            Expr::Lambda(it) => Some(it.gives),
            _ => None,
        });
        let gives = gives.expect("a lambda");
        assert!(gives.nothing, "{condition}");
        (gives.value, gives.is_open)
    };
    for condition in [
        "true",
        "(true)",
        "1 == 1",
        "!false",
        "2 * 3 > 5 && true",
        "0x10 == 16",
        "1_000L >= 010",
        "-2147483648 < 0",
        "1 << 33 == 2",
        "true ? 1 < 2 : false",
        "go() ? true : true",
        "((true ? 1 : 2L) << 32) != 1",
        "((false ? 1L : 1) << 32) != 1",
        "((true ? 1 : 2) << 32) == 1",
    ] {
        let expected = (!condition.starts_with("go"), false);
        assert_eq!(of(condition), expected, "{condition}");
    }
    for condition in [
        "GO",
        "A.GO",
        "INHERITED",
        "'a' == 97",
        "\"a\" == \"a\"",
        "1.0 > 0",
        "true || Flags.flag",
        "Flags.flag || true",
        "!(false && Flags.flag)",
        "true ? true : Flags.flag",
        "(true ? 1 : 'a') == 1",
    ] {
        assert_eq!(of(condition), (false, true), "{condition}");
    }
    for condition in [
        "go",
        "this.go",
        "n < 1",
        "1 == 2",
        "1 / 0 == 0",
        "go()",
        "n == n",
        "((true ? 1 : 2L) << 32) == 1",
        "true || go",
    ] {
        assert_eq!(of(condition), (false, false), "{condition}");
    }
}

/// Security review of #678: `toBuilder` looked through the whole builder for each setter.
#[test]
fn a_builder_of_many_values_has_a_setter_for_each() {
    let count = 40_000;
    let fields: String = (0..count).map(|it| format!("int c{it};")).collect();
    let text = format!(
        "import lombok.*; @Builder(toBuilder=true) class A {{ {fields} static class ABuilder {{ ABuilder c7(int c7) {{ return this; }} }} }}"
    );
    let found = unit(&text);
    let builder = found.types.iter().find(|it| &*it.name == "ABuilder");
    let methods = &builder.expect("the builder").methods;
    // And `build` and `toString`.
    assert_eq!(methods.len(), count + 2);
    let marked = methods.iter().filter(|it| it.mods.has(Mods::MARKED));
    assert_eq!(marked.map(|it| &*it.name).collect::<Vec<_>>(), ["c7"]);
}

/// Third review of #678: each of these short texts asks for a list as long as it is, as many times.
#[test]
fn a_member_that_no_text_writes_is_held_within_a_limit() {
    let many = |of: &dyn Fn(usize) -> String| (0..10_000).map(of).collect::<String>();
    let list = many(&|it| format!(",int c{it}"));
    let record = format!("record A(int c{list}) {{ {} }}", many(&|_| "A { } ".into()));
    let list = many(&|it| format!(",T{it}"));
    let builders = many(&|_| "@Builder A() { } ".into());
    let builder = format!("import lombok.Builder; class A<T{list}> {{ {builders} }}");
    // The size of what is copied is not read again once the limit is passed.
    let wide = format!("M<T{}>", ",T".repeat(200_000));
    let wide_record = format!("record A({wide} a) {{ {} }}", many(&|_| "A { } ".into()));
    let wide_builder = format!("import lombok.Builder; class A<T extends {wide}> {{ {builders} }}");
    for text in [record, builder, wide_record, wide_builder] {
        let found = unit(&text);
        let held = |it: &Method| it.params.len() + it.type_params.len();
        let methods = found.types.iter().flat_map(|it| &it.methods);
        assert!(methods.map(held).sum::<usize>() < 2_000_000);
        assert!(found.types[0].mods.has(Mods::BROKEN));
    }
    let one = unit("record A(int a, int b) { A { } }");
    assert_eq!(
        one.types[0].methods.first().map(|it| it.params.len()),
        Some(2)
    );
    assert!(!one.types[0].mods.has(Mods::BROKEN));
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
    for spaced in [
        "init-method = \"open\"",
        "init-method=\n'open'",
        "method =\"open\"",
    ] {
        let unit = unread("src/beans.xml", Some(spaced));
        assert!(unit.mentions.iter().any(|it| **it == *"open"), "{spaced}");
    }
    assert!(is_kept("a/Api.java.ftl") && is_kept("build.gradle.kts") && is_kept("pom.xml"));
}

#[test]
fn a_text_that_calls_gives_its_names() {
    let has = |source: &str, name: &str| unit(source).mentions.iter().any(|it| **it == *name);
    let rule = "class A { @PreAuthorize(\"@rights.may(#user.name)\") void m() { f(); } }";
    assert!(has(rule, "may") && has(rule, "getName") && !has(rule, "f"));
    assert!(!has("class A { @Path(\"/a/b\") void m() { f(); } }", "b"));
}

/// Review of #677: a level of the nest asked its last arm twice, so forty levels took about 10^12 steps.
#[test]
fn a_nest_of_arrow_switches_takes_a_step_for_each_level() {
    let nest = |count: usize, end: &str| {
        let (open, close) = (
            "switch (x) { default -> { ".repeat(count),
            "} } ".repeat(count),
        );
        let source = format!(
            "class A {{ void t(int x) {{ Runnable r = () -> {{ {open}{end}{close}}}; }} }}"
        );
        let unit = unit(&source);
        let lambda = unit.exprs.iter().find_map(|it| match it {
            Expr::Lambda(it) => Some(it.gives),
            _ => None,
        });
        lambda.map(|it| (it.value, it.nothing))
    };
    assert_eq!(nest(60, "return 1; "), Some((true, false)));
    assert_eq!(nest(60, "x++; "), Some((false, true)));
    assert_eq!(nest(60, "throw null; "), Some((true, true)));
}

/// Review of #677: each pair of brackets was a level of the type.
#[test]
fn an_array_has_no_more_dimensions_than_a_class_file_allows() {
    let (most, over) = ("[]".repeat(255), "[]".repeat(20_000));
    for more in [&most, &over] {
        let unit = unit(&format!("class A {{ int{more} a; int b{more}; int{more} c() {{ return new int{more} {{}}; }} }}"));
        let ty = &unit.types[0].fields[0].ty;
        let int = || Box::new(TypeRef::Prim(Prim::Int));
        assert_eq!(*ty, TypeRef::Array(int(), 255));
    }
}

/// Hostile classes, found on 1 January 2027 after the review of #678: each member held or read the whole of what its class
/// writes, so that one megabyte of source took gigabytes or minutes.
#[test]
fn what_a_class_writes_once_is_not_held_by_each_of_its_members() {
    let many = |count: usize, one: &dyn Fn(usize) -> String| -> String {
        (0..count).map(one).collect::<Vec<_>>().join(",")
    };
    let setters = |params: usize| {
        let params = many(params, &|it| format!("T{it}"));
        let source = format!("package p; import lombok.*; import lombok.experimental.*; @Setter @Accessors(chain = true) class A<{params}> {{ int a, b; }}");
        let unit = unit(&source);
        let setters = unit.types[0].methods.iter().filter(|it| is_generated(it));
        let of = |it: &Method| matches!(&it.result, TypeRef::Named(it) if it[0].1.len() > 1);
        setters.map(of).collect::<Vec<_>>()
    };
    assert_eq!([setters(64), setters(65)], [[true; 2], [false; 2]]);

    let prefixed = |size: usize| {
        let names = many(1_000, &|it| format!("int a{it}"));
        let prefix = "s".repeat(size);
        let fields = names.replace(',', "; ");
        let source = format!("package p; import lombok.*; import lombok.experimental.*;\n@Data @Accessors(prefix = {{\"{prefix}\", \"\"}}) class A {{ {fields}; }}\nclass B {{ @Builder(setterPrefix = \"{prefix}\") B({names}) {{ }} }}");
        let unit = unit(&source);
        let of = |name: &str| {
            let mut all = unit.types.iter();
            let found = all.find(|it| &*it.name == name).expect("a class");
            let generated = found.methods.iter().filter(|it| is_generated(it)).count();
            (generated > 0, found.mods.has(Mods::BROKEN))
        };
        [of("A"), of("B")]
    };
    // No constructor has a thousand parameters.
    assert_eq!(prefixed(10), [(true, false), (true, true)]);
    assert_eq!(prefixed(70_000), [(false, true); 2]);

    let wide = |count: usize| {
        let (args, names) = (
            many(count, &|_| "T".to_owned()),
            many(count, &|it| format!("a{it}")),
        );
        let unit = unit(&format!(
            "package p; class A {{ M<{args}> {names}; void f() {{ M<{args}> {names}; }} }}"
        ));
        let in_body = unit.stmts.iter().find_map(|it| match it {
            Stmt::Local(ty, _) => Some(ty.clone()),
            _ => None,
        });
        [Some(unit.types[0].fields[0].ty.clone()), in_body]
            .map(|it| it == Some(TypeRef::Named(Vec::new().into())))
    };
    assert_eq!([wide(1_000), wide(3_000)], [[false; 2], [true; 2]]);
}

/// Second review of #679: each of these constructors read every field of its record again.
#[test]
fn the_fields_of_a_record_are_not_read_again_for_each_constructor() {
    let (fields, makers) = (",a".repeat(200_000), "A{} ".repeat(100_000));
    let found = unit(&format!("record A() {{ static int a{fields}; {makers} }}"));
    assert_eq!(found.types[0].methods.len(), 100_000);
}

/// Second review of #679: each of these annotations read every later type of the file, and every method of the builder.
#[test]
fn a_builder_is_found_again_without_reading_the_file() {
    let many = |of: &dyn Fn(usize) -> String| (0..10_000).map(of).collect::<String>();
    let (makers, types) = (
        many(&|it| format!("@Builder(toBuilder=true) A(int a{it}) {{ }} ")),
        many(&|it| format!("class C{it} {{ }} ")),
    );
    let methods = many(&|it| format!("void m{it}() {{ }} "));
    let found = unit(&format!(
        "import lombok.Builder; class A {{ {types} {makers} static class ABuilder {{ {methods} ABuilder a7(int a7) {{ return this; }} }} }}"
    ));
    let builders: Vec<_> = found
        .types
        .iter()
        .filter(|it| &*it.name == "ABuilder")
        .collect();
    assert_eq!(builders.len(), 1);
    let marked = builders[0]
        .methods
        .iter()
        .filter(|it| it.mods.has(Mods::MARKED));
    assert_eq!(marked.map(|it| &*it.name).collect::<Vec<_>>(), ["a7"]);
}

/// A local class that has the name of a builder is another class.
#[test]
fn a_local_class_is_not_the_builder_of_the_class_around_it() {
    let found =
        unit("import lombok.Builder; @Builder class A { int a; void m() { class ABuilder { } } }");
    let builders = found.types.iter().filter(|it| &*it.name == "ABuilder");
    assert_eq!(
        builders.map(|it| it.is_local).collect::<Vec<_>>(),
        [true, false]
    );
}

/// Second review of #679: an accent of its own is a letter for Java.
#[test]
fn a_name_with_a_combining_accent_is_doubted_where_no_parser_reads_it() {
    let mentions = |text: &str| super::mentions::unread("a.jsp", Some(text)).mentions;
    assert!(mentions("a.m\u{301}()").contains(&LOST.into()));
    assert!(!mentions("a.\u{1e3f}()").contains(&LOST.into()));
}

/// Review of #679: `R {}` has the variable number of arguments of its record (JLS §8.10.4.2).
#[test]
fn a_compact_constructor_takes_as_many_arguments_as_its_record() {
    let varargs = |text: &str| unit(text).types[0].methods[0].mods.has(Mods::VARARGS);
    assert!(varargs("record R(int a, String... b) { R { } }"));
    assert!(!varargs("record R(String[] b) { R { } }"));
}

/// Review of #679: `A.\\u006d()` calls `m`, and the parser reads an error there.
#[test]
fn a_name_written_with_escapes_is_a_mention() {
    let found = unit("class B { static void t() { A.\\u006d(); A.g\\uuu006f(); } }");
    for name in ["m", "go"] {
        assert!(found.mentions.iter().any(|it| **it == *name), "{name}");
    }
    let text = super::mentions::unescaped("\\\\u006d \\u00e9 \\u12 \\");
    assert_eq!(text, "\\\\u006d \u{e9} \\u12 \\");
}

/// Review of #680: a field of 1,448 type arguments and as many variables held two million types.
#[test]
fn the_variables_of_a_declaration_share_its_type() {
    let many = |it: &str| vec![it; 1_000].join(",");
    let field = format!("A<{}> {};", many("B"), many("a"));
    let found = unit(&format!(
        "class A {{ {field} {field} }} enum E {{ {} }}",
        many("X")
    ));
    let shared = |fields: &[Field]| {
        let of = |it: &Field| match &it.ty {
            TypeRef::Named(it) => std::sync::Arc::strong_count(it),
            _ => 0,
        };
        fields.iter().map(of).min()
    };
    assert!(shared(&found.types[0].fields[..1_000]) >= Some(1_000));
    let of_constant = |it: &Field| match &it.ty {
        TypeRef::Named(it) => std::sync::Arc::strong_count(&it[0].0),
        _ => 0,
    };
    let held = found.types[1].fields.iter().map(of_constant).min();
    assert!(
        held >= Some(1_000),
        "each constant names its class: {held:?}"
    );
}

/// Second review of #680: each field wrote a method of as many parameters as its type has arguments, and each constructor
/// a copy of the name of its builder.
#[test]
fn the_methods_of_a_builder_hold_no_copy() {
    let many = |it: &str| vec![it; 1_000].join(",");
    let singular = |ty: &str| format!("@Singular {ty} as;");
    let of = |members: &str| {
        unit(&format!(
            "import lombok.*; @Builder class A {{ {members} }}"
        ))
    };
    let adders = |found: &Unit| {
        let methods = found.types.iter().flat_map(|it| &it.methods);
        let adders = methods.filter(|it| &*it.name == "a");
        adders.map(|it| it.params.len()).collect::<Vec<_>>()
    };
    assert_eq!(adders(&of(&singular("List<String>"))), [1]);
    assert_eq!(adders(&of(&singular("Map<String, A>"))), [2]);
    assert_eq!(adders(&of(&singular("ImmutableTable<A, A, A>"))), [3]);
    assert!(adders(&of(&singular(&format!("M<{}>", many("A"))))).is_empty());

    let constructors =
        (0..1_000).map(|it| format!("@Builder(builderMethodName=\"b{it}\") A() {{ }}"));
    let found = of(&constructors.collect::<String>());
    let builder = found.types.iter().find(|it| &*it.name == "ABuilder");
    let held = builder.map(|it| std::sync::Arc::strong_count(&it.name));
    assert!(held >= Some(1_000), "{held:?}");
}
