//! What a hostile or generated source may cost.
use super::{bound, File, Language, Library, Modules, World};
use crate::resolver::calls::java_types::types::{ClassId, Ty};

/// `count` calls, each inside the body of a lambda that the one around it takes.
fn nested(count: usize) -> String {
    let (open, close) = ("run(it -> ".repeat(count), ")".repeat(count));
    format!(
        "package p;\nclass A {{\n  interface F {{ int f(int x); }}\n  interface G {{ int g(A x); }}\n  \
         static int run(F f) {{ return 1; }}\n  static int run(G g) {{ return 1; }}\n  int t() {{ return {open}1{close}; }}\n}}\n"
    )
}

#[test]
fn the_deepest_source_that_the_parser_accepts_fits_the_stack() {
    let deepest = (1..=crate::parser::MAX_TREE_DEPTH).rev().map(nested);
    let deepest = deepest.into_iter().find(|it| {
        crate::parser::parse_file_for_index(it, "p/A.java", crate::parser::Language::Java).is_ok()
    });
    let deepest = deepest.expect("one is accepted");
    let sites = bound(&[("p/A.java", &deepest)]);
    assert!(sites.len() > 100);
}

/// Every use that walks the bounds of the type of `t`: a method, a field, an unboxing, a supertype, an erasure.
fn walked(params: &str) -> Vec<String> {
    let source = format!(
        "package p;\nclass A<{params}> {{\n  T t;\n  void f(int i) {{}}\n  void f(A<?> a) {{}}\n  void g(T[] a) {{}}\n  \
         int m(A raw) {{ t.go(); f(t); raw.t.go(); raw.g(null); return t.size; }}\n  \
         static <{params}> T id(T t) {{ t.go(); return t; }}\n  void n() {{ id(null).go(); }}\n}}\n\
         class B<T extends String> extends A<T> {{ void g(T[] a) {{}} void k() {{ g(null); }} }}\n"
    );
    bound(&[("p/A.java", &source)])
}

#[test]
fn a_bound_that_java_forbids_ends_the_walk() {
    let chain: Vec<_> = (0..5_000)
        .map(|it| format!("T{it} extends T{}", it + 1))
        .collect();
    let chain = format!("T extends T0, {}, T5000", chain.join(", "));
    let branches: Vec<_> = (0..64)
        .map(|it| format!("T{it} extends T{0} & T{0}", it + 1))
        .collect();
    let branches = format!("T extends T0, {}, T64", branches.join(", "));
    for params in [
        "T extends T",
        "T extends U, U extends T",
        "T extends U, U extends V, V extends U",
        "T extends Object & T",
        "T extends T[]",
        &chain,
        &branches,
    ] {
        let sites = walked(params);
        assert!(
            !sites
                .iter()
                .any(|it| it.contains(" go -> ") && !it.ends_with("-> ?")),
            "{params:.40}: {sites:?}"
        );
    }
}

#[test]
fn a_bound_that_java_allows_is_still_walked() {
    let source = "package p;\nclass A<T extends U, U extends V, V extends A<T, U, V>> {\n  T t;\n  void go() {}\n  \
                  void m() { t.go(); }\n  <E extends T> void n(E e) { e.go(); }\n}\n";
    let sites = bound(&[("p/A.java", source)]);
    let found = sites
        .iter()
        .filter(|it| it.contains("go -> A.go:4"))
        .count();
    assert_eq!(found, 2, "{sites:?}");
}

/// What the classes of a file keep of their supertypes, each as many as `(with a source, without)`.
fn kept(source: &str) -> Vec<(usize, usize)> {
    let indexed = crate::parser::parse_file_for_index(source, "p/A.java", Language::Java);
    let unit = indexed.expect("the case parses").java_unit.expect("a unit");
    let count = unit.types.len() as u32;
    let path = "p/A.java".to_owned();
    let files = [File { path, unit }];
    let library = Library::load().expect("the table of the API is read");
    let world = World::new(&files, &library, Modules::new(&[], &files));
    let of = |it: u32| {
        let ancestry = world.ancestry(ClassId(it));
        // Something is left out only of a full list, and then a supertype is unknown.
        let is_full = ancestry.all.len() > 256 || ancestry.outside.len() == 256;
        let is_open = ancestry.outside.contains(&Ty::Unknown);
        assert_eq!(is_open, ancestry.is_cut && it > 250, "{it}");
        assert!(is_full || !is_open);
        (ancestry.all.len(), ancestry.outside.len())
    };
    (0..count).map(of).collect()
}

