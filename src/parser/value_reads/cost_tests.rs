//! What a file made to be slow costs. The walk comes after the deadline of the parser and has none of its own, so it
//! must stay linear in the text.

use std::time::{Duration, Instant};

use super::value_reads;
use crate::parser::{grammar_for, Language};

/// What stands before the copies, what is copied, and what stands after.
type Parts = [&'static str; 3];

const COPIES: usize = 20_000;

/// A comment is a child of what it stands in, whatever that is. Five for each copy: a node is small, and 20,000 looks at
/// each child before it take two seconds only.
const COMMENTS: &str = "/**/ /**/ /**/ /**/ /**/ ";

/// The slowest of these takes under a second in a debug build. A walk that looks at the siblings of each copy takes
/// minutes: 12 seconds for 4,000 decorators.
const BOUND: Duration = Duration::from_secs(10);

const LONG: &[(Language, &str, &[Parts])] = &[
    (
        Language::Python,
        "a.py",
        &[
            ["", "@a\n", "def f(): run(g)\n"],
            ["T = [", "a, ", "g]\n"],
            ["", "run(a.b)\n", ""],
            ["", "a, ", "b = g\nrun(g)\n"],
            ["from m import ", "a as b, ", "c\nrun(b)\n"],
            ["def f():\n    global ", "a, ", "g\n    run(g)\n"],
            ["x = [g ", "for a in b ", "]\n"],
            ["def f(", "a=g, ", "b=g): pass\n"],
            [
                "",
                "getattr(a, 'b')\n",
                "from builtins import getattr as look\nlook(a, 'g')\n",
            ],
        ],
    ),
    (
        Language::Rust,
        "a.rs",
        &[
            ["", "m!(a);\n", ""],
            ["fn f() { m!(g ", ", a::<b", "); }"],
            ["fn f() {", "run(a::b);\n", "}"],
            ["fn f() { let (", "a, ", "b) = g; }"],
            ["use m::{", "a as b, ", "c}; fn f() { run(b); }"],
        ],
    ),
    (
        Language::Java,
        "a.java",
        &[
            ["class A { void f() {", "run(A::g);\n", "} }"],
            ["class A { void f() { run(A:: ", "/**/ ", "g); } }"],
        ],
    ),
    (
        Language::Cpp,
        "a.cpp",
        &[
            ["void f() {", "run(&K::g);\n", "}"],
            ["void f() { run<", "a, ", "g>(); }"],
            ["void f() { T ", "a(g), ", "b(g); }"],
            ["void f() { T a(", "g, ", "g); }"],
            ["void f() { T a", COMMENTS, "(g); }"],
        ],
    ),
    (Language::C, "a.c", &[["F t[] = {", "a, ", "g};"]]),
    (
        Language::Go,
        "a.go",
        &[
            ["package a\nvar t = []F{", "a, ", "g}"],
            ["package a\nfunc f() { ", "a, ", "b := g() ; run(g) }"],
        ],
    ),
    (
        Language::TypeScript,
        "a.ts",
        &[
            ["", "run(a.b);\n", ""],
            ["const [", "a, ", "b] = g;"],
            ["const {", "a: b, ", "c} = g;"],
            ["class A { ", "@g ", "f() {} }"],
            ["export default ", COMMENTS, "f; run(g);"],
            ["f ", COMMENTS, "(g);"],
        ],
    ),
    (
        Language::Ruby,
        "a.rb",
        &[["", "run(:a)\n", ""], ["", "a, ", "b = method(:g)\n"]],
    ),
    (
        Language::Swift,
        "a.swift",
        &[
            ["func f() {", "run(a.b)\n", "}"],
            ["func f() { run", COMMENTS, "(g) }"],
            ["func f() { NSSelectorFromString", COMMENTS, "(\"g\") }"],
        ],
    ),
    (
        Language::Kotlin,
        "a.kt",
        &[
            ["fun f() { o.getMethod", COMMENTS, "(\"g\") }"],
            ["fun f() { o.getMethod(", COMMENTS, "\"g\") }"],
        ],
    ),
];

/// The time of the walk alone.
fn time_of_the_walk(language: Language, file: &str, source: &str) -> Duration {
    let mut parser = tree_sitter::Parser::new();
    let grammar = grammar_for(language, file).expect("a grammar");
    parser.set_language(&grammar).expect("the grammar is ours");
    let tree = parser.parse(source, None).expect("no deadline here");
    let start = Instant::now();
    let read = value_reads(language, source, tree.root_node());
    let time = start.elapsed();
    assert!(!read.is_empty(), "{file} reads nothing");
    time
}

#[test]
fn a_long_list_takes_a_time_that_grows_with_its_length_and_no_more() {
    for (language, file, sources) in LONG {
        for [head, part, tail] in *sources {
            let source = format!("{head}{}{tail}", part.repeat(COPIES));
            let time = time_of_the_walk(*language, file, &source);
            assert!(time < BOUND, "{file}: {head}{part}.. took {time:?}");
        }
    }
}

#[test]
fn many_names_and_many_uses_of_them_are_not_multiplied() {
    let many = |write: fn(usize) -> String| (0..COPIES).map(write).collect::<String>();
    let aliased =
        many(|i| format!("from m import a{i} as b{i}\n")) + &many(|i| format!("b{i}(b{i})\n"));
    let locals = "def f():\n".to_string()
        + &many(|i| format!("  a{i} = 1\n"))
        + &many(|i| format!("  run(a{i}, g)\n"));
    let ordered = "package a\nfunc f() {\n".to_string()
        + &many(|i| format!("a{i} := 1\n"))
        + &many(|i| format!("run(a{i}, g)\n"))
        + "}";
    let python = Language::Python;
    for (language, file, source) in [
        (python, "a.py", aliased),
        (python, "a.py", locals),
        (Language::Go, "a.go", ordered),
    ] {
        let time = time_of_the_walk(language, file, &source);
        assert!(time < BOUND, "{file}: {} took {time:?}", &source[..40]);
    }
}

#[test]
fn many_names_in_functions_nested_deep_are_not_moved_once_for_each_function() {
    let names: String = (0..COPIES).map(|i| format!("n{i}, ")).collect();
    let source = format!("x = {}[{names}]\n", "lambda: ".repeat(100));
    let time = time_of_the_walk(Language::Python, "a.py", &source);
    assert!(time < BOUND, "took {time:?}");
}
