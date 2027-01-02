//- p/A.java
package p;
import java.util.List;
class A<T> {
  static void pick(String s) { }
  static void pick(Object s) { }
  static void sub(A<?> s) { }
  static void sub(Object s) { }
  void one(String s, Object o) { pick(s.getClass().cast(o)); }
  void two(List<String> s, Object o) { pick(s.getClass().cast(o)); }
  void three(Object o) { sub(getClass().cast(o)); sub(this.getClass().cast(o)); }
  <E extends A<String>> void four(E e, Object o) { sub(e.getClass().cast(o)); }
}
