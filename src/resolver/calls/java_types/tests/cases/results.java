//- p/A.java
package p;
import java.util.concurrent.Callable;
import java.util.function.*;
class A<T> {
  static <X> void h(Callable<X> a) { }
  static void h(IntSupplier a) { }
  static void g(Callable<Object> a) { }
  static void g(IntSupplier a) { }
  static void raw(A<String> a) { }
  static void raw(Object a) { }
  void t(boolean b, int[] z, final int i, final char c, final Integer w, A r, A<Integer> n) {
    h(() -> (b ? 'a' : z[0]));
    h(() -> b ? 'a' : z[0]);
    h(() -> b ? 'a' : i);
    h(() -> b ? c : i);
    h(() -> b ? i : i);
    h(() -> b ? z[0] : z[0]);
    h(() -> b ? 1 : 2);
    h(() -> (i));
    h(() -> z[0]);
    h(() -> i + c);
    h(() -> b ? i + 1 : i);
    h(() -> b ? w : i);
    h(() -> b ? w : w);
    h(() -> w);
    h(() -> (int) w);
    h(() -> b ? (int) w : i);
    h(() -> b ? i : z.length);
    h(() -> switch (i) { case 1 -> i; default -> c; });
    h(() -> -i);
    h(() -> "a".length());
    h(() -> b ? "a".length() : i);
    h(() -> { if (b) return 1; return i; });
    g(() -> b ? 'a' : z[0]);
    g(() -> b ? i : i);
    raw(b ? r : n);
    raw(r);
  }
}
