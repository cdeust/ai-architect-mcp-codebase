//! Each way that a language has to hand a function over, one line for each. `target` is the function.

use super::tests::reads;
use crate::parser::Language;

const HANDED_OVER: &[(Language, &[&str])] = &[
    (
        Language::Rust,
        &[
            "fn f(s: S) { let S { target: other } = s; let g = target; g(); }",
            "fn f(s: S) { match s { S { target: other } => run(target), _ => {} } }",
            "static T: [fn(); 1] = [target];",
            "fn f() { S { field: target }; }",
            "fn f() { S { target }; }",
            "fn f() -> fn() { &target }",
            "fn f() { let g = target as fn(); g(); }",
            "fn f() { let g = if a { target } else { b }; g(); }",
            "fn f() { let g = match a { _ => target }; g(); }",
            "fn f() { a[pick(target)] = 1; }",
            "fn f() { pick(target).field = 1; }",
            "fn f() { a.field = target; }",
            "fn f() { run(target::<u8>); }",
            "fn f() { run(a::target::<u8>); }",
            "fn f() { run(|| target); }",
            "fn f() { run(Self::target); }",
            "fn f() { let Some(other) = v else { return run(target) }; }",
            "fn f() { m!(target); m!(a => target); }",
            "fn f() { m!(target::<u8>); }",
            "#[arg(value_parser = target)] struct S;",
            "const T: S<F> = S { run: target };",
            "fn f() { let g: fn() = target; g(); }",
            "fn f() { return target; }",
            "fn f() { run((1, target)); }",
        ],
    ),
    (
        Language::Python,
        &[
            "def f(db: Annotated[Session, Depends(target)]): pass",
            "def f(db: Session = Depends(target)): pass",
            "def f():\n    x: Annotated[int, Use(target)] = 1\n",
            "def f() -> Annotated[int, Use(target)]: pass",
            "def f(a):\n    a[pick(target)] = 1\n",
            "def f(a):\n    pick(target).b = 1\n",
            "def f(a):\n    a[target] = 1\n",
            "def f(p):\n    match p:\n        case Point(target=x): run(x)\n    return target\n",
            "def f(p):\n    match p:\n        case {'k': x} if x == target: pass\n",
            "TABLE = {'a': target}",
            "TABLE = [target, *others]",
            "def f(): return target",
            "def f(): yield target",
            "def f(): return lambda: target",
            "def f(): return f'{run(target)}'",
            "def f(): return a if b else target",
            "def f():\n    with run(target) as g: g()\n",
            "def f():\n    for g in (target, other): g()\n",
            "def f():\n    self.field = target\n",
            "class A:\n    field = target\n",
            "@wraps(target)\ndef f(): pass",
            "@other\ndef target(): pass",
            "from builtins import getattr as lookup\ndef f(o): return lookup(o, 'target')()",
            "def f():\n    from operator import methodcaller as m\n    return m('target')\n",
            "def f(o): return getattr(o, 'target')()",
            "def f():\n    global table\n    table = target\n",
            "def f(key=target): pass",
            "def f(): return run(key=target)",
            "def f():\n    if (g := target): g()\n",
        ],
    ),
    (
        Language::TypeScript,
        &[
            "function f(a) { a[pick(target)] = 1; }",
            "function f(a) { pick(target).b = 1; }",
            "function f(a) { a.b = target; }",
            "function f({ target: other }) { run(target); }",
            "function f(g = target) { g(); }",
            "function f() { return { key: target }; }",
            "function f() { return { target }; }",
            "function f() { return [target, ...others]; }",
            "function f() { return `${run(target)}`; }",
            "function f() { return a ? target : b; }",
            "function f() { return a ?? target; }",
            "class A { field = target; }",
            "class A { field = this.target; }",
            "class A { field = this.#target; }",
            "class A { @Use(target) field; }",
            "const g = target as Handler;",
            "const g = <T,>() => target;",
            "const g = target satisfies Handler;",
            "const g = target!;",
            "const g = target.bind(this);",
            "const { target: g } = api; g();",
            "const { target } = api; target();",
            "const g = api?.target;",
            "const x = <Button onClick={target} />;",
            "for (const g of [target]) g();",
            "function* f() { yield target; }",
            "enum E { A = pick(target) }",
            "o['target']();",
        ],
    ),
    (
        Language::Java,
        &[
            "class A { void f() { run(A::target); } }",
            "class A { void f() { run(this::target); } }",
            "class A { void f() { run(super::target); } }",
            "class A { void f() { run(A.this::target); } }",
            "class A { void f() { run(new A()::target); } }",
            "class A { void f() { run(a.b()::target); } }",
            "class A { void f() { run(a.b.C::target); } }",
            "class A { void f() { run(List<String>::target); } }",
            "class A { void f() { run((Runnable) A::target); } }",
            "class A { Runnable r = A::<String>target; }",
            "class A { void f() { A.class.getMethod(\"target\").invoke(a); } }",
        ],
    ),
    (
        Language::Kotlin,
        &[
            "fun f() { run(::target) }",
            "fun f() { run(this::target) }",
            "fun f() { run(A::target) }",
            "fun f() { run(a.b::target) }",
            "fun f() { run(A()::target) }",
            "val g = ::target",
            "fun f(g: () -> Unit = ::target) { g() }",
            "fun f() { A::class.java.getMethod(\"target\") }",
        ],
    ),
    (
        Language::Swift,
        &[
            "func f() { run(target) }",
            "func f() { run(with: target) }",
            "func f() { run(self.target) }",
            "func f() { run(K.target) }",
            "func f() { run(#selector(target)) }",
            "func f() { run(#selector(K.target(_:))) }",
            "func f() { run(target(_:)) }",
            "func f() { a[pick(target)] = 1 }",
            "func f() { a.b = target }",
            "let table = [target]",
            "let table = [\"a\": target]",
            "func f() { let g = a ? target : b; g() }",
            "func f() { let g = a ?? target; g() }",
            "func f() -> F { return target }",
            "func f(g: F = target) { g() }",
            "class A { var g = target }",
            "class A { lazy var g = { target }() }",
            "func f() { guard let g = a else { return run(target) }; g() }",
            "func f() { switch a { case .b: run(target) } }",
        ],
    ),
    (
        Language::ObjC,
        &[
            "@implementation K\n- (void)f { run(target); }\n@end",
            "@implementation K\n- (void)f { run(&target); }\n@end",
            "@implementation K\n- (void)f { [a run:@selector(target)]; }\n@end",
            "@implementation K\n- (void)f { [a run:target]; }\n@end",
            "@implementation K\n- (void)f { self.g = target; }\n@end",
            "@implementation K\n- (void)f { a[pick(target)] = b; }\n@end",
            "@implementation K\n- (void)f { SEL s = NSSelectorFromString(@\"target\"); }\n@end",
            "@implementation K\n- (void)f { run(^{ return target; }); }\n@end",
        ],
    ),
    (
        Language::C,
        &[
            "void f() { void (*cb)(int target); run(target, cb); }",
            "struct ops o = { .run = target };",
            "struct ops o = { target };",
            "struct ops t[] = { { \"a\", target } };",
            "F t[] = { [A] = target };",
            "void (*g)(void) = target;",
            "void f(void) { void (*g)(void) = target; g(); }",
            "void f(void) { F g = &target; g(); }",
            "void f(void) { F g = (F)target; g(); }",
            "void f(void) { F g = a ? target : b; g(); }",
            "void f(void) { a->run = target; }",
            "void f(void) { *a = target; }",
            "void f(void) { a[pick(target)] = 1; }",
            "void f(void) { pick(target)->run = 1; }",
            "void f(void) { run((struct ops){ .run = target }); }",
            "F f(void) { return target; }",
            "void f(void) { REGISTER(target); }",
            "REGISTER(target);",
            "void f(void) { __attribute__((cleanup(target))) int a; }",
            "void f(void) { if (a == target) return; }",
            "void f(void) { F g; g = target; g(); }",
        ],
    ),
    (
        Language::Cpp,
        &[
            "void f() { run<&target>(); }",
            "void f() { run<target>(); }",
            "void f() { W<&K::target> w; }",
            "template <typename T> struct K { W<target> w; };",
            "template <typename target> void f(); void g() { run<target>(); }",
            "using X = W<&target>;",
            "using X = W<int, target>;",
            "template <void (*F)() = target> void run() {}",
            "void f() { run(&K::target); }",
            "void f() { run(K::target); }",
            "void f() { F g{target}; g(); }",
            "void f() { F g(target); g(); }",
            "void f() { auto g = [h = target] { h(); }; g(); }",
            "void f() { auto g = [] { return target; }; g(); }",
            "struct K { F g = target; };",
            "struct K { F g{target}; };",
            "struct K { K() : g(target) {} F g; };",
            "struct K { K() : g{target} {} F g; };",
            "void f(F g = target) { g(); }",
            "void f() { new K(target); }",
            "void f() { a[pick(target)] = 1; }",
            "void f() { for (F g : {target}) g(); }",
            "void f() { std::thread t(target); }",
            "void f() { std::thread t(1, ns::target); }",
            "void f() { std::thread t(ns::target, other); }",
            "auto g = static_cast<F>(target);",
            "void f() { ns::run<ns::target>(); }",
        ],
    ),
    (
        Language::Go,
        &[
            "package a\nfunc f() { var h func(target int); h = nil; run(target, h) }",
            "package a\nvar g = target",
            "package a\nvar t = []F{target}",
            "package a\nvar t = map[string]F{\"a\": target}",
            "package a\nvar o = S{Run: target}",
            "package a\nfunc f() { run(a.target) }",
            "package a\nfunc f() { run(T.target) }",
            "package a\nfunc f() { run((*T).target) }",
            "package a\nfunc f() { a[pick(target)] = 1 }",
            "package a\nfunc f() { pick(target).b = 1 }",
            "package a\nfunc f() { a.b = target }",
            "package a\nfunc f() { g, h := target, b; g(); h() }",
            "package a\nfunc f() { g := F(target); g() }",
            "package a\nfunc f() { run[int](target) }",
            "package a\nfunc f() { run(target[int]) }",
            "package a\nfunc f() F { return target }",
            "package a\nfunc f() { defer run(target) }",
            "package a\nfunc f() { c <- target }",
            "package a\nfunc f() { v.MethodByName(\"target\").Call(nil) }",
            "package a\nfunc f() { if g := target; g != nil { g() } }",
        ],
    ),
    (
        Language::Ruby,
        &[
            "def f; run(&:target); end",
            "def f; run(:target); end",
            "before_action :target",
            "before_action %i[target other]",
            "before_action :\"target\"",
            "def f; method(:target); end",
            "def f; send('target'); end",
            "def f; target; end",
            "def f; a[target] = 1; end",
            "def f; a[pick(target)] = 1; end",
            "def f; a.b = target; end",
            "def f; { key: target }; end",
            "def f; { target: }; end",
            "def f; \"#{target}\"; end",
            "alias other target",
            "alias_method :other, :target",
            "def f(a = target); a; end",
            "def f; return target if a; end",
            "def f; x ||= target; x; end",
            "def f; [target]; end",
        ],
    ),
];