/// Review of #677: without a bound, each of these takes the square of the number of the classes. What is left out leaves a
/// doubt on every call that it might take.
#[test]
fn a_long_hierarchy_keeps_a_bounded_number_of_supertypes() {
    const COUNT: usize = 600;
    let lines = |of: &dyn Fn(usize, String) -> String| {
        let above = |it: usize| {
            it.checked_sub(1)
                .map_or("java.lang.Object".to_owned(), |it| format!("C{it}"))
        };
        let all: Vec<String> = (0..COUNT).map(|it| of(it, above(it))).collect();
        format!("package p;\n{}\n", all.join("\n"))
    };
    let chain = lines(&|it, above| {
        format!("class C{it} extends {above} {{ void m{it}(Object x) {{}} void t() {{ m{it}(this); m0(this); }} }}")
    });
    let open =
        lines(&|it, above| format!("class C{it} extends {above} implements lib.L{it} {{ }}"));
    let lattice = lines(&|it, _| match it {
        0 | 1 => format!("interface C{it} {{ }}"),
        _ => format!(
            "interface C{it} extends C{}, C{} {{ }}",
            (it & !1) - 1,
            (it & !1) - 2
        ),
    });
    for source in [&chain, &open, &lattice] {
        let kept = kept(source);
        assert_eq!(kept.len(), COUNT);
        assert!(kept.iter().all(|it| it.0 <= 257 && it.1 <= 256), "{kept:?}");
        // As long as nothing is left out, all are there.
        assert_eq!(kept[200].0, 202);
    }
    let sites = bound(&[("p/A.java", &chain)]);
    let of = |class: usize| &sites[2 * class..2 * class + 2];
    assert_eq!(of(200), ["202 m200 -> C200.m200:202", "202 m0 -> C0.m0:2"]);
    assert!(of(500)[0].ends_with("C500.m500:502?"), "{:?}", of(500));
    assert!(!of(500)[1].contains("C0.m0"), "{:?}", of(500));
    let is_sure = |it: &&String| !it.ends_with('?');
    assert_eq!(sites[2 * 300..].iter().filter(is_sure).count(), 0);
}

/// Each of these doubles a type with each statement, call, member or class: without a bound, forty of them never end
/// (review of #677). Past the bound the type is unknown, and no overload is certain.
#[test]
fn a_type_that_doubles_at_each_step_ends() {
    let var = |of: &str, count: usize| {
        let each = (1..=count)
            .map(|it| format!("var x{it} = {of}; ").replace('#', &format!("x{}", it - 1)));
        let all: String = each.collect();
        format!("void t() {{ var x0 = \"\"; {all}use(x{count}); }}")
    };
    let around = |head: &str, count: usize, tail: &str| {
        format!("void t(Q<String> x0, C{count}<String> c) {{ use({head}{tail}); }}")
    };
    let classes = |count: usize| -> String {
        let each =
            (1..=count).map(|it| format!("class C{it}<T> extends C{}<P<T, T>> {{ }}\n", it - 1));
        each.collect()
    };
    let shapes: [&dyn Fn(usize) -> String; 6] = [
        &|it| var("dup(#)", it),
        &|it| var("java.util.Map.of(#, #)", it),
        &|it| around(&"dup(".repeat(it), it, &format!("x0{}", ")".repeat(it))),
        &|it| around("x0", it, &format!("{}.t", ".f".repeat(it))),
        &|it| around("x0", it, &format!("{}.t", ".g()".repeat(it))),
        &|it| around("c", it, ".get()"),
    ];
    for (i, shape) in shapes.iter().enumerate() {
        let of = |count: usize| {
            let source = format!(
                "package p;\nclass P<A, B> {{ }}\nclass Q<T> {{ T t; Q<P<T, T>> f; Q<P<T, T>> g() {{ return null; }} }}\n\
                 class C0<T> {{ T get() {{ return null; }} }}\n{}class A {{\n  static <T> P<T, T> dup(T t) {{ return null; }}\n  \
                 static void use(Object x) {{ }} static void use(String x) {{ }}\n  {}\n}}\n",
                classes(count),
                shape(count)
            );
            let sites = bound(&[("p/A.java", &source)]);
            sites
                .into_iter()
                .find(|it| it.contains(" use -> "))
                .expect("the call is there")
        };
        assert!(!of(4).ends_with('?'), "{i}: {}", of(4));
        assert!(of(40).ends_with('?'), "{i}: {}", of(40));
    }
}

