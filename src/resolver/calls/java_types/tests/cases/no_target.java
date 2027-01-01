//- p/A.java
package p;
import java.util.*;
import java.util.function.*;
import java.util.concurrent.Callable;
import java.io.Serializable;
class A {
  static class G<T> { G() { } G(T t) { } }
  static <T> List<T> one(T t) { return null; }
  static <T> T two(T a, T b) { return null; }
  static char a(Callable<String> x, Integer y) { return 0; }
  static G<?> a(IntSupplier x, long y) { return null; }
  static char b(Callable<String> x) { return 0; }
  static G<?> b(IntSupplier x) { return null; }
  static int c(G<String> x) { return 0; }
  static int c(Object x) { return 0; }
  static <X extends Serializable> int d(List<? extends X> x, X y) { return 0; }
  static int d(List<?> x, Object y) { return 0; }
  static <X extends CharSequence & Comparable<X>> void f(Consumer<X> x) { }
  interface I1<T> { default byte k(Object x) { return 0; } }
  static class C0 implements I1<String> { protected int k(I1 x) { return 0; } }
  static class C1 extends C0 {
    void run() {
      f(this::k);
    }
  }
  static void t1(List<String> l0) {
    a(() -> { return null; }, l0.size());
    a(() -> { return null; }, 1);
    a(() -> null, 1);
    b(() -> { return null; });
    b(() -> null);
    c(two(new G<>("a"), new G<>()));
    c(one(two(new G<>("a"), new G<>())).get(0));
    c(one(new G<>("a")).get(0));
    c(one(new G<>()).get(0));
    c(two(new G<>("a"), new G<>("b")));
    c(one(two(new G<>("a"), new G<>("b"))).get(0));
    c(two(new G<String>("a"), new G<>()));
    c(one(two(new G<String>("a"), new G<>())).get(0));
    c(one(two(new G<>(), new G<String>("a"))).get(0));
  }
  static void t2(List<?> w, List r, List<Object> o, List<? super String> s, int i0) {
    d(w, switch (i0) { case 0 -> 1; default -> 1L; });
    d(w, 1);
    d(r, switch (i0) { case 0 -> 1; default -> 1L; });
    d(r, 1);
    d(o, 1);
    d(s, 1);
    d(w, i0 == 0 ? 1 : 1L);
    d(w, i0 == 0 ? 1 : "");
  }
}