/// `target` names a type, a field, a label or a variable here, or is only called or assigned.
const NOT_HANDED_OVER: &[(Language, &[&str])] = &[
    (
        Language::Rust,
        &[
            "fn f(a: target) -> target { target(1) }",
            "fn f(s: S) { let S { target } = s; run(target); }",
            "fn f(s: S) { run(s.target); s.target = 1; S { target: 1 }; }",
            "fn f() { m!(run::<target>()); }",
        ],
    ),
    (
        Language::Python,
        &[
            "def f(a: target, *b: target, c: target = 1) -> list[target]:\n    x: a.target = 1\n",
            "def f(target): return run(target)",
            "def f(): return run(target=1)",
            "def f(a: Annotated[int, target()]): target()",
        ],
    ),
    (
        Language::TypeScript,
        &[
            "function f(a: target): target { return target(a); }",
            "function f() { return { target: 1 }; }",
            "function f(target) { a[target] = target; }",
        ],
    ),
    (
        Language::Swift,
        &[
            "func f(a: target) { run(target: 1); target(1) }",
            "func f(target: Int) { a[target] = target }",
        ],
    ),
    (
        Language::C,
        &[
            "void f(target a) { target(1); a.target = 1; b->target = 1; }",
            "void f(int target) { a[target] = target; }",
        ],
    ),
    (
        Language::Cpp,
        &[
            "void f(target a) { target b; run<target*>(); target(1); }",
            "void f() { int target = 1; std::thread t(target); }",
            "TEST(suite, target) { target<int>(1); }",
            "template <typename target> struct K { W<target> w; };",
            "template <class... target> void f() { run<W<target>>(); }",
            "template <typename target = int> void f() { run<target>(); }",
            "void f(target); struct K { K(target); void g(target); };",
            "void f() { EXPECT(ns::target<int>()); ns::target<int>(1); }",
        ],
    ),
    (
        Language::Go,
        &[
            "package a\nfunc f(a target) { target(1); b := S{target: 1}; run(b) }",
            "package a\nfunc f(target int) { a[target] = target }",
        ],
    ),
    (
        Language::Ruby,
        &[
            "def f(target); a[target] = target; { target: }; end",
            "def f; run(target: 1); a.target(1); end",
        ],
    ),
];

/// The sources of `table` whose reads name `target`, or do not.
fn sources_where(table: &[(Language, &[&str])], is_read: bool) -> Vec<String> {
    let is_target = |name: &str| name.rsplit(['.', ':', '#']).next() == Some("target");
    let mut found = Vec::new();
    for (language, sources) in table {
        for source in *sources {
            let read = reads(*language, source);
            if read.split(' ').any(is_target) == is_read {
                found.push(format!("{language:?}: {source} => {read:?}"));
            }
        }
    }
    found
}

#[test]
fn a_function_that_is_handed_over_is_read_wherever_it_stands() {
    let lost = sources_where(HANDED_OVER, false);
    assert!(lost.is_empty(), "{}", lost.join("\n"));
}

#[test]
fn a_name_that_is_no_value_is_not_read() {
    let wrong = sources_where(NOT_HANDED_OVER, true);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
