//- p/A.java
package p;
import java.util.*; import java.util.function.*;
class C<T> {
  C(Comparable<String> a) { }
  C(T... a) { }
}
class D<T> {
  D(List<T> a) { }
  D(Object a) { }
}
class E<T extends Number> {
  E(T a) { }
  E(Object a) { }
  E() { }
  E(List<String> a) { }
}
class F extends C<String> { F(Integer a) { super(a + ""); } F(Object a) { super(""); } }
class U {
  static <T, R> R app(T t, Function<T, R> f) { return null; }
  void t(List<String> l, List<Integer> li, List r) {
    Function<Integer, Object> a = C::new;
    Function<String, Object> b = C::new;
    Consumer<Integer> c = C::new;
    Consumer<String> c2 = C<String>::new;
    Function<C<String>, Object> c3 = C::new;
    Function<W<String>, Object> w = W::new;
    Function<W<Integer>, Object> w2 = W::new;
    Supplier<E<Integer>> z = E::new;
    Function<List<String>, Object> d = D::new;
    Function<String, E<?>> e = E::new;
    Function<Integer, E<?>> e1 = E::new;
    Function<List<Integer>, E<?>> e2 = E::new;
    Function<List<String>, E<?>> e3 = E::new;
    Function<Integer, F> f = F::new;
    app(1, C::new);
    app(li, E::new);
    app(l, D::new);
    Function<Integer, C<Integer>> g = C::new;
  }
}
class W<T> { W(W<? extends Number> a) { } W(Object a) { } }
