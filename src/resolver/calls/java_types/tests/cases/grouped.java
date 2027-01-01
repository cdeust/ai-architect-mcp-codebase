//- p/A.java
package p;
import java.io.Serializable; import java.util.*; import java.util.concurrent.*; import java.util.function.*;
class A {
  static void h(IntSupplier a) { }
  static <X extends Serializable> void h(Callable<X> a) { }
  static void g(IntSupplier a) { }
  static <X> void g(Callable<X> a) { }
  static void k(IntSupplier a) { }
  static void k(Callable<Integer> a) { }
  static void m(ToIntFunction<String> a) { }
  static <X extends Serializable> void m(Function<String, X> a) { }
  static void n(IntSupplier a) { }
  static <X extends Number> void n(Supplier<X> a) { }
  static void one(List a, Object b) { }
  static <X extends Object & Comparable<? super X>> void one(List<? super X> a, List<? super X> b) { }
  static void two(List a, Object b) { }
  static <X extends Comparable<X>> void two(List<? super X> a, List<? super X> b) { }
  void t(List<String> l0, List<Integer> l1, boolean b0) {
    h(() -> { if (b0) throw new Error(); return (l0.size()); });
    h(() -> { return (l0.size()); });
    h(() -> { return l0.size(); });
    h(() -> l0.size());
    h(() -> (l0.size()));
    g(() -> { return (l0.size()); });
    g(() -> l0.size());
    k(() -> { return (l0.size()); });
    k(() -> l0.size());
    k(() -> (3));
    m((String s) -> s.length());
    n(() -> l0.size());
    n(() -> { return (3); });
    one(l1, b0 ? l0 : l0);
    one(l1, l0);
    one(l1, l1);
    two(l1, l0);
    two(l1, l1);
  }
}
//- q/A.java
package q;
import java.util.*; import java.util.concurrent.*; import java.util.function.*;
class A {
  int f; int[] arr;
  static int s() { return 0; }
  static <T> T id(T t) { return t; }
  static void k(IntSupplier a) { }
  static void k(Callable<Integer> a) { }
  static void x(int a) { }
  static void x(Integer a) { }
  static void x(Object a) { }
  void t(List<String> l0, boolean b, Integer w, int i) {
    k(() -> (s()));
    k(() -> ((s())));
    k(() -> (s() + 1));
    k(() -> (i));
    k(() -> (f));
    k(() -> (arr[0]));
    k(() -> (b ? 1 : 2));
    k(() -> b ? 1 : 2);
    k(() -> b ? s() : 2);
    k(() -> b ? (s()) : 2);
    k(() -> (int) s());
    k(() -> ((int) w));
    k(() -> -(s()));
    k(() -> (w));
    k(() -> w);
    k(() -> (w.intValue()));
    k(() -> (i > 0 ? s() : s()));
    k(() -> switch (i) { case 1 -> 2; default -> s(); });
    k(() -> (switch (i) { case 1 -> 2; default -> s(); }));
    k(() -> switch (i) { case 1 -> 2; default -> (s()); });
    k(() -> (id(3)));
    k(() -> (this.f = 3));
    k(() -> (i == 1 ? w : w));
    x((s()));
    x(b ? (s()) : 1);
  }
}