/// The question whether `C` is below the parameter asks thirty of its own kind, each thirty more, and so on.
#[test]
fn a_relation_that_branches_at_each_level_ends() {
    let of = |count: usize| {
        let list = |it: &str| vec![it; count].join(", ");
        let names: Vec<String> = (0..count).map(|it| format!("X{it}")).collect();
        let (names, any) = (names.join(", "), list("? super C"));
        let source = format!(
            "package p;\ninterface N<{names}> {{ }}\nclass C implements N<{}> {{ }}\nclass A {{\n  static void f(N<{any}> x) {{ }}\n  \
             static void f(Object o) {{ }}\n  void t(C a) {{ f(a); }}\n  static void g(String s) {{ }}\n  void u() {{ g(\"\"); }}\n}}\n",
            list(&format!("N<{any}>"))
        );
        bound(&[("p/A.java", &source)])
    };
    assert!(
        of(30)
            .iter()
            .any(|it| it.contains(" f -> ") && it.ends_with('?')),
        "{:?}",
        of(30)
    );
}

/// A chain of modules makes each see all before it, and each keeps its own list.
#[test]
fn a_long_chain_of_modules_keeps_a_bounded_class_path() {
    const COUNT: usize = 1_200;
    let mut files: Vec<(String, String)> = Vec::new();
    for it in 0..COUNT {
        let on = it.checked_sub(1).map_or(String::new(), |it| {
            format!("<dependency><groupId>g</groupId><artifactId>m{it}</artifactId><version>1</version></dependency>")
        });
        let pom = format!("<project><groupId>g</groupId><artifactId>m{it}</artifactId><version>1</version><dependencies>{on}</dependencies></project>");
        files.push((format!("m{it}/pom.xml"), pom));
    }
    let item = "package p; public class Item { public static void go() { } }";
    // No module of the chain asks for the second copy.
    files.push((
        "other/pom.xml".to_owned(),
        files[0].1.replace("m0", "other"),
    ));
    for it in ["m0", "other"] {
        files.push((format!("{it}/src/main/java/p/Item.java"), item.to_owned()));
    }
    let from = [1_000, 1_100].map(|it| format!("m{it}/src/main/java/q/Use.java"));
    for it in &from {
        let text = "package q; class Use { void t() { p.Item.go(); } }";
        files.push((it.clone(), text.to_owned()));
    }
    let all: Vec<(&str, &str)> = files.iter().map(|it| (&*it.0, &*it.1)).collect();
    let (found, ..) = super::resolved(&all);
    let is_certain = from.map(|it| {
        let mut all = found.answers[&it].values();
        all.all(|it| matches!(it, super::Answer::Node { certain: true, .. }))
    });
    assert_eq!(is_certain, [true, false]);
}

/// Review of #677: each name was looked for among all the members of the class.
#[test]
fn a_class_of_many_members_is_read_by_their_names() {
    const COUNT: usize = 8_000;
    let each = (0..COUNT).map(|it| {
        let next = it * 7 % COUNT;
        format!("  static class M{it} {{ M{next} f; static void g(M{it} m) {{ M{it}.g(m); }} }}\n")
    });
    let source = format!("package p;\nclass A {{\n{}}}\n", each.collect::<String>());
    let sites = bound(&[("p/A.java", &source)]);
    assert_eq!(sites.len(), COUNT);
    assert!(!sites.iter().any(|it| it.ends_with('?')));
}

/// Review of #678: a file that has no more steps left its last sites to the rule by the name alone, which says no doubt.
#[test]
fn a_site_past_the_last_step_of_its_file_has_no_answer_by_its_name() {
    let of = |overloads: usize| {
        let each = (0..overloads).map(|it| format!("  <T{it}> void f(T{it} a) {{ }}\n"));
        let calls = "f(s); ".repeat(200);
        let source = format!(
            "package p;\nclass A {{\n{}  void t(String s) {{ {calls} }}\n}}\n",
            each.collect::<String>()
        );
        let (found, ..) = super::resolved(&[("p/A.java", &source)]);
        let answered = found.answers["p/A.java"].len();
        (answered < 200, found.cut.contains("p/A.java"))
    };
    assert_eq!([of(2), of(600)], [(false, false), (true, true)]);
}

