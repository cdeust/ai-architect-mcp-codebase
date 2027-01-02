//- p/A.java
package p;
import java.util.*;
class Plain {
  List<String> v;
  void n(Comparable<String> a) { }
  void n(String a, Object... b) { }
  void k(List<Integer> a) { }
  List<String> all() { return null; }
}
interface Gen<T> { default void g(Comparable<String> a) { } default void g(Object a) { } }
class Raw<T> extends Plain implements Gen<String> {
  T w;
  List<String> own;
  void n(T a, Object... b) { }
  void m(Comparable<String> a) { }
  void m(Object a) { }
}
class Sub extends Raw { }
class Use {
  static void of(String a) { }
  static void of(Object a) { }
  void t(Raw r, Raw<Integer> g, Sub s) {
    r.n(1L);
    r.n("");
    g.n("");
    s.n("");
    r.m(1L);
    g.m(1L);
    r.g(1L);
    g.g(1L);
    for (var x : r.v) of(x);
    for (var x : r.own) of(x);
    for (var x : g.own) of(x);
    of(r.all().get(0));
    of(s.all().get(0));
  }
}
