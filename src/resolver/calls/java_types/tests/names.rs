//! JLS §6, §8 and §15.12.1: scopes, members and the class to search.
use super::{bound, check};

#[test]
fn a_call_without_receiver_searches_the_innermost_class_that_has_the_name() {
    check(
        "package p;
class A {
  void m() {}
  void m(int x) {}
  class B {
    void m(String s) {}
    void t() { m(\"\"); A.this.m(1); n(); }
  }
  void n() {}
  Runnable r = new Runnable() { public void run() { m(1); run(); } };
}",
        &[
            "7 m -> A.B.m:6",
            "7 m -> A.m:4",
            "7 n -> A.n:9",
            "10 m -> A.m:4",
            // The graph has no node for a method of an anonymous class.
            "10 run -> -?",
        ],
    );
}

#[test]
fn constructors_are_bound_by_new_this_super_and_enum_constants() {
    check(
        "package p;
class A {
  A(int x) { this(\"\"); }
  A(String x) {}
  static class B extends A { B() { super(1); } }
  static class C {}
  enum E { ONE, TWO(2) { void x() {} }; E() {} E(int x) {} }
  void t() { new A(1); new C(); new A(\"\") {}; new p.A(2); }
  java.util.function.Supplier<C> c = C::new;
  java.util.function.Function<String, A> a = A::new;
}",
        &[
            "3 A -> A.A:4",
            "5 A -> A.A:3",
            "7 E -> A.E.E:7",
            "7 E -> A.E.E:7",
            "8 A -> A.A:3",
            "8 C -> A.C:6",
            "8 A -> A.A:4",
            "8 A -> A.A:3",
            "9 C -> A.C:6",
            "10 A -> A.A:4",
        ],
    );
}

#[test]
fn a_static_import_names_a_method_of_another_file() {
    let found = bound(&[
        ("m/src/p/A.java", "package p;\nimport static q.B.f;\nimport static q.B.C.*;\nclass A { void t() { f(1); g(); } }"),
        ("m/src/q/B.java", "package q;\npublic class B {\n public static void f(int x) {}\n public static class C {\n  public static void g() {}\n } }"),
    ]);
    assert_eq!(found, ["4 f -> B.f:3", "4 g -> B.C.g:5"]);
}

#[test]
fn a_supertype_without_source_leaves_every_choice_likely() {
    check(
        "package p;
class A extends q.Base {
  void m(Object x) {}
  void one() {}
  private void s(String x) {}
  void t() { m(\"\"); one(); other(); s(\"\"); }
}",
        &["6 m -> A.m:3?", "6 one -> A.one:4", "6 s -> A.s:5"],
    );
}

#[test]
fn a_pattern_binds_its_variable_where_the_test_holds() {
    check(
        "package p;
class A {
  record P(String s, Object o) {}
  void m(Object o) {}
  void m(String o) {}
  void t(Object o) {
    if (!(o instanceof String s)) { return; }
    m(s);
    if (o instanceof P(String a, var b) && a.isEmpty()) { m(a); m(b); }
    switch (o) { case String x when x.isEmpty() -> m(x); case P p -> m(p.s()); default -> m(o); }
  }
}",
        &[
            "8 m -> A.m:5",
            "9 m -> A.m:5",
            "9 m -> A.m:4",
            "10 m -> A.m:5",
            "10 m -> A.m:5",
            "10 s -> generated",
            "10 m -> A.m:4",
        ],
    );
}

/// Review of #680. Each target is that of `javac` 21: a loop whose condition is true, and is no constant expression, ends
/// (JLS §14.22), so that `s` is the field after it. `?`: another file decides whether the condition is a constant.
#[test]
fn a_variable_of_a_pattern_is_not_in_scope_after_a_loop_that_may_end() {
    check(
        "package p;
class A {
  static Object s;
  static void m(Object o) {}
  static void m(String o) {}
  void a(Object o) { if (!(o instanceof String s)) while (true || Flags.flag) { } m(s); }
  void b(Object o) { if (!(o instanceof String s)) while (!(false && Flags.flag)) { } m(s); }
  void c(Object o) { if (!(o instanceof String s)) while (true ? true : Flags.flag) { } m(s); }
  void d(Object o) { if (!(o instanceof String s)) do { } while (((true ? 1 : 2L) << 32) == 1); m(s); }
  void e(Object o) { if (!(o instanceof String s)) do { } while (((true ? 1 : 2) << 32) == 1); m(s); }
}
class Flags { static boolean flag; }",
        &[
            "6 m -> A.m:4?",
            "7 m -> A.m:4?",
            "8 m -> A.m:4?",
            "9 m -> A.m:4",
            "10 m -> A.m:5",
        ],
    );
}

/// Review of #680: the variables of the whole file answered for a name, those of other methods too. `javac` 21 takes `s` for
/// the one of the pattern in the first five, and for the field in the others. No answer is sure of the other one.
#[test]
fn a_name_in_a_condition_is_the_variable_in_scope_and_no_other() {
    check(
        "package p;
class A extends Base {
  static Object s;
  static void m(Object o) {}
  static void m(String o) {}
  void other(Object p, boolean FLAG) { { boolean late = true; } }
  void a(Object o) { if (!(o instanceof String s)) while (p.Flags.ON) { } m(s); }
  void b(Object o) { if (!(o instanceof String s)) while (FLAG) { } m(s); }
  void c(Object o) { if (!(o instanceof String s)) while (late) { } m(s); }
  void d(Object o) { if (!(o instanceof String s)) while (late) { } m(s); boolean late = true; }
  void e(Object o) { final boolean on = true; if (!(o instanceof String s)) while (on) { } m(s); }
  void f(Object o, boolean FLAG) { if (!(o instanceof String s)) while (FLAG) { } m(s); }
  void g(Object o) { boolean late = o == null; if (!(o instanceof String s)) while (late) { } m(s); }
  void h(Object o, boolean FLAG) { new Object() { void t() { if (!(o instanceof String s)) while (FLAG) { } m(s); } }; }
  void i(Object o) { for (boolean go = true; go; go = false) { if (!(o instanceof String s)) while (go) { } m(s); } }
  void j(Object o, Flags p) { if (!(o instanceof String s)) while (p.on) { } m(s); }
}
class Base { static final boolean FLAG = true, late = true; }
class Flags { static final boolean ON = true; boolean on; }",
        &["7 m -> A.m:4?","8 m -> A.m:4?","9 m -> A.m:4?","10 m -> A.m:4?","11 m -> A.m:4?","12 m -> A.m:4","13 m -> A.m:4","14 m -> A.m:4?","15 m -> A.m:4","16 m -> A.m:4"],
    );
}

#[test]
fn an_inherited_method_is_the_one_that_no_nearer_class_overrides() {
    check(
        "package p;
interface I<T> { void m(T x); default void d() {} }
abstract class A implements I<String> {
  public void m(String x) {}
  static class B extends A { public void d() {} void t(I<String> i, A a) { m(\"\"); i.m(\"\"); a.d(); d(); super.d(); } }
}",
        &[
            "5 m -> A.m:4",
            "5 m -> I.m:2",
            "5 d -> I.d:2",
            "5 d -> A.B.d:5",
            "5 d -> I.d:2",
        ],
    );
}

#[test]
fn a_type_has_no_instance_method_to_call() {
    // JLS §15.12.3: a compiler refuses the second call. What it names is still the likeliest meaning.
    check(
        "package p;
class A {
  static void s() {}
  void i() {}
  void t(A it) { A.s(); A.i(); it.s(); it.i(); }
}",
        &[
            "5 s -> A.s:3",
            "5 i -> A.i:4?",
            "5 s -> A.s:3",
            "5 i -> A.i:4",
        ],
    );
}

#[test]
fn a_variable_hides_the_type_of_its_name() {
    // JLS §6.4.2.
    check(
        "package p;
class A {
  static int now() { return 1; }
  void t(B A) { A.now(); }
}
class B { int now() { return 2; } }",
        &["4 now -> B.now:6"],
    );
}

/// The index reads `A.JAVA` as Java too: without its types, each call in it was left open.
#[test]
fn the_extension_counts_in_any_case() {
    let found = bound(&[("p/A.JAVA", "package p;\nclass A { void m() { m(); } }")]);
    assert_eq!(found.len(), 1);
    assert!(found[0].ends_with(":2"), "{found:?}");
    let of = ["p/A.Java", "p/A.java::A::m#1", "p/A.JAVA::A"].map(crate::java_unit::is_source);
    assert_eq!(of, [true; 3]);
    assert!(!crate::java_unit::is_source("p/A.kt::java"));
}
