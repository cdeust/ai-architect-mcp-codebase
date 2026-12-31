//! Members that no source writes: generated ones, those of several modules, those of a library.
use super::{bound, check};

#[test]
fn a_member_that_lombok_writes_is_never_bound_to_another_one() {
    check(
        "package p;
import lombok.*;
@Data @Builder @AllArgsConstructor
class A {
  private String name;
  private boolean ready;
  void m(Object o) {}
  void m(String o) {}
  static void t(A a) { a.setName(\"\"); a.m(a.getName()); a.isReady(); A.builder().name(\"\").build().m(1); new A(\"\", true); }
}",
        &[
            "9 setName -> generated",
            "9 m -> A.m:8",
            "9 getName -> generated",
            "9 isReady -> generated",
            "9 m -> A.m:7",
            "9 build -> generated",
            "9 name -> generated",
            "9 builder -> generated",
            "9 A -> A:3",
        ],
    );
}

#[test]
fn of_two_copies_of_a_class_the_caller_means_the_one_of_its_module() {
    let library = "package p;\npublic class L { public static void f() {} }";
    let found = bound(&[
        ("a/src/main/java/p/L.java", library),
        ("b/src/main/java/p/L.java", library),
        (
            "a/src/main/java/q/A.java",
            "package q;\nclass A { void t() { p.L.f(); } }",
        ),
        (
            "c/src/main/java/q/C.java",
            "package q;\nclass C { void t() { p.L.f(); } }",
        ),
    ]);
    assert_eq!(found, ["2 f -> L.f:2", "2 f -> L.f:2?"]);
}

#[test]
fn a_type_of_the_java_api_or_of_another_owner_is_proved_outside() {
    let found = bound(&[(
        "p/A.java",
        "package com.acme.p;
class A {
  void t(org.other.B b, com.acme.gen.C c, String s) { s.trim(); b.x(); c.x(); new Exception(b.y()); }
}",
    )]);
    let expected = [
        "3 trim -> -",
        "3 x -> -",
        "3 x -> -?",
        "3 Exception -> -",
        "3 y -> -",
    ];
    assert_eq!(found, expected);
}

#[test]
fn a_likely_choice_follows_what_the_program_writes_around_a_library_call() {
    check(
        "package com.acme.p;
import org.lib.*;
class A extends Base {
  static class User { void valid() {} A a() { return null; } }
  interface Repo extends org.lib.Crud<User, Long> {}
  static <T> Up<T> up(org.lib.Crud<T, Long> repo) { return null; }
  static class Up<T> { void with(java.util.function.Consumer<T> it) {} }
  void t(Repo repo, Box<User> box) {
    up(repo).with(it -> it.valid());
    box.get().valid();
    box.map(User::a).orElse(null).t(null, null);
    com.acme.p.A.up(repo);
  }
}",
        &[
            "9 with -> A.Up.with:7?",
            "9 up -> A.up:6?",
            "9 valid -> A.User.valid:4?",
            "10 valid -> A.User.valid:4?",
            "10 get -> -?",
            "11 t -> A.t:8?",
            "11 orElse -> ?",
            "11 map -> -?",
            "11 a -> A.User.a:4",
            "12 up -> A.up:6?",
        ],
    );
}

#[test]
fn a_likely_choice_never_prefers_what_a_library_cannot_give() {
    check(
        "package com.acme.p;
import org.lib.*;
class A {
  A(java.util.List<String> all) {}
  A(A other) {}
  void m(Status s, Throwable t) {}
  void m(Throwable t, Problem p) {}
  void f(String s, int from, int to) {}
  void f(String s, Object... all) {}
  void g(A a, String s) {}
  <D> void g(D d, Integer... all) {}
  void t(LostException e, Page page) {
    new A(Lists.of());
    m(Status.BAD, e);
    f(\"\", 0, Lists.size());
    g(page, null);
  }
}",
        &[
            "13 A -> A.A:4?",
            "13 of -> -?",
            "14 m -> A.m:6?",
            "15 f -> A.f:8?",
            "15 size -> -?",
            "16 g -> A.g:11?",
        ],
    );
}

#[test]
fn a_supertype_without_source_may_take_a_value_of_its_library() {
    check(
        "package com.acme.p;
interface A extends org.lib.Service {
  <D> void list(D d, String... all);
  <C extends A> C both(C c);
  default void t(org.lib.Query q, A a) { list(q); list(a); both(a).t(q, a); }
}",
        &[
            "5 list -> -?",
            "5 list -> A.list:3?",
            "5 t -> A.t:5?",
            "5 both -> A.both:4?",
        ],
    );
}