/// Third review of #678: every class that a signature names asked each method of its superclass whether another one of them
/// gives the object itself, which is the cube of the text.
#[test]
fn the_doubts_on_generated_code_ask_each_class_once() {
    let many = |count: usize, of: &dyn Fn(usize) -> String| (0..count).map(of).collect::<String>();
    let base = many(10_000, &|it| {
        format!("int m{it}() {{ return {it}; }} int getM{it}() {{ return 0; }} ")
    });
    let below = many(1_000, &|it| format!("class C{it} extends Base {{ }} "));
    let asks = many(1_000, &|it| format!("void f{it}(C{it} it); "));
    let text =
        format!("package p; class Base {{ {base} }} {below} @x.Gen interface M {{ {asks} }}");
    let found = super::libraries::doubts(&[("p/A.java", &text)]);
    let getters = found.iter().filter(|it| it.0.starts_with("Base::getM"));
    assert_eq!(getters.count(), 10_000);
}

/// Review of #679: each name asks the imports of its file, and each use of a class the others of its name.
#[test]
fn the_imports_and_the_copies_of_a_class_are_not_read_again_for_each_name() {
    let many = |count: usize, of: &dyn Fn(usize) -> String| (0..count).map(of).collect::<String>();
    let names = many(20_000, &|it| format!("x{it}.f(); Y{it}.g(); "));
    for import in ["import a.b", "import static a.B", "import a.B"] {
        let end = if import.ends_with('b') || import.contains("static") {
            ".*"
        } else {
            ".Y1"
        };
        let imports = many(15_000, &|it| format!("{import}{it}{end}; "));
        let text = format!("package p; {imports} class A {{ void t() {{ {names} }} }}");
        let sites = bound(&[("p/A.java", &text)]);
        assert!(sites.len() >= 40_000, "{import}");
    }
    let (copies, below) = (
        "class B { void f() { } } ".repeat(15_000),
        "class C extends B { { f(); } } ".repeat(15_000),
    );
    let one = format!("package p; {copies} {below}");
    let local = format!(
        "package p; class D {{ void t() {{ {} {} }} }}",
        "{ class L { } } ".repeat(20_000),
        "new L(); ".repeat(20_000)
    );
    let sites = bound(&[("p/A.java", &one), ("q/A.java", &one), ("p/D.java", &local)]);
    assert!(sites.len() > 30_000);
}

#[test]
fn a_file_sees_its_own_class_then_the_nearest_of_a_name() {
    let class = "package p; class B { void f() { } }";
    let user = "package p; class A { void t(B b) { b.f(); } }";
    let paths: Vec<String> = (0..1_100)
        .map(|it| format!("m{it:04}/src/p/B.java"))
        .collect();
    let mut files: Vec<(&str, &str)> = paths.iter().map(|it| (it.as_str(), class)).collect();
    files.push(("m0700/src/p/A.java", user));
    files.sort_unstable();
    let sites = bound(&files);
    assert_eq!(sites.len(), 1, "{sites:?}");
}

/// Second review of #679: each component asked each bound of its type again.
#[test]
fn a_type_variable_is_asked_once_for_the_methods_of_its_bounds() {
    let (bounds, list) = (vec!["I"; 50_000].join(" & "), ", T a".repeat(50_000));
    let text = format!(
        "package p; interface I {{ String toString(); }} record R<T extends {bounds}>(T b{list}) {{ }}"
    );
    let found = super::libraries::doubts(&[("p/A.java", &text)]);
    assert!(
        found.iter().any(|it| it.0.starts_with("I::toString")),
        "{found:?}"
    );
}

/// Second review of #679: the package stood in the name of each class of the file, and was read again for each name.
#[test]
fn a_long_package_or_import_is_held_once() {
    let many = |of: &dyn Fn(usize) -> String| (0..10_000).map(of).collect::<String>();
    let (package, path) = ("p".repeat(200_000), "q".repeat(200_000));
    let types = many(&|it| format!("class C{it} {{ Gone{it} f; }} "));
    let calls = many(&|it| format!("C{it}.f(); "));
    let text = format!(
        "package {package}; import {path}.Far; import {path}.in.*; {types} class Z {{ Far x; void m() {{ x.g(); {calls} }} }}"
    );
    assert!(text.len() < 1 << 20);
    let sites = bound(&[("p/A.java", &text)]);
    assert_eq!(sites.len(), 10_001);
    assert!(sites[0].ends_with("g -> -"), "{}", sites[0]);
}

