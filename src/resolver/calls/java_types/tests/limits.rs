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
