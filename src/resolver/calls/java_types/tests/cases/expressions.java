package p;
import static p.K.*;
import java.util.*;
import java.util.function.*;
class K {
  static final long LONG = 1L;
  static int[] ints;
  static class In { static String text; static class Deep { static char c; } }
  static void is(int x) {}
  static void is(long x) {}
  static void is(float x) {}
  static void is(double x) {}
  static void is(char x) {}
  static void is(boolean x) {}
  static void is(String x) {}
  static void is(int[] x) {}
  static void is(Object[] x) {}
  static void is(Object x) {}
  static void is(Integer x) {}
  static void is(Runnable x) {}
  static void is(Number x) {}
  static void is(List<?> x) {}
}
class A extends B {
  byte b; short s; Integer boxed; String[] names; int[][] grid;
  void literals() {
    is(1); is(1L); is(1f); is(1.0); is(1e3); is(0x1F);
    is('c'); is(true); is("s"); is("""
      block""");
  }
  void operators(int i, long l, char c, boolean z) {
    is(b + s);
    is(i + l);
    is(i + 1f);
    is(c + "x");
    is(i << l);
    is(b >> 1);
    is(-b);
    is(~l);
    is(!z);
    is(i < l && z || i == 3);
    is(z & z);
    is(i & l);
    is(c++);
    is(l += i);
    is(boxed + 1);
    is(-boxed);
  }
  void arrays(Object o) {
    is(new int[3]);
    is(new int[] {1});
    is(new String[2][]);
    is(names[0]);
    is(names.length);
    is(grid[0]);
    is(grid[0][1]);
    int[] own = {1, own(2)};
    String[][] deep = {{"a"}, {name()}};
    is(own.clone());
    is(own);
    is(own[own(0)]);
  }
  void casts(Object o) {
    is((int) 'c');
    is((String) o);
    is((Runnable & java.io.Serializable) () -> own(1));
    is((Runnable) () -> name());
    is((Object) "x");
    is((char) 3);
  }
  void choices(boolean z, Object o, List<Integer> list, Set<Integer> set) {
    is(z ? 1 : 2);
    is(z ? 1 : 2L);
    is(z ? 1 : 'c');
    is(z ? 1 : null);
    is(z ? "a" : "b");
    is(z ? boxed : 1.0);
    is(z ? list : set);
    is(z ? new C() : new D());
    is(z ? true : false);
    is(o instanceof String);
    var both = z ? new C() : new D();
    both.shared();
  }
  void names(A it) {
    is(LONG);
    is(K.LONG);
    is(p.K.LONG);
    is(In.text);
    is(K.In.Deep.c);
    is(K.ints);
    is(it.boxed);
    is(this.names);
    is(super.up);
    is(it.up);
    is(String.CASE_INSENSITIVE_ORDER);
    is(A.class);
    is(Integer.MAX_VALUE);
    is(System.out);
  }
  void assigned(int i, Object o) {
    String text;
    is(text = "x");
    is(i = 'c');
    is(i++);
    Runnable r;
    r = () -> own(1);
    r = this::name;
  }
  int own(int x) { return x; }
  String name() { return ""; }
  class Inner {
    void t() { is(A.super.up); is(A.this.boxed); A.super.over(1); }
  }
  void over(int x) {}
}
class B { long up; void over(int x) {} }
interface Shared { void shared(); }
class C implements Shared { public void shared() {} }
class D implements Shared { public void shared() {} }
class Bounds<T extends Shared, N extends Number & Comparable<N>> {
  T one; N number; List<? extends T> many;
  void t() {
    one.shared();
    many.get(0).shared();
    is(number);
    is(number.intValue());
    for (T it : many) it.shared();
    for (var it : many) it.shared();
  }
  <X extends Shared> void own(X it) { it.shared(); is(it); }
}