/// Second review of #679: what a shared supertype names was read again for each class under it.
#[test]
fn the_arguments_of_a_shared_supertype_are_read_once() {
    let args = vec!["B"; 200].join(", ");
    let many: String = (0..10_000)
        .map(|it| format!("@Made abstract class C{it} extends A {{ }} "))
        .collect();
    let text = format!(
        "package p; class B {{ B() {{ }} }} interface I<T> {{ }} interface M<T> {{ }} abstract class A implements I<M<{args}>> {{ }} {many}"
    );
    let found = super::libraries::doubts(&[("p/A.java", &text)]);
    assert!(found.iter().any(|it| it.0.starts_with("B::")), "{found:?}");
}

/// Third review of #679: each call and each name read again the whole of a declaration that one line writes.
#[test]
fn a_wide_declaration_is_not_read_again_at_each_use() {
    const WIDE: usize = 20_000;
    let many = |of: &dyn Fn(usize) -> String| (0..WIDE).map(of).collect::<Vec<_>>().join(", ");
    let (vars, types) = (many(&|it| format!("T{it}")), many(&|_| "String".to_owned()));
    let bounds = vec!["I"; WIDE].join(" & ");
    let uses = "m(null); a.m(null); A.s(); a.f = null; T19999 v; b.m(a); ".repeat(2_000);
    for (class, method) in [
        (format!("<{vars}>"), String::new()),
        (format!("<T19999 extends {bounds}>"), String::new()),
        ("<T19999>".to_owned(), format!("<{vars}> ")),
        ("<T19999>".to_owned(), format!("<T extends {bounds}> ")),
    ] {
        let text = format!(
            "package p; interface I {{ }} class A{class} {{ A f; {method}void m(Object o) {{ }} static {method}void s() {{ }} void t(A a, A<{types}> b) {{ {uses} }} }}"
        );
        assert!(text.len() < 1 << 20);
        let sites = bound(&[("p/A.java", &text)]);
        assert_eq!(sites.len(), 8_000);
    }
}

/// The sites of a source whose facts no row could hold were looked for by the name alone, each among all the methods of
/// that name.
#[test]
fn no_rule_by_the_name_answers_for_a_source_without_facts() {
    let source = |path: &str, unit| File {
        path: path.to_owned(),
        unit,
    };
    let mut files = vec![
        source("p/A.java", crate::java_unit::unread("p/A.java", None)),
        source("p/B.java", crate::java_unit::Unit::default()),
        source("p/C.kt", crate::java_unit::unread("p/C.kt", None)),
    ];
    let library = Library::load().expect("the table of the API is read");
    let around = super::super::around(&mut files);
    let found = super::super::JavaTypes::of(&files, &library, &around).expect("the types resolve");
    assert_eq!(found.cut, ["p/A.java".to_owned()].into());
}

/// A type nested 30 times had no row, and the calls of its file no answer.
#[test]
fn a_type_nested_as_deep_as_the_parser_reads_hides_no_call() {
    let (open, close) = ("B<".repeat(200), ">".repeat(200));
    let sites = bound(&[(
        "p/A.java",
        &format!(
            "package p; class B<T> {{ T get() {{ return null; }} }} class I {{ void z() {{ }} }}
class A {{ {open}I{close} f; {open}I{close} m() {{ return f; }}
  void t({open}I{close} a) {{
    m().get();
    f{}.z();
  }}
}}",
            ".get()".repeat(200)
        ),
    )]);
    assert_eq!(sites.len(), 203);
    assert!(sites.iter().all(|it| !it.ends_with('?')), "{sites:?}");
}

/// 40,000 dimensions, 250 in each of 160 type arguments, overflowed the stack of a test.
#[test]
fn a_type_of_arrays_of_arrays_ends_no_walk() {
    let ty = format!(
        "{}I{}",
        "B<".repeat(160),
        format!("{}>", "[]".repeat(250)).repeat(160)
    );
    let text = format!("package p; class B<T> {{ }} class I {{ }} class A {{ {ty} f; {ty} m() {{ return f; }} void t({ty} a) {{ m(); this.t(f); }} }}");
    assert_eq!(bound(&[("p/A.java", &text)]).len(), 2);
}

