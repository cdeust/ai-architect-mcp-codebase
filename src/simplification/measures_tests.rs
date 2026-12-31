//! What the measures of a function count, in each language.

use std::collections::BTreeSet;

use super::ast_metrics;
use crate::decisions::complexity::measures::Counts;
use crate::parser::Language;

fn measure(tree: &tree_sitter::Tree, source: &str, lines: (u32, u32)) -> Counts {
    let functions = ast_metrics::find_functions(tree.root_node(), &BTreeSet::from([lines]));
    let node = functions.get(&lines).copied();
    ast_metrics::measure_symbol_complexity(node, source, lines).expect("measures")
}

#[test]
fn single_line_rust_and_python_functions_measure_full_complexity() {
    let rust_src = "pub fn dense(x: i32, a: bool, b: bool) -> i32 { if x > 0 { if a && b { 2 } else { 1 } } else { 0 } }\n";
    let rust_tree =
        ast_metrics::parse_source_tree(rust_src, "src/lib.rs", Language::Rust).expect("parse rust");
    let rust_m = measure(&rust_tree, rust_src, (1, 1));
    assert!(
        rust_m.cyclomatic >= 4 && rust_m.nesting >= 2 && rust_m.cognitive >= 4,
        "single-line rust function must not collapse to a leaf: {rust_m:?}"
    );

    let py_src = "def dense(x, a, b): return 2 if (x > 0 and a or b) else 0\n";
    let py_tree =
        ast_metrics::parse_source_tree(py_src, "app.py", Language::Python).expect("parse python");
    let py_m = measure(&py_tree, py_src, (1, 1));
    assert!(
        py_m.cyclomatic >= 4 && py_m.nesting >= 1 && py_m.cognitive >= 3,
        "single-line python function must not collapse to a leaf: {py_m:?}"
    );
}

#[test]
fn a_level_ends_with_the_nodes_below_the_one_that_opened_it() {
    let src = "\
fn levels(a: bool, b: bool) {
    if a {
        while b {
            run();
        }
        call(|| if b {});
    }
    if a && b {}
    fn inner(c: bool) {
        if c {}
    }
}
";
    let tree = ast_metrics::parse_source_tree(src, "src/lib.rs", Language::Rust).expect("parse");
    let counts = measure(&tree, src, (1, 12));
    // Paths: the function, `if a`, `while b`, `if b` in the closure, `if a && b` and its `&&`.
    assert_eq!(counts.cyclomatic, 6);
    // `if a` is at level 1, `while b` at 2, `if b` at 3 in the closure's level, `if a && b` at 1.
    assert_eq!(counts.cognitive, 1 + 2 + 3 + 1 + 1);
    assert_eq!(counts.nesting, 3);
    assert_eq!(counts.lines, 12);
}

#[test]
fn ruby_and_go_control_flow_nodes_are_measured_accurately() {
    let ruby_src = r#"
def process(x, flag)
  if x > 0 && flag
    while x > 1
      unless x == 2
        x -= 1
      end
    end
  elsif x < 0
    case x
    when -1
      return 1
    else
      return 2
    end
  end
  x
end
"#;
    let ruby_tree =
        ast_metrics::parse_source_tree(ruby_src, "app.rb", Language::Ruby).expect("parse ruby");
    let ruby_m = measure(&ruby_tree, ruby_src, (2, 18));
    assert!(
        ruby_m.cyclomatic >= 7 && ruby_m.nesting >= 3 && ruby_m.cognitive >= 8,
        "ruby control flow must be counted: {ruby_m:?}"
    );

    let go_src = r#"package main

func classify(x int, ok bool) int {
	switch x {
	case 1:
		if ok && x > 0 {
			return 1
		}
	case 2:
		return 2
	default:
		return 0
	}
	return -1
}
"#;
    let go_tree =
        ast_metrics::parse_source_tree(go_src, "main.go", Language::Go).expect("parse go");
    let go_m = measure(&go_tree, go_src, (3, 15));
    assert!(
        go_m.cyclomatic >= 6 && go_m.nesting >= 2 && go_m.cognitive >= 6,
        "go switch/case/if control flow must be counted: {go_m:?}"
    );
}

/// The measures of the function on the lines of `source` from `first` on.
fn measure_from(first: u32, source: &str, file: &str, language: Language) -> Counts {
    let tree = ast_metrics::parse_source_tree(source, file, language).expect("parses");
    assert!(!tree.root_node().has_error(), "{language:?}: {source}");
    let last = first + source.lines().skip(first as usize - 1).count() as u32 - 1;
    measure(&tree, source, (first, last))
}

fn paths_cost_and_levels(counts: Counts) -> (usize, usize, usize) {
    (counts.cyclomatic, counts.cognitive, counts.nesting)
}

