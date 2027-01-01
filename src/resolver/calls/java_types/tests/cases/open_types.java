//- p/A.java
package p;
import java.util.*;
class A {
  static <T> T make() { return null; }
  static <T extends Number> T number() { return null; }
  static <T> List<T> list() { return null; }
  static void pick(String s) { }
  static void pick(Object o) { }
  static void num(Integer s) { }
  static void num(Number o) { }
  static void num(Object o) { }
  static void get(List<String> s, String t) { }
  static void get(Object o, Object t) { }
  void one() { var x = make(); pick(x); }
  void two() { pick(make()); }
  void three() { var x = number(); num(x); }
  void four() { var x = list(); pick(x.get(0)); }
  void five() { var x = new ArrayList<>(); pick(x.get(0)); }
  void six() { for (var x : A.<String>list()) pick(x); }
  void seven() { for (var x : list()) pick(x); }
  void eight(boolean c) { var x = c ? make() : "a"; pick(x); }
  void nine(boolean c) { pick(c ? make() : "a"); }
  void ten(boolean c) { var x = c ? null : make(); pick(x); }
  void eleven(int c) { var x = switch (c) { case 0 -> make(); default -> "a"; }; pick(x); }
  void twelve() { var x = Optional.empty(); pick(x.get()); }
  void thirteen() { String x = make(); pick(x); }
  void fourteen() { pick((String) make()); }
  void fifteen() { get(list(), make()); }
}
