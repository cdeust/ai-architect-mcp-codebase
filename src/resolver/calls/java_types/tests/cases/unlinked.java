//- p/A.java
package p;
interface Wide { Object value(); }
interface Narrow { String value(); }
interface Both extends Wide, Narrow { }
interface Same { String value(); }
class A {
  static void pick(String s) { }
  static void pick(Object s) { }
  <T extends Wide & Narrow> void one(T t) { pick(t.value()); }
  <T extends Narrow & Wide> void two(T t) { pick(t.value()); }
  void three(Both t) { pick(t.value()); }
  <T extends Same & Narrow> void four(T t) { pick(t.value()); }
  abstract static class C implements Wide, Narrow { void t() { pick(value()); } }
}
//- p/Bounds.java
package p;
class Upper { static <X extends CharSequence & Comparable<X>> int same(X a) { return 0; }
  <X extends Comparable<X>> int kept(X a) { return 0; } }
class Bounds extends Upper {
  static <X extends Comparable<X>> char same(X a) { return 0; }
  <Y extends Comparable<Y>> int kept(Y a) { return 0; }
  void t(String s) { same(s); }
  void u(String s) { kept(s); }
  void v(int i) { same(i); }
}
//- p/Split.java
package p;
class Written { public int k(Object a) { return 0; } public int j(String a) { return 0; } }
interface Given<T> { default int k(T a) { return 0; } default int j(T a) { return 0; } }
class Split extends Written implements Given<String> {
  void t(String s, Object o) { k(s); }
  void u(String s, Object o) { k(o); }
  void v(String s, Object o) { j(s); }
}
//- p/Generic.java
package p;
class Above { static <X> int m(Comparable<X> a) { return 0; } }
interface Beside { default int m(Comparable<String> a) { return 0; } }
class Generic extends Above implements Beside {
  void t(String s) { m(s); }
  void u(Integer s) { m(s); }
  void v(String s) { }
}
//- p/Typed.java
package p;
class Two { static <X, Y extends X> int k() { return 0; } static <X> int one() { return 0; } static int none() { return 0; } }
interface Bare { default int k() { return 0; } default int one() { return 0; } }
class Typed extends Two implements Bare {
  void t() { new Typed().<String>k(); }
  void u() { new Typed().<String, String>k(); }
  void v() { new Typed().<String>none(); }
}
