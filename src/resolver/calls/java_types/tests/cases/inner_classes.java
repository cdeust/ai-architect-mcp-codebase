//- p/A.java
package p;
class A {
  class Inner<T> { T it; T get() { return it; } }
  static class Outer<T> { class In { T it; T get() { return it; } } In in; In in() { return in; }
    void t(Outer<String> o, In own) { pick(o.in.get()); pick(o.in().get()); pick(o.in.it); pick(own.get()); pick(o.new In().get()); }
    static void pick(String s) { }
    static void pick(Object s) { }
  }
  static void pick(String s) { }
  static void pick(Object s) { }
  void one(A o) { pick(o.new Inner<String>().get()); }
  void two(A o) { pick(o.new Inner<Integer>().get()); }
  void three(A o) { Inner<String> x = o.new Inner<>(); pick(x.get()); pick(x.it); }
  void four(Outer<String> o) { pick(o.in.get()); pick(o.in().it); }
  void five(Outer<String>.In o) { pick(o.get()); pick(o.it); }
}
