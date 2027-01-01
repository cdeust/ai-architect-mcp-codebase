//- p/A.java
package p;
import java.util.function.*;
import java.util.*;
class One { int size() { return 0; } String name(Integer x) { return ""; } static String text(Object x) { return ""; } void eat(String x) {} static int count(Integer x) { return 0; } static Integer boxed(int x) { return 0; } One(String x) {} }
interface ToOne { One make(String x); }
interface ToOther { One make(Integer x); }
interface OneInt { String make(One a, Integer b); }
interface TextInt { String make(String a, Integer b); }
interface OneText { String make(One a, String b); }
class A {
  static void pick(IntFunction<String> x) {}
  static void pick(Function<String, String> x) {}
  static void back(Function<String, String> x) {}
  static void back(IntFunction<String> x) {}
  static void on(Function<String, Integer> x) {}
  static void on(Function<One, Integer> x, int... y) {}
  static void two(OneInt x) {}
  static void two(TextInt x) {}
  static void arg(OneText x) {}
  static void arg(OneInt x) {}
  static void wide(Function<String, String> x) {}
  static void wide(Supplier<String> x) {}
  static void prim(ToIntFunction<Integer> x) {}
  static void prim(Function<Integer, Integer> x) {}
  static void gives(Function<One, String> x) {}
  static void gives(Function<One, Integer> x, int... y) {}
  static void res(Function<Integer, String> x) {}
  static void res(ToIntFunction<Integer> x) {}
  static void make(ToOther x) {}
  static void make(ToOne x) {}
  static void sink(Consumer<String> x) {}
  static void sink(IntConsumer x) {}
  static void none(Function<String, String> x) {}
  static void none(Consumer<String> x) {}
  static <T> void gen(Function<T, String> x, T y) {}
  static <T> void gen(ToIntFunction<T> x, T y) {}
  void run(One one) {
    pick(String::trim);
    back(String::trim);
    on(One::size);
    two(One::name);
    arg(One::name);
    wide(One::text);
    prim(One::count);
    prim(One::boxed);
    gives(One::size);
    res(One::count);
    make(One::new);
    sink(one::eat);
    none(String::trim);
    gen(One::size, one);
  }
}
