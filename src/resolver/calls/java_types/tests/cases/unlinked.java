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
