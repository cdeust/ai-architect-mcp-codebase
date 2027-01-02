//! Members that no source writes: generated ones, those of several modules, those of a library.
use super::{bound, check, resolved};
use crate::graph_store::java_units::Doubt;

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

#[test]
fn a_name_of_a_library_method_suggests_the_type_that_it_gives() {
    check(
        "package com.acme.p;
import org.lib.*;
class A {
  void m(Lang l) {}
  void m(ContentType c) {}
  void n(ObjectError e) {}
  void n(FieldError e) {}
  void t(Message m) {}
  void t(Node n) {}
  void c(Problem p, Request r, Headers h) {}
  void c(StatusType s, Throwable t, Request r) {}
  void c(Throwable t, Problem p, Request r) {}
  void go(Lang lang, Node node, Errors errors, BadException e, Request r) {
    m(lang.getContentType());
    errors.getFieldErrors().stream().map(this::n);
    t(node.path(1));
    c(Status.BAD, e, r);
  }
}",
        &[
            "14 m -> A.m:5?",
            "14 getContentType -> -?",
            "15 map -> ?",
            "15 stream -> ?",
            "15 getFieldErrors -> -?",
            "15 n -> A.n:7?",
            "16 t -> A.t:9?",
            "16 path -> -?",
            "17 c -> A.c:11?",
        ],
    );
}

#[test]
fn a_lambda_on_an_unread_call_gives_a_value_more_often_than_none() {
    check(
        "package com.acme.p;
class A {
  static <T> T ignore(java.util.function.Supplier<T> it) { return null; }
  static void ignore(Runnable it) {}
  void none() {}
  void t(org.lib.Mapper mapper) {
    ignore(() -> mapper.update(this));
    ignore(() -> none());
  }
}",
        &[
            "7 ignore -> A.ignore:3?",
            "8 ignore -> A.ignore:4",
            "8 none -> A.none:5",
        ],
    );
}

#[test]
fn an_overload_of_an_unread_supertype_is_likelier_than_a_call_of_itself() {
    check(
        "package com.acme.p;
interface A extends org.lib.Service {
  default <D> D one(D it, String... names) { return one(other(it)); }
  String other(Object it);
}",
        &["3 one -> -?", "3 other -> A.other:4?"],
    );
}

#[test]
fn a_method_with_a_caller_that_no_site_shows_is_doubted() {
    let sources = [
        (
            "p/A.java",
            "package com.acme.p;
import org.lib.*;
@Mapper(uses = Dates.class)
interface A {
  B map(Row row);
  default int age(Row row) { return 1; }
}
class Dates { String day(Long at) { return null; } private void own() {} @Override public String toString() { return null; } }",
        ),
        (
            "p/B.java",
            "package com.acme.p;
import lombok.Data;
class B {
  B() {}
  B(int x) { this(); }
  public int hashCode() { return 1; }
  void quiet() {}
}
@Data class C extends B { @Nullable Integer id; }
class D implements Iterable<B>, AutoCloseable {
  public java.util.Iterator<B> iterator() { return null; }
  public void close() {}
  void size() {}
  void t() { for (B b : new D()) {} try (D d = new D()) {} }
}
class E {
  void over(String s) {}
  void over(Integer s) {}
  void other(Integer s) {}
  @org.lib.Scheduled void tick() { over(org.lib.X.y()); }
}",
        ),
    ];
    let expected = [
        ("A::age", Doubt::Annotated),
        ("A::map", Doubt::Annotated),
        ("B::B", Doubt::Inserted),
        // What `map` gives, and code that no source shows makes.
        ("B::B", Doubt::Annotated),
        ("B::hashCode", Doubt::Annotated),
        ("D::close", Doubt::Inserted),
        ("D::iterator", Doubt::Inserted),
        ("Dates::day", Doubt::Annotated),
        ("Dates::toString", Doubt::Annotated),
        ("E::over", Doubt::Guessed(1)),
        ("E::over", Doubt::Guessed(1)),
        ("E::tick", Doubt::Annotated),
    ];
    assert_eq!(doubts(&sources), named(&expected));
}

/// Review of #678: an annotation that names a class as the code around it may left no doubt.
#[test]
fn a_class_named_by_an_annotation_is_found_from_where_it_stands() {
    let of = |name: &str| {
        let text = format!(
            "package p;
class Outer {{
  @org.lib.Mapper(uses = {name}.class) interface Maps {{ }}
  static class Helpers {{ String day(Long at) {{ return null; }} }}
}}"
        );
        doubts(&[("p/Outer.java", &text)])
    };
    let expected = named(&[("Outer::Helpers::day", Doubt::Annotated)]);
    assert_eq!(of("Outer.Helpers"), expected);
    assert_eq!(of("Helpers"), expected);
}

