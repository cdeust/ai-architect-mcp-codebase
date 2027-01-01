//- p/A.java
package p;
import java.io.Serializable;
import java.util.*;
class G<T> {
  class In<U> { U v; T w; T out() { return null; } }
  In<String> next() { return null; }
}
class A {
  static <T> T two(T a, T b) { return null; }
  static <T> List<T> lst() { return null; }
  static void a(Object a, Object... b) { }
  static void a(int a, Object[] b) { }
  static void b(Serializable a, String[] b) { }
  static void b(Object a, String... b) { }
  static <X extends Number> void c(List<? super X> a) { }
  static <X extends Comparable<X>> void c(List<? super X> a, Object... b) { }
  static <X extends Number> byte d(float... a) { return 0; }
  static <X extends Number> G<?> d(Comparable<X> a) { return null; }
  void t(G<String> g, List<String> l, Object o, Long n, String[] s, Integer i, boolean c) {
    a(-1, g.next().out());
    b(g.next().v, g.next().out());
    b("", s);
    a(1, s);
    c(two(l, lst()));
    d(o instanceof Integer q ? q : n);
    d(c ? i : n);
  }
}
