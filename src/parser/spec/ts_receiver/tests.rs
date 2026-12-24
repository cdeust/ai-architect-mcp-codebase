use super::*;

fn hint_of(src: &str, callee: &str) -> Vec<(String, String)> {
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
        .expect("typescript grammar");
    let tree = parser.parse(src, None).expect("parse");
    let mut stack = vec![tree.root_node()];
    while let Some(n) = stack.pop() {
        if n.kind() == "call_expression"
            && n.child_by_field_name("function")
                .is_some_and(|f| text(src, f) == callee)
        {
            return ReceiverScopes::default().constructed_receiver_properties(src, n);
        }
        let mut cursor = n.walk();
        for c in n.children(&mut cursor) {
            stack.push(c);
        }
    }
    panic!("no call {callee} in fixture");
}

fn constructed(ty: &str) -> Vec<(String, String)> {
    vec![
        ("receiver_hint".to_string(), ty.to_string()),
        ("receiver_hint_via".to_string(), "constructed".to_string()),
    ]
}

#[test]
fn only_a_static_name_on_an_instance_method_can_replace_this() {
    for ctor in [
        r#""constructor"() { return new Other(); }"#,
        "'constructor'() { return new Other(); }",
        r"constr\u0075ctor() { return new Other(); }",
        r#""constr\x75ctor"() { return new Other(); }"#,
    ] {
        let code = format!(
            "class Other {{ run() {{}} }} class Worker {{ {ctor} run() {{}} }} \
                 function go() {{ const work = new Worker(); work.run(); }}"
        );
        assert!(hint_of(&code, "work.run").is_empty(), "{ctor}");
    }
    for member in [
        r#"static "constructor"() { return new Other(); }"#,
        r#"["constructor"]() { return new Other(); }"#,
        r#""helper"() { return new Other(); }"#,
        r#""he\u006cper"() { return new Other(); }"#,
        "'constructor'() { this.ready = true; }",
    ] {
        let code = format!(
            "class Other {{ run() {{}} }} class Worker {{ {member} run() {{}} }} \
                 function go() {{ const work = new Worker(); work.run(); }}"
        );
        assert_eq!(
            hint_of(&code, "work.run"),
            constructed("Worker"),
            "{member}"
        );
    }
}

#[test]
fn an_empty_quoted_member_name_is_not_a_constructor() {
    for name in ["''", "\"\""] {
        let code = format!(
            "class Other {{ run() {{}} }} \
                 class Worker {{ {name}() {{ return new Other(); }} run() {{}} }} \
                 function go() {{ const work = new Worker(); work.run(); }}"
        );
        assert_eq!(hint_of(&code, "work.run"), constructed("Worker"), "{name}");
    }
}

#[test]
fn default_values_read_escaped_bindings_without_declaring_them() {
    for parameters in [r"value = W\u006frker", r"{ value = W\u006frker } = {}"] {
        let code = format!(
            "class Worker {{ run() {{}} }} function go({parameters}) {{ \
                 const work = new Worker(); work.run(); }}"
        );
        assert_eq!(
            hint_of(&code, "work.run"),
            constructed("Worker"),
            "{parameters}"
        );
    }
    let shadow = r"class Other { run() {} } class Worker { run() {} }
            function go(W\u006frker = Other) { const work = new Worker(); work.run(); }";
    assert!(hint_of(shadow, "work.run").is_empty());
}

#[test]
fn imported_spelling_has_its_own_lexical_identity() {
    let expected = vec![
        ("receiver_hint".to_owned(), "worker::Worker".to_owned()),
        (
            "receiver_hint_via".to_owned(),
            crate::graph_store::RECEIVER_HINT_VIA_TS_DIRECT_IMPORT.to_owned(),
        ),
    ];
    for (spec, local) in [
        (r"Wor\u006ber as Local", "Local"),
        (r"W\u006frker", "Worker"),
    ] {
        let code = format!(
            "import {{ {spec} }} from './worker'; \
                 function go() {{ const work = new {local}(); work.run(); }}"
        );
        assert_eq!(hint_of(&code, "work.run"), expected, "{spec}");
    }
}

#[test]
fn const_let_and_var_from_new_carry_the_class() {
    for kw in ["const", "let", "var"] {
        let src = format!("function f() {{ {kw} w = new Worker(1); return w.run(); }}");
        assert_eq!(hint_of(&src, "w.run"), constructed("Worker"), "{kw}");
    }
}

