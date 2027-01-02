//- p/A.java
package p;
import java.util.*;
class Num<T extends Number> {
  T val;
  T get() { return null; }
  List<T> all() { return null; }
  void set(T x) { }
  void set(Object x) { }
}
class Sub<T extends Integer> extends Num<T> { }
class Self<T extends Comparable<T>> { T get() { return null; } }
class A {
  static void pick(Number x) { }
  static void pick(Object x) { }
  static void pick(Comparable<?> x) { }
  void t(Num<? super Integer> a, Sub<? super Integer> b, Self<? super String> c, List<? super Integer> d) {
    pick(a.get());
    pick(a.val);
    pick(a.all().get(0));
    a.set(1);
    a.set("");
    pick(c.get());
    pick(d.get(0));
    var e = a.get();
    pick(e);
  }
}