/// Review of #678: what a record does not write calls the method of its components (JLS §8.10.3).
#[test]
fn a_record_compares_and_prints_its_components() {
    let of = |record: &str| {
        let text = format!(
            "package p;
class A {{
  public boolean equals(Object o) {{ return true; }}
  public boolean equals(A a, A b) {{ return true; }}
  public int hashCode() {{ return 1; }}
  public String toString() {{ return null; }}
  void other() {{ }}
}}
{record}"
        );
        let all = doubts(&[("p/A.java", &text)]);
        all.into_iter()
            .filter(|it| it.0.starts_with("A::"))
            .collect::<Vec<_>>()
    };
    let equals = ("A::equals", Doubt::Inserted);
    let hash = ("A::hashCode", Doubt::Inserted);
    let print = ("A::toString", Doubt::Inserted);
    // `equals(A, A)` is another method of the same name: nothing calls it.
    assert_eq!(of("record R(A value) { }"), named(&[equals, hash, print]));
    let written = "record R(A value) { public String toString() { return null; } }";
    assert_eq!(of(written), named(&[equals, hash]));
    // Review of #679: only `equals(Object)` takes the place of the one that the record has.
    let with = |of_what: &str| {
        format!("record R(A value) {{ public boolean equals({of_what} o) {{ return true; }} }}")
    };
    assert_eq!(of(&with("R")), named(&[equals, hash, print]));
    assert_eq!(of(&with("String")), named(&[equals, hash, print]));
    assert_eq!(of(&with("Object")), named(&[hash, print]));
    assert_eq!(of("record R(int value) { static A a; }"), []);
    assert_eq!(of("class R { A value; }"), []);
    let of_lombok = of("@lombok.ToString class R { A value; }");
    assert_eq!(of_lombok, named(&[("A::toString", Doubt::Annotated)]));
}

/// Review of #678: a pattern of a record asks its accessors (JLS §14.30.2).
#[test]
fn a_pattern_of_a_record_calls_its_accessors() {
    let text = "package p;
record R(int x, S s) { public int x() { return x; } public S s() { return s; } void other() { } }
record S(int y) { public int y() { return y; } }
class A {
  boolean t(Object o) { return o instanceof R(int a, S(var b)); }
}";
    let expected = [
        ("R::s", Doubt::Inserted),
        ("R::x", Doubt::Inserted),
        ("S::y", Doubt::Inserted),
    ];
    assert_eq!(doubts(&[("p/A.java", text)]), named(&expected));
}

/// Review of #678: `+` calls the `toString` of what it joins to a string (JLS §5.1.11).
#[test]
fn a_string_joined_to_an_object_calls_its_to_string() {
    let of = |code: &str| {
        let text = format!(
            "package p;
class A {{ public String toString() {{ return null; }} }}
class B extends A {{ }}
class C {{ void t(A a, B b, String s, int i, Object o) {{ {code} }} }}"
        );
        doubts(&[("p/A.java", &text)])
    };
    let expected = named(&[("A::toString", Doubt::Inserted)]);
    for code in [
        "s = \"x\" + a;",
        "s = b + s;",
        "s += a;",
        "s = s + 1 + a + 2;",
    ] {
        assert_eq!(of(code), expected, "{code}");
    }
    for code in [
        "s = s + i;",
        "s += s;",
        "s = s + null;",
        "s = s + o;",
        "i = i + 1;",
    ] {
        assert_eq!(of(code), [], "{code}");
    }
}

#[test]
fn a_java_file_with_an_error_leaves_a_doubt_on_what_it_names_alone() {
    let sources = [
        (
            "p/A.java",
            "package p; class A { void f() {} void g() {} void next() {} A() {} }",
        ),
        ("p/B.java", "package p; class B { void t(A a) { a.f( ; } }"),
        (
            "p/C.java",
            "package p; class C { @org.apiguardian.api.API void u() {} void v() {} }",
        ),
    ];
    let expected = [
        ("A::A", Doubt::Mentioned),
        ("A::f", Doubt::Mentioned),
        ("A::next", Doubt::Mentioned),
        ("B::t", Doubt::Mentioned),
    ];
    assert_eq!(doubts(&sources), named(&expected));
}

fn named(expected: &[(&str, Doubt)]) -> Vec<(String, Doubt)> {
    let owned = |it: &(&str, Doubt)| (it.0.to_owned(), it.1);
    expected.iter().map(owned).collect()
}