#[test]
fn generic_construction_carries_the_class_name() {
    let src = "const f = () => { const w = new Box<number>(); w.get(); };";
    assert_eq!(hint_of(src, "w.get"), constructed("Box"));
}

#[test]
fn what_the_function_does_not_prove_carries_nothing() {
    let cases = [
        (
            "function f() { let w = new A(); w = new B(); w.run(); }",
            "reassigned",
        ),
        (
            "function f() { const w = new A(); { const w = new B(); w.run(); } }",
            "shadowed",
        ),
        ("function f(w) { w.run(); }", "parameter"),
        ("function f() { const w = make(); w.run(); }", "call value"),
        (
            "function f() { const w = new ns.A(); w.run(); }",
            "qualified ctor",
        ),
        (
            "function f() { w.run(); const w = new A(); }",
            "after the call",
        ),
        (
            "function f() { { const w = new A(); } w.run(); }",
            "inner block",
        ),
        ("function f() { const { w } = o; w.run(); }", "destructured"),
        ("function f() { let w = new A(); w++; w.run(); }", "updated"),
        (
            "function f() { let w = new A(); g(() => { w = 1; }); w.run(); }",
            "closure write",
        ),
        (
            "const w = new A(); function f() { w.run(); }",
            "module scope",
        ),
        ("function f() { const w = new A(); this.w.run(); }", "chain"),
        (
            "function f() { let w = new A(); (w) = new B(); w.run(); }",
            "parenthesized write",
        ),
        (
            "function f() { let w = new A(); w! = new B(); w.run(); }",
            "non-null write",
        ),
        (
            "function f() { let w = new A(); (w as any) = new B(); w.run(); }",
            "as write",
        ),
        (
            "function f() { let w = new A(); (w)++; w.run(); }",
            "parenthesized update",
        ),
        (
            "function f() { const w = new A(); { class w { static run() {} } w.run(); } }",
            "class declaration",
        ),
        (
            "function f() { const w = new A(); g(w => 1); w.run(); }",
            "bare arrow parameter",
        ),
        (
            "class A {} class B {} function f(A: typeof B) { const w = new A(); w.run(); }",
            "constructor parameter",
        ),
        (
            "class A {} function o(A) { function f() { const w = new A(); w.run(); } }",
            "constructor bound by an outer function",
        ),
        (
            "class A {} class B {} A = B; function f() { const w = new A(); w.run(); }",
            "constructor reassigned in the program",
        ),
        (
            "function f() { let w = new A(); (<any>w) = new B(); w.run(); }",
            "type-assertion write",
        ),
        (
            "function f() { let w = new A(); (w satisfies A) = new B(); w.run(); }",
            "satisfies write",
        ),
        (
            "class A { run() {} } function f() { const w = new A(); return class w { static s = w.run(); }; }",
            "named class expression",
        ),
        (
            "class A { run() {} } const g = function A() { const w = new A(); w.run(); };",
            "constructor named by a function expression",
        ),
        (
            "class Other { run() {} } class Worker extends Other { static run() {} } function f() { const w = new Worker(); w.run(); }",
            "static member of the constructed class",
        ),
        (
            "class Worker { static run = () => 1; } function f() { const w = new Worker(); w.run(); }",
            "static field of the constructed class",
        ),
        (
            "class Other { run() {} } class Worker { constructor() { return new Other(); } run() {} } function f() { const w = new Worker(); w.run(); }",
            "constructor returns a replacement",
        ),
        (
            "class B { constructor() { return {}; } } class W extends B { run() {} } function f() { const w = new W(); w.run(); }",
            "base constructor returns a replacement",
        ),
        (
            "import { Base } from './b'; class W extends Base { run() {} } function f() { const w = new W(); w.run(); }",
            "base declared elsewhere",
        ),
        (
            "class W extends mix(A) { run() {} } function f() { const w = new W(); w.run(); }",
            "base is an expression",
        ),
    ];
    for (src, why) in cases {
        let callee = if why == "chain" {
            "this.w.run"
        } else {
            "w.run"
        };
        assert_eq!(hint_of(src, callee), Vec::new(), "{why}");
    }
}

#[test]
fn a_file_local_class_constructed_in_a_function_carries_the_class() {
    let src = "class A { run() {} } function f() { const w = new A(); w.run(); }";
    assert_eq!(hint_of(src, "w.run"), constructed("A"));
}

