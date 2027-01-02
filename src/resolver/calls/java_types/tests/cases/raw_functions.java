//- p/A.java
package p;
import java.util.*;
import java.util.function.*;
interface F<T extends Number> { void accept(T x); }
interface G<T extends Number> extends Consumer<T> { }
interface H<T> extends F<Integer> { }
interface I extends F<Integer> { }
interface J extends F { }
interface K<T> { void accept(List<String> x, T t); }
interface L<T extends CharSequence> { T get(); }
interface M<T extends Number> { List<T> all(T[] x); }
class A {
  static void pick(Number x) { }
  static void pick(Object x) { }
  static void pick(Integer x) { }
  static void pick(String x) { }
  static void pick(CharSequence x) { }
  static void of(Number[] x) { }
  static void of(Object x) { }
  static void up(Number x) { }
  static void up(Object x) { }
  static void raw(F f) { }
  static void some(F<?> f) { }
  void t(L l, M m) {
    F f = x -> pick(x);
    G g = x -> pick(x);
    H h = x -> pick(x);
    I i = x -> pick(x);
    J j = x -> pick(x);
    K k = (x, t) -> { pick(x.get(0)); pick(t); };
    Consumer c = x -> pick(x);
    BiFunction b = (x, y) -> { pick(x); return x; };
    M n = x -> { of(x); return null; };
    raw(x -> pick(x));
    some(x -> pick(x));
    F r = A::pick;
    F s = A::up;
    Consumer u = A::up;
    pick(l.get());
    pick(m.all(null).get(0));
    pick(((Supplier) () -> "").get());
  }
}
