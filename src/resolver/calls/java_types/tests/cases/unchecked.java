//- p/A.java
package p;
import java.util.*;
import java.util.function.*;
class Box<T> {
  Box(List<T> all) { }
  Box() { }
  T get() { return null; }
  static <S> S first(List<S> all) { return null; }
}
class Raw extends ArrayList { }
class A {
  static void pick(String s) { }
  static void pick(Object o) { }
  static void pick(List<String> l, int i) { }
  static <T> T make(List<T> x) { return null; }
  static String plain(List<String> x) { return null; }
  static List<String> same(List<String> x) { return null; }
  static <T extends String> T low(List<T> x) { return null; }
  static <T> T any(List<?> x, T t) { return null; }
  static <T> T bound(List<? extends Object> x, T t) { return null; }
  static <T extends List<String>> String in(T x) { return null; }
  static <T extends List<String>> List<String> inList(T x) { return null; }
  static <T> T two(List<T> x, T t) { return null; }
  static <T> T more(T t, List<T>... x) { return null; }
  static <T> T supplied(Supplier<List<T>> s) { return null; }
  static <T> List<T> wrap(T t) { return null; }
  void t(List x, List<String> y, Raw r, Map m) {
    pick(make(x));
    pick(make(y));
    pick(make(r));
    pick(plain(x));
    pick(same(x).get(0));
    pick(same(y).get(0));
    pick(low(x));
    pick(any(x, ""));
    pick(bound(x, ""));
    pick(in(x));
    pick(inList(x).get(0));
    pick(two(x, ""));
    pick(two(y, ""));
    pick(more("", x));
    pick(more("", y));
    pick(supplied(() -> x));
    pick(supplied(() -> y));
    pick(new Box<String>(x).get());
    pick(new Box<>(x).get());
    pick(new Box<>(y).get());
    pick(Box.first(x));
    pick(wrap(x).get(0).get(0));
    String s = (String) make(x);
    pick(s);
    pick(A.<String>make(x));
    pick(A.<String>make(y));
    pick(make(Collections.<List<String>>emptyList()).get(0));
    pick(new ArrayList<String>(x).get(0));
    pick(new ArrayList<>(x).get(0));
    pick(Collections.unmodifiableList(x).get(0));
  }
  void u(Stream<List> s, Stream<List<String>> t, Optional<List> o) {
    o.map(A::make).ifPresent(it -> pick(it));
    o.map(A::plain).ifPresent(it -> pick(it));
    o.map(A::same).ifPresent(it -> pick(it.get(0)));
    Function<List, Object> f = A::make;
  }
  interface Stream<T> { }
}