#[test]
fn a_branch_counts_once_in_every_language() {
    let cases = [
        (Language::Rust, "a.rs", 1, "fn f(a: bool, y: Y) {\n if a { while b() { run(); } } else { for x in y { run(); } }\n}\n"),
        (Language::Python, "a.py", 1, "def f(a, y):\n    if a:\n        while b():\n            run()\n    else:\n        for x in y:\n            run()\n"),
        (Language::TypeScript, "a.ts", 1, "function f(a: boolean, y: Y) {\n if (a) { while (b()) { run(); } } else { for (const x of y) { run(); } }\n}\n"),
        (Language::Java, "A.java", 2, "class A {\n void f(boolean a, Y y) {\n if (a) { while (b()) { run(); } } else { for (X x : y) { run(); } } } }\n"),
        (Language::Kotlin, "a.kt", 1, "fun f(a: Boolean, y: Y) {\n if (a) { while (b()) { run() } } else { for (x in y) { run() } }\n}\n"),
        (Language::Swift, "a.swift", 1, "func f(a: Bool, y: Y) {\n if a { while b() { run() } } else { for x in y { run() } }\n}\n"),
        (Language::Go, "a.go", 2, "package a\nfunc f(a bool, y Y) {\n if a { for b() { run() } } else { for x := range y { run(x) } }\n}\n"),
        (Language::C, "a.c", 1, "void f(int a, int y) {\n if (a) { while (b()) { run(); } } else { for (;y;) { run(); } }\n}\n"),
        (
            Language::ObjC,
            "a.m",
            1,
            "void f(BOOL a, Y y) {\n if (a) { while (b()) { run(); } } else { for (X *x in y) { run(); } }\n}\n",
        ),
        (Language::Cpp, "a.cpp", 1, "void f(bool a, Y y) {\n if (a) { while (b()) { run(); } } else { for (auto x : y) { run(); } }\n}\n"),
        (Language::Ruby, "a.rb", 1, "def f(a, y)\n if a\n  while b\n   run\n  end\n else\n  for x in y\n   run\n  end\n end\nend\n"),
        (Language::CSharp, "A.cs", 2, "class A {\n void F(bool a, Y y) {\n if (a) { while (B()) { Run(); } } else { foreach (var x in y) { Run(); } }\n} }\n"),
    ];
    for (language, file, first, source) in cases {
        let counts = measure_from(first, source, file, language);
        // The function, `if`, `while`, `else` and `for`. Each loop is on the second level.
        assert_eq!(
            paths_cost_and_levels(counts),
            (5, 1 + 2 + 1 + 2, 2),
            "{language:?}"
        );
    }
}

#[test]
fn a_keyword_counts_where_no_other_node_stands_for_its_branch() {
    let cases = [
        // `match`, two arms and the guard of one.
        (Language::Rust, "a.rs", "fn f(a: A) {\n match a { x if x > b() => run(), _ => stop() }\n}\n", (5, 1 + 1 + 1 + 1, 1)),
        // The `else` of a `let`.
        (Language::Rust, "a.rs", "fn f(a: A) {\n let Some(x) = a else { return; };\n run(x);\n}\n", (2, 1, 0)),
        // What a macro takes is a list of words. The grammar knows `if` there, and not `else`.
        (Language::Rust, "a.rs", "fn f(a: bool) {\n show!(if a { 1 } else { 2 });\n}\n", (2, 1, 0)),
        (Language::Rust, "a.rs", "fn f(a: A) {\n struct B;\n impl<T> C<T> for B where for<'a> T: D<'a> {}\n run(a);\n}\n", (1, 0, 0)),
        (Language::Python, "a.py", "def f(y):\n    return [run(x) for x in y if x]\n", (3, 2, 0)),
        (Language::Python, "a.py", "def f(a):\n    return 1 if a else 2\n", (2, 1, 1)),
        // A function in a function opens a level and is no path.
        (Language::Python, "a.py", "def f(a):\n    return lambda x: x if a else 2\n", (2, 2, 2)),
        (Language::Swift, "a.swift", "func f(a: A?) {\n guard let x = a else { return }\n run(x)\n}\n", (2, 1, 1)),
        (Language::TypeScript, "a.ts", "function f(a: A) {\n do { run(); } while (a);\n}\n", (2, 1, 1)),
        // `switch` and three labels, of which two share their code.
        (Language::TypeScript, "a.ts", "function f(a: A) {\n switch (a) { case 1: case 2: run(); break; case 3: stop(); }\n}\n", (5, 1 + 3, 1)),
    ];
    for (language, file, source, expected) in cases {
        let counts = measure_from(1, source, file, language);
        assert_eq!(paths_cost_and_levels(counts), expected, "{source}");
    }
    let java = "class A {\n void f(int a) {\n switch (a) { case 1: case 2: run(); break; case 3: stop(); } } }\n";
    let counts = measure_from(2, java, "A.java", Language::Java);
    assert_eq!(paths_cost_and_levels(counts), (5, 1 + 3, 1));
}