/// The doubts on the methods of these files, by name.
pub(super) fn doubts(sources: &[(&str, &str)]) -> Vec<(String, Doubt)> {
    let mut found = Vec::new();
    for (id, doubt) in resolved(sources).0.doubts {
        let name = id.split_once(".java::").map_or("", |it| it.1);
        found.push((name.split('#').next().unwrap_or(name).to_owned(), doubt));
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

#[test]
fn a_call_of_itself_under_a_condition_is_a_recursion() {
    check(
        "package com.acme.p;
class A extends org.lib.Base {
  void walk(org.lib.Node it) {
    for (org.lib.Node child : it.children()) walk(child);
  }
  int left(org.lib.Node it) { return it == null ? 0 : left(it.next()); }
}",
        &["4 walk -> A.walk:3?", "6 left -> A.left:6?"],
    );
}

#[test]
fn an_exact_reference_means_its_method_whatever_function_takes_it() {
    check(
        "package com.acme.p;
class A {
  java.util.Map<String, A> all() { return null; }
  static class Props {}
  void t(org.lib.Env env) {
    org.lib.Lazy.of(this::all);
    env.bind(\"x\", Props.class).orElseGet(Props::new);
  }
}",
        &[
            "6 all -> A.all:3",
            "7 orElseGet -> ?",
            "7 Props -> A.Props:4",
        ],
    );
}

#[test]
fn the_last_word_of_a_library_name_chooses_between_overloads() {
    check(
        "package com.acme.p;
import org.lib.*;
class A {
  A(MethodPart... all) {}
  A(ServicePart... all) {}
  static A raw(java.math.BigInteger it) { return null; }
  static A raw(String it) { return null; }
  void c(StatusType s, Throwable t) {}
  void c(Throwable t, Problem p) {}
  void t(ThrowableProblem p, Json json, Service service) {
    c(p, p);
    raw(json.getAsString());
    new A(service.define().getServicePart());
  }
}",
        &[
            "11 c -> A.c:9?",
            "12 raw -> A.raw:7?",
            "12 getAsString -> -?",
            "13 A -> A.A:5?",
            "13 getServicePart -> ?",
            "13 define -> -?",
        ],
    );
}

#[test]
fn a_repository_of_an_unread_library_says_what_its_builder_hands_over() {
    check(
        "package com.acme.p;
class A {
  interface Users extends com.acme.lib.Repository<User> {}
  interface Mapper { void copy(String from, User to); }
  static class User extends com.acme.lib.Entity { void valid() {} }
  Users users; Mapper mapper;
  void t(String it, String id) {
    com.acme.lib.Operations.doUpdate(users).loadById(id).update(e -> {
      mapper.copy(it, e);
      e.valid();
    });
  }
}",
        &[
            "8 update -> ?",
            "8 loadById -> ?",
            "8 doUpdate -> -?",
            "9 copy -> A.Mapper.copy:4",
            "10 valid -> A.User.valid:5?",
        ],
    );
}

/// Lombok then writes `A.size()`, which hides that of the supertype: no answer may be sure of the other one.
#[test]
fn an_accessor_that_a_configuration_renames_hides_an_inherited_method() {
    let sources = |config| {
        [
            ("p/lombok.config", config),
            (
                "p/q/A.java",
                "package p.q;
import lombok.*;
@Getter class A extends Base implements Sized { int size; int width; int own() { return 1; } }
class Sub extends A {}
class Base { int size() { return 1; } }
interface Sized { default int width() { return 1; } }
class C { void t(A a, Sub b, Base c) { a.size(); a.width(); b.size(); a.own(); c.size(); } }",
            ),
        ]
    };
    let doubted = [
        "7 size -> A.Base.size:5?",
        "7 width -> A.Sized.width:6?",
        "7 size -> A.Base.size:5?",
        "7 own -> A.A.own:3",
        "7 size -> A.Base.size:5",
    ];
    let named = |it: &str| {
        it.replace("A.Base", "Base")
            .replace("A.Sized", "Sized")
            .replace("A.A.", "A.")
    };
    let doubted = doubted.map(named).to_vec();
    assert_eq!(bound(&sources("LOMBOK.accessors.Fluent = true")), doubted);
    let sure: Vec<String> = doubted.iter().map(|it| it.replace('?', "")).collect();
    assert_eq!(
        bound(&sources("lombok.addLombokGeneratedAnnotation = true")),
        sure
    );
}

#[test]
fn a_class_inherits_the_doubt_of_an_unread_part() {
    let found = bound(&[(
        "p/A.java",
        "package p;
import lombok.experimental.*;
class Base { int size() { return 1; } }
class Middle extends Base { @Delegate Other other; }
class A extends Middle {}
class Other { int size() { return 2; } }
class C { void t(A a) { a.size(); } }",
    )]);
    assert_eq!(found, ["7 size -> Base.size:3?"]);
}

/// The class of the library may have a `width()`, and a class wins over an interface (JLS §8.4.8).
#[test]
fn an_unread_superclass_may_have_the_method_of_an_interface() {
    let found = bound(&[(
        "p/A.java",
        "package p;
import org.lib.*;
interface Sized { default int width() { return 1; } default int depth() { return 1; } }
class A extends Lib implements Sized { public int depth() { return 2; } }
class B extends A {}
class C implements LibFace, Sized {}
class D { void t(A a, B b, C c, Sized d) { a.width(); a.depth(); b.width(); b.depth(); c.width(); d.width(); f(B::width); }
  void f(java.util.function.Function<B, Integer> it) {} }",
    )]);
    let expected = [
        "7 width -> Sized.width:3?",
        "7 depth -> A.depth:4",
        "7 width -> Sized.width:3?",
        "7 depth -> A.depth:4",
        "7 width -> Sized.width:3",
        "7 width -> Sized.width:3",
        "7 f -> D.f:8",
        "7 width -> Sized.width:3?",
    ];
    assert_eq!(found, expected);
}

/// JLS §15.13.1: a reference to a name with one method is exact, whatever function takes it. An interface that nothing
/// shows may hold another one, so that the answer is likely.
#[test]
fn an_exact_reference_needs_no_function_type() {
    let source = "package com.acme.p;
import com.acme.absent.Api;
import com.acme.absent.Once;
import java.util.function.Supplier;
class A implements Api {
  Supplier<Api> one = Once.of(this::make);
  Api make() { return null; }
}";
    let all = bound(&[("p/A.java", source)]);
    assert_eq!(all, ["6 of -> -?", "6 make -> A.make:7?"]);
}

/// Each of these stayed open, or was bound to a wrong method, in sources of the Apache foundation whose published classes
/// say what `javac` chose.
#[test]
fn a_type_without_source_does_not_hide_what_the_rest_of_the_call_says() {
    check(
        "package com.acme.p;
import org.lib.*;
import java.util.concurrent.CompletableFuture;
class A extends Service {
  <V, T> void add(A on, V it, Task<T> task) {}
  public boolean isOpen() { return this.parent().isOpen(); }
  public String toString() { return Texts.of(this).toString(); }
  CompletableFuture<Row> row() { return null; }
  void t(Query q, Task<Page> task, CompletableFuture<Row> rows) {
    add(this, q, task);
    rows.thenCompose(r -> { if (r == null) return CompletableFuture.completedFuture(null); return row(); }).thenApply(r -> r.size());
  }
}
class Row { int size() { return 1; } }
abstract class Base { int x; }
class Sub extends Base { Sub() { super(); } }",
        &[
            "6 isOpen -> ?",
            "6 parent -> -?",
            "7 toString -> ?",
            "7 of -> ?",
            "10 add -> A.add:5?",
            "11 row -> A.row:8",
            "11 size -> Row.size:14",
            "16 Base -> Base:15",
        ],
    );
}

/// `KeySetView` and the dates inherit from classes that no program can name: what these declare is written in the
/// variables of the type that inherits it. `javac` 21 binds the calls so.
#[test]
fn a_type_of_the_api_says_what_it_inherits_in_its_own_variables() {
    check(
        "package p;
import java.time.chrono.JapaneseDate;
import java.util.concurrent.ConcurrentHashMap;
class K { boolean ok() { return true; } }
class A {
  static void m(JapaneseDate d) {}
  static void m(Object o) {}
  static void t(ConcurrentHashMap<K, String> c, JapaneseDate d) {
    c.keySet().removeIf(k -> k.ok());
    c.keySet().forEach(k -> k.ok());
    m(d.plus(null));
  }
}",
        &["9 ok -> K.ok:4", "10 ok -> K.ok:4", "11 m -> A.m:6"],
    );
}

/// Review of #677: `ext.Box<Integer>` is not `ext.Box<String>`, though no source shows `Box`. `javac` 21 chooses the second
/// method in both calls, with a `Box` of one parameter on the class path.
#[test]
fn an_unread_type_keeps_its_arguments_inside_another() {
    let found = bound(&[(
        "p/A.java",
        "package p;
import java.util.*;
import ext.Box;
class A {
  void on(List<Box<String>> it) {}
  void on(Collection<Box<Integer>> it) {}
  void t(List<Box<Integer>> a, Collection<Box<Integer>> b) { on(a); on(b); } }",
    )]);
    assert_eq!(found, ["7 on -> A.on:6", "7 on -> A.on:6"]);
}