/// Each `super` read every interface of the class.
#[test]
fn the_superclass_is_looked_for_once() {
    let above: Vec<String> = (0..20_000).map(|it| format!("x.J{it}")).collect();
    let text = format!(
        "package p; class B {{ void m() {{ }} }} class A extends B implements {} {{ void m() {{ {} }} }}",
        above.join(","),
        "super.m(); ".repeat(20_000)
    );
    let sites = bound(&[("p/A.java", &text)]);
    assert_eq!(sites.len(), 20_000);
}

/// Each expression looks at the parts of its type, and `this` had one for each type parameter of its class.
#[test]
fn the_type_of_this_has_no_more_parts_than_another() {
    let of = |count: usize| {
        let vars: Vec<String> = (0..count).map(|it| format!("T{it}")).collect();
        let text = format!(
            "package p; class A<{}> {{ T1 f; A<?> a; T1 m() {{ return f; }} void t() {{ {} }} }}",
            vars.join(","),
            "this.m(); m(); f = f; ".repeat(2_000)
        );
        let (found, ..) = super::resolved(&[("p/A.java", &text)]);
        let all = found.answers["p/A.java"].values();
        let is_certain =
            |it: &&super::Answer| matches!(it, super::Answer::Node { certain: true, .. });
        (
            found.answers["p/A.java"].len(),
            all.filter(is_certain).count(),
        )
    };
    assert_eq!(
        [of(255), of(256), of(60_000)],
        [(4_000, 4_000), (4_000, 0), (4_000, 0)]
    );
}

/// The same of the bounds of a method, which no call changes: a copy for each call would end the steps of the file.
#[test]
fn the_bounds_of_a_method_are_shared_by_its_calls() {
    let bounds = vec!["I"; 100_000].join(" & ");
    let uses = "A.s(); this.n().z(); A.f(null); ".repeat(3_000);
    let text = format!(
        "package p; interface I {{ void z(); }} class A {{ static <T extends {bounds}> T s() {{ return null; }} <T extends {bounds}> T n() {{ return null; }} static void f(I a) {{ }} void t() {{ {uses} }} }}"
    );
    let sites = bound(&[("p/A.java", &text)]);
    assert_eq!(sites.len(), 12_000);
    assert!(!sites.iter().any(|it| it.ends_with('?')));
}

/// Third review of #679: each module kept a copy of what a build file says for all of them.
#[test]
fn what_a_build_file_says_for_every_module_is_held_once() {
    const MODULES: usize = 6_000;
    let paths: Vec<String> = (0..MODULES).map(|it| format!("m{it}/core{it}")).collect();
    let gradle = |block: &str| -> Vec<(String, String)> {
        let on = (0..40_000).map(|it| format!("api project(':core{}')\n", it % 1_000));
        let root = format!(
            "{block} {{ dependencies {{ {} }} }}",
            on.collect::<String>()
        );
        let below = paths
            .iter()
            .map(|it| (format!("{it}/build.gradle"), String::new()));
        below.chain([("build.gradle".to_owned(), root)]).collect()
    };
    let maven = |tag: &str| -> Vec<(String, String)> {
        let on = (0..9_000).map(|it| {
            format!(
                "<dependency><artifactId>core{}</artifactId><version>1</version></dependency>",
                it % 1_000
            )
        });
        let on = format!("<dependencies>{}</dependencies>", on.collect::<String>());
        let on = match tag {
            "" => on,
            tag => format!("<{tag}>{on}</{tag}>"),
        };
        let properties: String = (0..1_000)
            .map(|it| format!("<a{it}>{it}</a{it}>"))
            .collect();
        let root = format!("<project><artifactId>root</artifactId><version>1</version><properties>{properties}</properties>{on}</project>");
        let parent = "<parent><artifactId>root</artifactId><version>1</version></parent>";
        let below = paths.iter().enumerate().map(|(i, it)| {
            let pom = format!("<project>{parent}<artifactId>core{i}</artifactId></project>");
            (format!("{it}/pom.xml"), pom)
        });
        below.chain([("pom.xml".to_owned(), root)]).collect()
    };
    let mut same = gradle("subprojects");
    // Each module ends with the same key.
    for it in &mut same {
        it.0 = it.0.replace("/core", "/core/x/y/core");
    }
    for files in [
        gradle("subprojects"),
        gradle("ext.x ="),
        same,
        maven(""),
        maven("dependencyManagement"),
    ] {
        let builds: Vec<(String, crate::java_unit::BuildFile)> = files
            .iter()
            .map(|(path, text)| (path.clone(), crate::java_unit::read_build(path, text)))
            .collect::<Vec<_>>();
        let start = std::time::Instant::now();
        let modules = Modules::new(&builds, &[]);
        assert!(modules.oldest_release(0) == 0);
        // A minute is far over what each takes, and far under what the square of the modules did.
        assert!(start.elapsed().as_secs() < 60, "{:?}", start.elapsed());
        println!("{:?}", start.elapsed());
    }
}

