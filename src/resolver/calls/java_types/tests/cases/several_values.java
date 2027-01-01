//- p/A.java
package p;
import java.io.Serializable;
import java.util.*;
import java.util.function.Supplier;
class G<T> { T val; G() { } G(T t) { } T get() { return null; } }
class Base<T extends Serializable> { int n(T a) { return 0; } }
class Mid extends Base<Integer> { }
class Raw<T> extends Mid {
  int n(T a) { return 0; }
}
class A {
  static <T> T sup(Supplier<T> a) { return null; }
  static <T> T two(T a, T b) { return null; }
  static <T> List<T> one(T a) { return null; }
  static <X extends Comparable<X>> void ofClass(Class<X> a) { }
  static void ofClass(Object a) { }
  static <X extends Object & Comparable<? super X>> void open(G<X> a) { }
  static <X> void open(X a) { }
  static <X extends Number> void below(List<? super X> a) { }
  static void below(Object a) { }
  static <X extends CharSequence> void each(List<X> a) { }
  static void each(Object a) { }
  static void number(int a) { }
  static void number(Serializable a) { }
  static void wide(double a) { }
  static <X> void wide(X a) { }
  static void box(Long a) { }
  static void box(Object a) { }
  static <X extends Serializable> void array(X a) { }
  static void array(Object a) { }
  static <X extends Serializable> void same(Comparable<X> a) { }
  static <X> void same(X a) { }
  static void left(G<Integer> a) { }
  static void left(Object a) { }
  static void twice(Serializable a, Serializable b) { }
  static void twice(Serializable a, Class<String> b) { }
  void t(boolean b, String s, char c, int i, Integer w, List<String> l, int[] z, String[] y) {
    ofClass(b ? String.class : s.getClass());
    ofClass(s.getClass());
    ofClass(String.class);
    open(new G<>());
    open(new G<String>());
    below(l);
    below(new ArrayList<Object>());
    each(b ? one(1) : l);
    each(b ? one("") : l);
    number(b ? b : c);
    number(b ? i : c);
    wide(b ? w : b);
    wide(b ? w : i);
    box(sup(() -> { if (b) return i; return i + 1L; }));
    box(sup(() -> { if (b) return 1L; return i + 1L; }));
    array(b ? z : two(1, 1));
    array(z);
    same(two(1, 1L));
    same(two(1, 1));
    left(one(b ? new G<>() : new G<>(1)).get(0));
    left(one(new G<>(1)).get(0));
    twice(z, sup(() -> { if (b) return s; return z; }));
    new Raw().n(y);
    new Raw<String>().n(s);
  }
}
