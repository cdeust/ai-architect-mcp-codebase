//- p/A.java
package p;
import java.util.*;
class A {
  static <T> String pick(List<T> a, List<T> b) { return ""; }
  static String pick(Object a, Object b) { return ""; }
  static <T> void low(List<T> a, T b) {}
  static void low(Object a, Object b) {}
  static <T> void back(T a, List<T> b) {}
  static void back(Object a, Object b) {}
  static <T> void up(List<T> a, List<? extends T> b) {}
  static void up(Object a, Object b) {}
  static <T> void down(List<T> a, List<? super T> b) {}
  static void down(Object a, Object b) {}
  static <K, V> void two(Map<K, V> a, Map<V, K> b) {}
  static void two(Object a, Object b) {}
  static <T> void arr(T[] a, List<T> b) {}
  static void arr(Object a, Object b) {}
  static <T> T both(T a, T b) { return a; }
  static <T extends Comparable<T>> void cmp(List<T> a, List<T> b) {}
  static void cmp(Object a, Object b) {}
  void run(List<String> s, List<Integer> i, List<Number> n, List<Object> o, List<?> w, List raw, Map<String, Integer> m, Map<Integer, String> r) {
    pick(s, i);
    pick(s, s);
    pick(i, s);
    pick(s, new ArrayList<>());
    pick(new ArrayList<>(), s);
    pick(s, raw);
    pick(w, w);
    pick(s, null);
    pick(s, List.of("x"));
    pick(s, List.of(1));
    low(s, "x");
    low(s, 1);
    low(n, 1);
    low(o, "x");
    low(i, 1);
    back("x", s);
    back(1, s);
    back(1, n);
    up(n, i);
    up(s, i);
    up(o, s);
    down(i, n);
    down(s, n);
    down(s, o);
    two(m, r);
    two(m, m);
    arr(new String[0], s);
    arr(new Integer[0], s);
    arr(new Integer[0], n);
    arr(new String[0], o);
    cmp(s, s);
    cmp(s, i);
    pick(both(s, i), s);
  }
  static <T extends Comparable<T>> void max(T a, T b) {}
  static void max(Object a, Object b) {}
  static <T extends Comparable<? super T>> void top(T a, T b) {}
  static void top(Object a, Object b) {}
  static <T> void deep(List<List<T>> a) {}
  static void deep(Object a) {}
  static <T> void wild(List<? extends List<T>> a) {}
  static void wild(Object a) {}
  static <T extends Number> void num(List<T> a) {}
  static void num(Object a) {}
  static <T, U extends T> void sub(List<T> a, List<U> b) {}
  static void sub(Object a, Object b) {}
  static <T> void arrays(T[] a, T[] b, List<T> c) {}
  static void arrays(Object a, Object b, Object c) {}
  static class One implements Comparable<One> { public int compareTo(One o) { return 0; } }
  static class Two extends One {}
  void more(List<List<?>> a, List<List<String>> b, List<?> w, List<? extends Number> x, List<String> s, List<Number> n, List<Integer> i, One one, Two two, Object o, String[] z, List<? super Integer> low) {
    max(1, 2);
    max(1, 2.0);
    max("", "");
    max(two, two);
    max(one, two);
    top(1, 2);
    top(1, 2.0);
    top(two, one);
    deep(a);
    deep(b);
    wild(a);
    wild(b);
    num(x);
    num(w);
    num(s);
    sub(n, i);
    sub(i, n);
    sub(n, x);
    sub(w, w);
    arrays(z, z, s);
    arrays(z, z, n);
    low(w, null);
    low(w, "x");
    low(x, 1);
    low(low, 1);
    low(low, "x");
    low(x, x.get(0));
    up(x, x);
    down(x, n);
    String t = both("", "");
    Object c = (Integer) both(1, 2);
    pick(both(s, s), s);
    pick(Arrays.asList(1, 2), n);
    pick(Arrays.asList(1, 2), s);
    pick(List.of(1), i);
  }
}
