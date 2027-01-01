//- q/Far.java
package q;
public class Far { public String v; protected String w; public String x; }
//- q/Near.java
package q;
public class Near extends Far { Integer w; protected static Integer x; }
//- p/Z.java
package p;
interface Holds { Long v = 1L; }
interface Waits { Long x = 1L; }
class Mid extends q.Far { private Integer v; }
class A {
  private float v;
  static void of(Object a) { }
  static void of(String a) { }
  static void of(Integer a) { }
  static void of(Long a) { }
  static void of(float a) { }
  static class Own extends q.Far { private Integer v; private Integer x; }
  void t() {
    Object u = new Own() { void z() { of(v); of(w); } };
    of(new Own().v);
    Object i = new Own() { void z() { of(((Own) this).x); } };
  }
}
class B extends q.Near {
  Object w = null;
  void t() { A.of(x); A.of(w); }
}
class C extends Mid implements Holds {
  void t() { A.of(v); A.of(w); }
}
