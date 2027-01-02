//! JLS §15.12.2: applicable and most specific methods.
use super::check;

#[test]
fn subtyping_wins_over_boxing_and_boxing_over_a_variable_arity() {
    check(
        "package p;
class A {
  void m(long x) {}
  void m(Integer x) {}
  void m(int... x) {}
  void n(Object x) {}
  void n(int... x) {}
  void t(Integer i, short s) {
    m(1); m(i); m(1, 2); m(); m(s);
    n(1); n(1, 2); n('c');
  }
}",
        &[
            "9 m -> A.m:3",
            "9 m -> A.m:4",
            "9 m -> A.m:5",
            "9 m -> A.m:5",
            "9 m -> A.m:3",
            "10 n -> A.n:6",
            "10 n -> A.n:7",
            "10 n -> A.n:6",
        ],
    );
}

#[test]
fn the_most_specific_of_the_applicable_methods_is_chosen() {
    check(
        "package p;
class A {
  void m(Object x) {}
  void m(CharSequence x) {}
  void m(String x) {}
  void m(char[] x) {}
  void t(StringBuilder b, char[] c, Iterable<?> i) {
    m(\"\"); m(b); m(i); m(c);
    m(String.format(\"\", b));
  }
  void v(final String format, final Object... objs) { m(String.format(format, objs)); m(objs); }
}",
        &[
            "8 m -> A.m:5",
            "8 m -> A.m:4",
            "8 m -> A.m:3",
            "8 m -> A.m:6",
            "9 m -> A.m:5",
            "11 m -> A.m:5",
            "11 m -> A.m:3",
        ],
    );
}

#[test]
fn a_type_that_no_source_shows_leaves_a_doubt_only_where_it_decides() {
    check(
        "package p;
import q.B;
class A {
  void m(Object x) {}
  void m(CharSequence x) {}
  void one(B x) {}
  void c(CharSequence s, int a) {}
  void c(String s, int a) {}
  void t(B b, String s) { m(b); one(b.get()); c(s, b.size()); m(b.get()); }
}",
        &[
            "9 m -> A.m:4?",
            "9 one -> A.one:6",
            "9 c -> A.c:8",
            "9 m -> A.m:5?",
        ],
    );
}

#[test]
fn a_raw_type_has_erased_members() {
    check(
        "package p;
class A<T extends Number> {
  A(java.util.List<T> list, T one) {}
  private A(String s) {}
  void m(T x) {}
  void m(String x) {}
  static void t(java.util.List<String> list, A raw, Integer i) {
    new A(list, i); raw.m(i); raw.m(\"\");
  }
}",
        &["8 A -> A.A:3", "8 m -> A.m:5", "8 m -> A.m:6"],
    );
}

#[test]
fn a_lambda_fits_by_its_shape_and_by_what_it_gives() {
    check(
        "package p;
import java.util.function.*;
class A {
  void r(Runnable r) {}
  <T> void r(java.util.concurrent.Callable<T> r) {}
  void f(Function<String, String> f) {}
  void f(BiFunction<String, String, String> f) {}
  void p(ToIntFunction<String> f) {}
  void p(ToLongFunction<String> f) {}
  void t() {
    r(() -> {}); r(() -> 1); r(() -> { throw new RuntimeException(); });
    f(x -> x); f((x, y) -> x); f(String::trim);
    p((String s) -> s.length());
  }
}",
        &[
            "11 r -> A.r:4",
            "11 r -> A.r:5",
            "11 r -> A.r:5",
            "12 f -> A.f:6",
            "12 f -> A.f:7",
            "12 f -> A.f:6",
            "13 p -> A.p:8",
        ],
    );
}

#[test]
fn the_likely_type_of_a_sum_chooses_without_proving() {
    check(
        "package p;
import q.B;
class A {
  void m(CharSequence x) {}
  void m(int x) {}
  void c(CharSequence s, int a, int b) {}
  void c(String s, int a, int b) {}
  void c(String s, Object... o) {}
  void t(B b, String s) { m(b.size() + 1); c(s, 0, b.size()); }
}",
        &["9 m -> A.m:5?", "9 c -> A.c:7?"],
    );
}

/// `javac` 21 with a `lib` whose `E.getId()` gives a `Long`: lines 7, 10 and 14 take three arguments, and 18 takes the
/// variable number, since `L` is no `Number`. Nothing in these sources shows what `L::getId` is, so that only the first
/// two are certain: there, what suits one of the methods suits the other.
#[test]
fn a_reference_that_no_source_shows_leaves_the_overload_that_takes_whatever_the_other_takes() {
    check(
        "package p;
import java.util.function.Function;
class L extends lib.E {}
class A {
  static <T> void same(lib.M<T> m, String s, Function<T, Long> f) {}
  static <T> void same(lib.M<T> m, String s, Function<T, Long> f, String... c) {}
  static void t(lib.M<L> m) { same(m, \"\", L::getId); }
  static <T> void back(lib.M<T> m, Function<T, Long> f, String... c) {}
  static <T> void back(lib.M<T> m, Function<T, Long> f) {}
  static void u(lib.M<L> m) { back(m, L::getId); }
  static <T> void other(lib.M<T> m, Function<T, Long> f) {}
  static <T> void other(lib.M<T> m, Function<T, String> f, String... c) {}
  static void v(lib.M<L> m) {
    other(m, L::getId);
  }
  static <T extends Number> void less(lib.M<? super T> m, Function<T, Long> f) {}
  static <T> void less(lib.M<? super T> m, Function<T, Long> f, String... c) {}
  static void w(lib.M<L> m) { less(m, L::getId); }
}",
        &[
            "7 same -> A.same:5",
            "7 getId -> -?",
            "10 back -> A.back:9",
            "10 getId -> -?",
            "14 other -> A.other:11?",
            "14 getId -> -?",
            "18 less -> A.less:16?",
            "18 getId -> -?",
        ],
    );
}

/// `javac` 21, with arguments whose types no source shows: lines 7, 10 and 14 take the variable number of arguments, since
/// a bound, one type for two arguments, or a bound between two forbids the first method; line 17 takes the first.
#[test]
fn what_suits_one_overload_suits_the_other_only_within_its_bounds() {
    check(
        "package p;
import java.util.function.Function;
class L extends lib.E {}
class B {
  static <T extends Number> void f(lib.M<T> m, Function<T, Long> f) {}
  static <T> void f(lib.M<T> m, Function<T, Long> f, String... c) {}
  static void a(lib.M<L> m) { f(m, L::getId); }
  static <T> void g(lib.M<T> a, lib.M<T> b) {}
  static <A, C> void g(lib.M<A> a, lib.M<C> b, String... c) {}
  static void b() { g(lib.R.m, lib.R.s); }
  static <T, U extends T> void j(lib.M<T> a, lib.M<U> b) {}
  static <T, U> void j(lib.M<T> a, lib.M<U> b, String... c) {}
  static void c() {
    j(lib.R.m, lib.R.s); }
  static <T> void i(T a, T b) {}
  static <A, C> void i(A a, C b, String... c) {}
  static void d() { i(lib.R.m, lib.R.s); }
}",
        &[
            "7 f -> B.f:5?",
            "7 getId -> -?",
            "10 g -> B.g:8?",
            "14 j -> B.j:11?",
            "17 i -> B.i:15",
        ],
    );
}

/// Review of #678: of two declarations of the same method, the function has the more specific result (JLS §8.4.5, §9.9).
#[test]
fn a_function_declared_twice_gives_the_more_specific_result() {
    for (first, second) in [("I", "J"), ("J", "I")] {
        check(
            &format!(
                "package p;
import java.util.function.Consumer;
class A {{
  interface I {{ Object get(); }}
  interface J {{ String get(); }}
  interface F extends {first}, {second} {{ }}
  <T> T make(Consumer<T> it) {{ return null; }}
  void pick(Object o) {{ }}
  void pick(String s) {{ }}
  void t() {{ F f = () -> make(x -> pick(x)); }}
}}"
            ),
            &["10 make -> A.make:7", "10 pick -> A.pick:9"],
        );
    }
}

/// Review of #678: a cast gives no target to a call (JLS §15.12). `javac` 21 takes `m(Object)` on lines 8, 10 and 11, where
/// the parameter of the lambda is `Object` for want of a bound: the resolver leaves it open, and its answer is likely.
#[test]
fn a_cast_types_a_lambda_and_no_call() {
    check(
        "package p;
import java.util.function.Function;
class A {
  <T> T id(Function<T, T> f) { return null; }
  void m(Object o) { }
  void m(String s) { }
  void t(boolean c) {
    Object a = (String) id(x -> { m(x); return x; });
    Object b = (Function<String, String>) (x -> { m(x); return x; });
    Object d = (String) (id(x -> { m(x); return x; }));
    Object e = (String) (c ? id(x -> { m(x); return x; }) : \"\");
    String f = id(x -> { m(x); return x; });
  }
}",
        &[
            "8 id -> A.id:4",
            "8 m -> A.m:6?",
            "9 m -> A.m:6",
            "10 id -> A.id:4",
            "10 m -> A.m:6?",
            "11 id -> A.id:4",
            "11 m -> A.m:6?",
            "12 id -> A.id:4",
            "12 m -> A.m:6",
        ],
    );
}

/// Review of #678: what an instance of an anonymous class has is what this class declares (JLS §15.9.5). `javac` 21 gives
/// these answers; a method of an anonymous class has no node, so a call of one is open.
#[test]
fn an_anonymous_class_has_the_results_that_it_declares() {
    check(
        "package p;
class A {
  static class Base { Object value() { return null; } void plain() { } }
  interface Get<T> { T get(); }
  void pick(Object o) { }
  void pick(String s) { }
  void of(Base b) { }
  void t() {
    pick(new Base() { public String value() { return null; } }.value());
    new Base() { void more() { } }.plain();
    of(new Base() { });
    pick(new Get<String>() { public String get() { return null; } }.get());
    var v = new Base() { String extra() { return null; } };
    pick(v.extra()); v.plain(); pick(v.value());
  }
}",
        &[
            "9 pick -> A.pick:6",
            "9 value -> -?",
            "9 Base -> A.Base:3",
            "10 plain -> A.Base.plain:3",
            "10 Base -> A.Base:3",
            "11 of -> A.of:7",
            "11 Base -> A.Base:3",
            "12 pick -> A.pick:6",
            "12 get -> -?",
            "12 Get -> A.Get:4",
            "13 Base -> A.Base:3",
            "14 pick -> A.pick:6",
            "14 extra -> -?",
            "14 plain -> A.Base.plain:3",
            "14 pick -> A.pick:5",
            "14 value -> A.Base.value:3",
        ],
    );
}

/// Review of #678: a lambda for two interfaces at once has the more specific result of both.
#[test]
fn a_lambda_for_an_intersection_gives_what_both_ask() {
    for both in ["I & J", "J & I"] {
        check(
            &format!(
                "package p;
import java.util.function.Consumer;
class A {{
  interface I {{ Object get(); }}
  interface J {{ String get(); }}
  <T> T make(Consumer<T> it) {{ return null; }}
  void pick(Object o) {{ }}
  void pick(String s) {{ }}
  void t() {{ Object f = ({both}) () -> make(x -> pick(x)); }}
}}"
            ),
            &["9 make -> A.make:6", "9 pick -> A.pick:8"],
        );
    }
}

/// Second review of #679: `javac` 21 takes `pick(String)`, by the result that the class without a name declares.
#[test]
fn an_anonymous_diamond_with_members_proves_no_result() {
    check(
        "package p;
class A {
  static class Base<T> { Base(T x) { } Object value() { return null; } }
  void pick(Object o) { }
  void pick(String s) { }
  void t() {
    var v = new Base<>(\"\") { @Override public String value() { return \"\"; } };
    pick(v.value());
    var w = new Base<>(\"\") { };
    pick(w.value());
  }
}",
        &[
            "7 Base -> A.Base.Base:3",
            "8 pick -> A.pick:4?",
            "8 value -> A.Base.value:3?",
            "9 Base -> A.Base.Base:3",
            "10 pick -> A.pick:4",
            "10 value -> A.Base.value:3",
        ],
    );
}
