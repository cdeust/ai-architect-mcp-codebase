//- p/A.java
package p;
import java.util.*;
import java.util.function.*;
class A {
  static void h(Class<?> a, java.io.Serializable b) { }
  static <X> void h(Class<X> a, Class<X> b) { }
  static <X> void l(List<X> a, List<X> b) { }
  static void l(Object a, Object b) { }
  static List<?> ls() { return null; }
  void t(String s, List<Class<?>> cs, Class<?> c) {
    Optional.of(s.getClass()).ifPresent(x -> { h(x, x); });
    h(c, c);
    h(s.getClass(), s.getClass());
    for (var x : cs) h(x, x);
    var v = s.getClass();
    h(v, v);
    Optional.of(ls()).ifPresent(x -> l(x, x));
    Optional.of(c).map(x -> x).ifPresent(x -> h(x, x));
    Optional.of(c).ifPresent((Class<?> x) -> h(x, x));
    Optional.of(c).ifPresent(x -> h(x, c));
    h(c, c);
  }
}
class C<T extends Comparable<T>> {
  void f(T a) { }
  void f(Function<String, Integer>... a) { }
  void g(Comparable<T> a) { }
  void g(Function<String, Integer>... a) { }
  void k(T a) { f(a); }
  void n(T a) { }
  void n(Object a) { }
  T get() { return null; }
}
class U {
  void t(C r, C<String> s, C<?> w, C<? extends Integer> e, D<? super Runnable> b) {
    w.f(z -> 5);
    w.f(z -> { return 5; });
    w.g(z -> 5);
    w.f(Integer::valueOf);
    w.f();
    e.f(z -> 5);
    r.f(z -> 5);
    s.f("");
    w.n("");
    w.n(null);
    w.n(w.get());
    e.n(1);
    s.n("");
    b.n(() -> { });
    b.m(() -> { });
  }
}
class D<T> { void n(T a) { } void n(Runnable... a) { } void m(List<? super T> a) { } void m(Runnable a) { } }
