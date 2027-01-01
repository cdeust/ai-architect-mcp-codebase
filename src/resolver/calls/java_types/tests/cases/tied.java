//- p/Open.java
package p;
import java.util.*;
import java.util.function.*;
class Open {
  static class B<T> {
    void m(List<T> a) { }
    void m(Object a, T... b) { }
    void arr(T[] a) { }
    void arr(Object a) { }
    void up(List<? extends T> a) { }
    void up(Object a) { }
    void down(Comparator<? super T> a) { }
    void down(Object a) { }
    void one(List<String> a) { }
    void one(Object a) { }
    void fun(Function<T, String> a) { }
    void fun(Object a) { }
  }
  static class D<T extends Number> { }
  static <T extends Number> List<T> nums() { return null; }
  static <T> Map<T, T> same() { return null; }
  static <T> Map<T, List<T>> deep() { return null; }
  static <K, V> Map<K, V> both() { return null; }
  static void n(List<String> a) { }
  static void n(Object a) { }
  static void i(List<Integer> a) { }
  static void i(Object a) { }
  static void k(Map<String, Integer> a) { }
  static void k(Object a) { }
  static void d(D<?> a) { }
  static void d(Object a) { }
  static void e(Map<String, List<Integer>> a) { }
  static void e(Object a) { }
  static void f(Function<String, Integer> a) { }
  static void f(Object a) { }
  void t(B<?> q, B<? extends Number> x, B<String> s, B<? super Integer> w, List<String> l, List<Integer> li, String[] a, Comparator<Object> c, Comparator<Integer> ci) {
    q.m(l);
    s.m(l);
    q.m(null);
    q.arr(a);
    s.arr(a);
    x.up(li);
    s.up(l);
    x.down(c);
    w.down(ci);
    q.one(l);
    n(nums());
    i(nums());
    k(same());
    k(both());
    e(deep());
    f(Function.identity());
    n(new ArrayList<>());
    d(new D<>());
  }
}
