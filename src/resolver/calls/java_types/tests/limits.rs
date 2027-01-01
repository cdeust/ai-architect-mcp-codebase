//! What a hostile or generated source may cost.
use super::bound;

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
