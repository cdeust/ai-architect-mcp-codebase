//- p/Wide.java
package p;
import java.util.*;
import java.util.concurrent.Callable;
import java.util.function.*;
class Wide {
  static <X> void a(Supplier<String> a, List<? extends Number> b, X c) { }
  static <X extends Number> void a(Callable<String> a, List<X> b, Object c) { }
  static <X> void b(Collection<?> a, X b) { }
  static <X> void b(List<X> a, Object b) { }
  static void d(Collection<? extends Number> a) { }
  static <X extends Number> void d(List<X> a) { }
  void t(List<Integer> l, String s, List<?> w) {
    a(() -> { return "a"; }, l, s);
    b(l, s);
    b(w, s);
    d(l);
  }
}
