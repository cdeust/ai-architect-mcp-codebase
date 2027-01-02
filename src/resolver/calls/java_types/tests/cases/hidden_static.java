//- p/A.java
package p;
import java.util.*;
class P {
  static <X extends Comparable<X>> Object a(List<X> a0) { return null; }
  static Object b(List<String> a0) { return null; }
  <X extends Comparable<X>> Object c(List<X> a0) { return null; }
  static <X> Object d(X a0) { return null; }
  static Object e(String a0, List<?> a1) { return null; }
  static Object f(List a0) { return null; }
}
class Q extends P {
  static Object a(List a0) { return null; }
  static Object b(List a0) { return null; }
  Object c(List a0) { return null; }
  static Object d(Object a0) { return null; }
  static Object e(String a0, List<?> a1) { return null; }
  static Object f(List a0) { return null; }
  void t(List<Integer> i, List<String> s, List r) {
    a(i);
    a(r);
    b(s);
    b(r);
    this.b(s);
    c(i);
    c(r);
    d(i);
    d("");
    e("", r);
    f(r);
    f(i);
  }
}
