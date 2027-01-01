//- p/A.java
package p;
import java.util.function.*;
class A {
  static <T extends Number> void m(T x) { }
  static void m(Object x) { }
  static <T extends Number> void n(T x) { }
  static void n(Integer x) { }
  static <T> T id(T x) { return x; }
  static <T extends Number> T low(Integer x) { return null; }
  static void pick(Integer s) { }
  static void pick(Object o) { }
  <T extends Number> void of(T x) { }
  void of(Object x) { }
  static <R> R run(Function<Integer, R> f) { return null; }
  <T extends Number> A(T x) { }
  A(Object x) { }
  void t() {
    Consumer<Integer> a = A::<String>m;
    Consumer<Integer> b = A::<Integer>m;
    Consumer<Integer> c = A::<Number>m;
    Consumer<Integer> d = A::m;
    Consumer<Integer> e = A::<Number>n;
    Consumer<Integer> f = this::<String>of;
    Consumer<Integer> g = this::<Number>of;
    Function<Integer, A> h = A::<String>new;
    Function<Integer, A> i = A::<Number>new;
    pick(run(A::<Integer>low));
    pick(run(A::<Integer>id));
    pick(run(A::id));
  }
}
