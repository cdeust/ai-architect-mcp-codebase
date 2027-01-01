//- p/A.java
package p;
import java.util.*; import java.util.function.*;
class A {
  static <T> List<T> lst() { return null; }
  static <T> List<T> of(T t) { return null; }
  static <X extends Number> void h(List<? super X> a, List<? super X> b, Integer c) { }
  static void h(Object a, Object b, long... c) { }
  static <X extends Number> void one(List<? super X> a) { }
  static void one(Object... a) { }
  static <X extends Number> void two(List<? super X> a, List<? super X> b) { }
  static void two(Object a, Object... b) { }
  static <X extends Number> void low(List<? super X> a, X b) { }
  static void low(Object a, Object... b) { }
  void t(List<String> s, List<Integer> i, List<Object> o, List<? super Integer> si, Integer n) {
    h(lst(), s, n);
    h(lst(), i, n);
    h(lst(), o, n);
    h(lst(), si, n);
    h(s, lst(), n);
    h(s, s, n);
    one(s); one(i); one(o); one(si); one(lst());
    two(lst(), s); two(s, lst()); two(i, lst()); two(i, o); two(s, o); two(of(""), i); two(of(1), i);
    low(s, 1); low(o, 1); low(lst(), 1); low(si, 1); low(i, 1); low(i, 1.5);
  }
}
