//- p/A.java
package p;
import java.util.*;
import java.util.concurrent.Callable;
import java.util.function.*;
class B<T> { B() { } }
class C extends B<String> { }
class G<T> { }
interface Def<T> { default int m(List<? extends Number> a) { return 0; } }
class Sub implements Def<String> {
  static <X extends Comparable<X>> int m(List a) { return 0; }
  void t(List<Integer> l, List<String> s, List r) { m(l); m(s); m(r); }
}
class A {
  static <T, R> R app(T a, Function<T, R> b) { return null; }
  static void e(G a, G<Integer> b) { }
  static void e(Object a, Object b) { }
  static <X extends Comparable<X>> void f(Map<?, ?> a, X b) { }
  static <X extends Object & Comparable<? super X>> void f(Map<X, Integer> a, String b) { }
  static <T> T sup(Supplier<T> a) { return null; }
  static <T> List<T> lst() { return null; }
  static <T> T first(List<? extends T> t) { return null; }
  static <X extends Object & Comparable<? super X>> void a(List<X> a) { }
  static void a(List<String> a, String... b) { }
  static <X extends Object & Comparable<? super X>> void b(Callable<X> a, List b) { }
  static <X extends Object & Comparable<? super X>> void b(Supplier<String> a, List<X> b) { }
  static <X extends Object & Comparable<? super X>> void b2(List<X> b) { }
  static void b2(Object b) { }
  static void c(BiFunction<String, Integer, String> a, String... b) { }
  static void c(Object a) { }
  static void d(B<Integer> a) { }
  static void d(Object a) { }
  static <X extends CharSequence & Comparable<X>> void k(List<? super X> a) { }
  static void k(List<? extends Number> a, int... b) { }
  static void n(B<String> a) { }
  static void n(Object a) { }
  static <X extends Comparable<X>> void r(IntSupplier a, Supplier<X> b) { }
  static void r(Supplier<String> a, Consumer<String> b) { }
  static <X extends Comparable<X>> void r(Callable<X> a, Object b) { }
  static <T> T make() { return null; }
  static class H { H() { } H(Object a) { } }
  void v(boolean b, int i, B<String> g, List<Integer> l, String s) {
    k(l);
    var q = b ? new B<>() : g;
    n(q);
    n(b ? new B<>() : g);
    r(A::make, switch (i) { case 0 -> H::new; default -> s::concat; });
  }
  void u() {
    app(new G<>(), y -> { e(y, y); return y; });
    app(new G<Integer>(), y -> { e(y, y); return y; });
    f(Map.of(), null);
  }
  void t(boolean b, int i, Object o, List<String> l, List<?> w) {
    a(lst());
    a(new ArrayList<>());
    a(sup(() -> lst()));
    a(sup(() -> new ArrayList<>()));
    a(sup(() -> { if (b) return lst(); return new ArrayList<>(); }));
    a(b ? lst() : new ArrayList<>());
    b(() -> first(l), w);
    b2(w);
    if (o instanceof List<?> q) { b(() -> first(l), q); b2(q); }
    c(switch (i) { case 0 -> (y, u) -> y; default -> (y, u) -> ""; });
    c(b ? (y, u) -> y : (y, u) -> "");
    c(b ? String::repeat : null);
    d(b ? new B<>() : new C());
    d(b ? new C() : new B<>());
    d(b ? new B<>() : new B<>());
    d(sup(() -> { if (b) return new B<>(); return new C(); }));
  }
}
