//- p/A.java
package p;
import java.io.Serializable;
import java.util.*;
class Wild implements Comparable<Wild> { public int compareTo(Wild o) { return 0; } }
class L<T> { T val; }
class M extends L<String> { }
class N<T> extends L<T> { }
class A {
  static <X> void of(Class<X> a) { }
  static void of(Serializable a) { }
  static <X> void to(Comparable<X> a) { }
  static void to(Object a) { }
  static <X> void in(L<X> a) { }
  static void in(Object a) { }
  static <T> T two(T a, T b) { return null; }
  <T extends Comparable<?>, U extends L<?>, V extends N<?> & Comparable<?>, W extends L<String>, Y extends U> void t(boolean b, String s, T q, U u, V v, W w, Y y, L<?> l, N<? extends Number> n) {
    of(b ? s.getClass() : s.getClass());
    of(s.getClass());
    in(b ? l : l);
    in(l);
    in(n);
    in(u);
    in(v);
    in(w);
    in(y);
    to(q);
    to(v);
    var x = List.of(1, 2L).get(0);
    to(x);
    to(two(1, 2L));
    var z = b ? 1 : "";
    to(z);
    var k = (Comparable<?>) q;
    to(k);
    in(b ? n : l);
    var g = b ? n : l;
    in(g);
  }
}