#[test]
fn an_in_file_chain_without_replacement_carries_the_class() {
    let src = "class B { constructor() { this.x = 1; this.f = () => { return 2; }; } } \
                   class W extends B { run() {} } \
                   function f() { const w = new W(); w.run(); }";
    assert_eq!(hint_of(src, "w.run"), constructed("W"));
}

#[test]
fn explicit_prototype_access_does_not_add_an_inherited_owner() {
    let source = "class Base { run() {} } class W extends Base {} \
                      Base.prototype.run = replacement; \
                      function f() { const w = new W(); w.run(); }";
    assert_eq!(hint_of(source, "w.run"), constructed("W"));
}

#[test]
fn inherited_owner_requires_plain_ancestors_above_the_declaring_class() {
    let cases = [
        ("run = () => 2;", "W"),
        ("constructor() { this.run = () => 2; }", "W"),
        ("unrelated() {}", "Mid"),
    ];
    for (root_member, expected) in cases {
        let code = format!(
            "class Root {{ {root_member} }} class Mid extends Root {{ run() {{}} }} \
                 class W extends Mid {{}} function f() {{ const w = new W(); w.run(); }}"
        );
        assert_eq!(
            hint_of(&code, "w.run"),
            constructed(expected),
            "{root_member}"
        );
    }
}

#[test]
fn destructuring_a_prototype_does_not_add_an_inherited_owner() {
    let cases = [
        ("const { prototype: methods } = Base;", "W"),
        ("const { prototype } = Base;", "W"),
        ("const { prototype = {} } = Base;", "W"),
        ("const { 'prototype': methods } = Base;", "W"),
        ("const { ['prototype']: methods } = Base;", "W"),
        ("const { [key]: methods } = Base;", "W"),
        ("const { label: prototype } = Base;", "Base"),
    ];
    for (binding, expected) in cases {
        let code = format!(
            "class Base {{ run() {{}} }} class W extends Base {{}} {binding} \
                 function f() {{ const w = new W(); w.run(); }}"
        );
        assert_eq!(hint_of(&code, "w.run"), constructed(expected), "{binding}");
    }
}

#[test]
fn computed_prototype_keys_do_not_add_an_inherited_owner() {
    let cases = [
        ("const key = 'prototype'; const value = Base[key];", "W"),
        (
            "const alias = Base; const value = alias['proto' + 'type'];",
            "W",
        ),
        ("const value = Reflect.get(Base, 'prototype');", "W"),
        ("const key = 'prototype'; Reflect.get(Base, key);", "W"),
        ("const value = Reflect.get(Base, 'label');", "Base"),
        ("const value = Base['label'];", "Base"),
        ("const items = [13]; const value = items[0];", "Base"),
    ];
    for (binding, expected) in cases {
        let code = format!(
            "class Base {{ run() {{}} }} class W extends Base {{}} {binding}                  function f() {{ const w = new W(); w.run(); }}"
        );
        assert_eq!(hint_of(&code, "w.run"), constructed(expected), "{binding}");
    }
}

#[test]
fn a_static_member_of_another_name_does_not_decline() {
    let src = "class W { static make() {} run() {} } function f() { const w = new W(); w.run(); }";
    assert_eq!(hint_of(src, "w.run"), constructed("W"));
}

#[test]
fn member_writes_withdraw_only_the_affected_call_hint() {
    let cases = [
        ("w.run = replacement;", false),
        ("(w).run = replacement;", false),
        ("w!.run = replacement;", false),
        ("(w as A).run = replacement;", false),
        (r"w.r\u0075n = replacement;", false),
        (r"w['r\u0075n'] = replacement;", false),
        ("(w).other = replacement;", true),
        ("const prior = (w).run;", true),
        ("(w.run) = replacement;", false),
        ("w.run += replacement;", false),
        ("++w.run;", false),
        ("delete w.run;", false),
        ("w['run'] = replacement;", false),
        ("w[key] = replacement;", false),
        ("[w.run] = values;", false),
        ("for (w.run of values) {}", false),
        ("function later() { w.run = replacement; }", false),
        ("const prior = w.run;", true),
        ("w.other = replacement;", true),
        ("w['other'] = replacement;", true),
        ("other.run = replacement;", true),
    ];
    for (middle, keeps_hint) in cases {
        let code = format!(
            "class A {{ run() {{}} }} function f() {{ const w = new A(); {middle} w.run(); }}"
        );
        let expected = if keeps_hint {
            constructed("A")
        } else {
            Vec::new()
        };
        assert_eq!(hint_of(&code, "w.run"), expected, "{middle}");
    }
}

