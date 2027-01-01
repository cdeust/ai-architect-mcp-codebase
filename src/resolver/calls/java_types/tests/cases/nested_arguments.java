//- p/A.java
package p;
import java.util.*;
class Box<T> { }
class A {
  static void a(List<Box<String>> x) { }
  static void a(Collection<Box<Integer>> x) { }
  static void b(List<List<String>> x) { }
  static void b(Collection<List> x) { }
  static void c(List<List> x) { }
  static void c(Collection<List<String>> x) { }
  static void d(List<List<?>> x) { }
  static void d(Collection<List<String>> x) { }
  static void e(List<Box<String>[]> x) { }
  static void e(Collection<Box<Integer>[]> x) { }
  static void f(List<? extends Box<String>> x) { }
  static void f(Collection<? extends Box<Integer>> x) { }
  static void g(List<? extends List<String>> x) { }
  static void g(Collection<? extends List> x) { }
  static void h(Map.Entry<String, Box<String>> x) { }
  static void h(Object x) { }
  static void k(List<? extends List<?>> x) { }
  static void k(Collection<List> x) { }
  static void l(List<String>[] x) { }
  static void l(Object x) { }
  static void m(List<? super List<String>> x) { }
  static void m(Object x) { }
  static <T extends List<String>> void n(List<T> x) { }
  static <T> void n(Collection<T> x) { }
  void u(List<List> y, List[] z) {
    k(y);
    l(z);
    m(y);
    n(y);
    pick(o(y).get(0));
    pick(o(List.of(new ArrayList<String>())).get(0));
    pick(q(y).get(0));
  }
  static <T extends List<String>> List<String> o(List<T> x) { return null; }
  static <T extends List<String>> T q(List<T> x) { return null; }
  static void pick(String x) { }
  static void pick(Object x) { }
  void t(List<Box<Integer>> x, List<List> y, List<List<String>> z, List<Box<Integer>[]> w, Map.Entry<String, Box> v) {
    a(x);
    b(y);
    b(z == null ? null : z);
    c(y);
    c(z);
    d(z);
    e(w);
    f(x);
    g(y);
    g(z);
    h(v);
  }
}