/// Security review of #680: every row was in memory before any was counted.
#[test]
fn the_rows_past_the_budget_are_named_and_not_read() {
    use crate::java_unit::{length, pack, Budget};
    let dir = tempfile::tempdir().expect("a directory");
    let store = crate::graph_store::GraphStore::open_or_create(&dir.path().join("graph"));
    let store = store.expect("a graph");
    store.create_schema().expect("the tables");
    let row = |text: &str| {
        let indexed =
            crate::parser::parse_file_for_index(text, "A.java", Language::Java).expect("it parses");
        pack("A.java", &indexed.java_unit.expect("a unit")).expect("a row")
    };
    let (small, wide) = (
        row("class A { }"),
        row(&format!("class A {{ {} }}", "int a; ".repeat(500))),
    );
    let most = (2 * length(&small)).to_string();
    let mut rows = vec![
        ("a.java".to_owned(), small.clone()),
        ("b.java".to_owned(), b"no frame".to_vec()),
        ("c.java".to_owned(), small.clone()),
        ("d.java".to_owned(), wide),
        ("e.java".to_owned(), small),
    ];
    store.write_java_units(&mut rows).expect("the rows");
    let read = |most: Option<&str>| {
        let budget = Budget::new(most).expect("a budget");
        let found = super::super::read::read(&store, budget).expect("the rows are read");
        let files: Vec<String> = found.files.into_iter().map(|it| it.path).collect();
        (files.join(" "), found.refused.join(" "))
    };
    let said = |files: &str, refused: &str| (files.to_owned(), refused.to_owned());
    // Without the mark of an index that ended, the graph has no facts.
    assert_eq!(read(None), said("", ""));
    store.set_java_fact_form(true).expect("the mark");
    assert_eq!(read(None), said("a.java c.java d.java e.java", "b.java"));
    assert_eq!(
        read(Some(&most)),
        said("a.java c.java", "b.java d.java e.java")
    );
}

/// Review of #680: the search for an argument that is ready read all that were left, and a name asked each class around it
/// for each of its supertypes.
#[test]
fn many_lambdas_and_many_names_end() {
    let lambdas = vec!["x -> { }"; 20_000].join(", ");
    let sites = bound(&[(
        "p/A.java",
        &format!("package p; class A {{ static <T> void m(java.util.function.Consumer<T>... a) {{ }} void t() {{ m({lambdas}); }} }}"),
    )]);
    assert_eq!(sites.len(), 1);
    let above: String = (0..255)
        .map(|it| format!("class C{it} extends C{} {{ }} ", it + 1))
        .collect();
    let around: String = (0..200)
        .map(|it| format!("class D{it} extends C0 {{ "))
        .collect();
    let (names, close) = ("q = q; ".repeat(20_000), "}".repeat(200));
    let text =
        format!("package p; {above} class C255 {{ }} {around} void t() {{ {names} }} {close}");
    assert!(bound(&[("p/A.java", &text)]).is_empty());
}

/// Second review of #680: each capture was compared with every one before it. Two captures of one wildcard are two types
/// (JLS §5.1.10), so that `same(w, w)` is no call of the first method, and `javac` 21 takes the second.
#[test]
fn many_captures_of_one_wildcard_are_compared_once() {
    let class = |body: &str| {
        format!(
            "package p; import java.util.List; class A {{ static List<?> w;
static <T> void same(List<T> a, List<T> b) {{ }}
static void same(Object a, Object b) {{ }}
static <T> void m(List<T>... a) {{ }}
static <T> void m(T a) {{ }}
void t() {{ {body} }} }}"
        )
    };
    let sites = bound(&[("p/A.java", &class("same(w, w); m(w); "))]);
    assert_eq!(sites, ["6 same -> A.same:3", "6 m -> A.m:5"]);
    let many = class(&format!("m({});", vec!["w"; 100_000].join(",")));
    assert_eq!(bound(&[("p/A.java", &many)]).len(), 1);
}