#[test]
fn member_write_uses_the_canonical_receiver_identity() {
    let cases = [
        ("(/* note */ w).run = replacement;", false),
        (r"\u0077.run = replacement;", false),
        (r"\u{77}.run = replacement;", false),
        (r"\u{78}.run = replacement;", true),
    ];
    let hints = cases.map(|(middle, _)| {
        let code = format!(
            "class A {{ run() {{}} }} function f() {{ const w = new A(); {middle} w.run(); }}"
        );
        !hint_of(&code, "w.run").is_empty()
    });
    assert_eq!(hints, cases.map(|(_, expected)| expected));
}

#[test]
fn member_writes_outside_the_local_function_leave_the_hint() {
    let src = "class A { run() {} } function f() { const w = new A(); w.run(); } \
                   function g() { const w = new A(); w.run = replacement; }";
    assert_eq!(hint_of(src, "w.run"), constructed("A"));
}

#[test]
fn reads_through_wrappers_do_not_decline() {
    let src = "function f() { const w = new A(); g((w as any), w!); w.run(); }";
    assert_eq!(hint_of(src, "w.run"), constructed("A"));
}

/// Review of PR #479: the hint used to rescan the whole enclosing function
/// for every member call. Each scope's table is now built once, whatever
/// the number of calls in it.
#[test]
fn each_scope_is_scanned_once_per_tree() {
    let body = "console.log(i); ".repeat(2_000);
    let src = format!("function f() {{ const w = new A(); {body} w.run(); }}");
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
        .expect("typescript grammar");
    let tree = parser.parse(&src, None).expect("parse");
    let mut scopes = ReceiverScopes::default();
    let mut hints = 0;
    let mut calls = 0;
    let mut stack = vec![tree.root_node()];
    while let Some(n) = stack.pop() {
        if n.kind() == "call_expression" {
            calls += 1;
            if !scopes.constructed_receiver_properties(&src, n).is_empty() {
                hints += 1;
            }
        }
        let mut cursor = n.walk();
        for c in n.children(&mut cursor) {
            stack.push(c);
        }
    }
    assert_eq!(calls, 2_001);
    assert_eq!(hints, 1, "only w.run carries a hint");
    assert_eq!(scopes.builds, 1, "one pass per tree");
}

/// Review of PR #479 (Codex security finding): nested functions made every
/// scope's table walk the whole subtree again, 23.5 s on a 270 KB file of
/// 40 nested functions. The pass now visits each node once, whatever the
/// nesting, and no query adds a visit.
#[test]
fn nested_scopes_are_not_rescanned() {
    let depth = 40;
    let bindings: String = (0..2_000).map(|i| format!("let v{i} = {i}; ")).collect();
    let mut src = String::new();
    for d in 0..depth {
        src.push_str(&format!(
            "function f{d}() {{ const w{d} = new A(); w{d}.run(); "
        ));
    }
    src.push_str(&bindings);
    src.push_str(&"}".repeat(depth));
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
        .expect("typescript grammar");
    let tree = parser.parse(&src, None).expect("parse");
    let mut scopes = ReceiverScopes::default();
    let mut nodes = 0;
    let mut hints = 0;
    let mut stack = vec![tree.root_node()];
    while let Some(n) = stack.pop() {
        nodes += 1;
        if n.kind() == "call_expression"
            && !scopes.constructed_receiver_properties(&src, n).is_empty()
        {
            hints += 1;
        }
        let mut cursor = n.walk();
        for c in n.children(&mut cursor) {
            stack.push(c);
        }
    }
    assert_eq!(hints, depth, "every w<d>.run carries A");
    assert_eq!(scopes.builds, 1);
    assert_eq!(scopes.visits, nodes, "each node visited once");
}

#[test]
fn reads_of_the_name_elsewhere_do_not_decline() {
    let src = "function f() { const w = new A(); log(w); const o = { w }; return w.run(); }";
    assert_eq!(hint_of(src, "w.run"), constructed("A"));
}
