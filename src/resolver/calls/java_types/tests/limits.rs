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
