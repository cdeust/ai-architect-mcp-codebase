//- p/Base.java
package p;
public class Base {
  public Base(Object x) {}
  protected Base(String x) {}
  public void probe(Object x) {}
  protected void probe(String x) {}
  public static void fixed(Object x) {}
  protected static void fixed(String x) {}
  public void near(Object x) {}
  void near(String x) {}
  public Object value = null;
  protected String text = null;
}
//- p/Friend.java
package p;
class Friend {
  void run(Base b) { b.probe("x"); Base.fixed("x"); new Base("x"); b.near("x"); new Base("x") {}; }
}
//- q/Client.java
package q;
import p.Base;
class Client {
  void run(Base b) { b.probe("x"); Base.fixed("x"); new Base("x"); b.near("x"); new Base("x") {}; }
}
//- q/Child.java
package q;
import p.Base;
class Child extends Base {
  Child() { super("x"); }
  void run(Base b, Child c, GrandChild g, Other o) {
    probe("x");
    this.probe("x");
    super.probe("x");
    c.probe("x");
    g.probe("x");
    b.probe("x");
    o.probe("x");
    ((Base) c).probe("x");
    Base.fixed("x");
    Other.fixed("x");
    fixed("x");
    near("x");
    new Base("x");
    new Base("x") {};
    Runnable r = () -> { c.probe("x"); b.probe("x"); probe("x"); };
    new Object() { void in() { c.probe("x"); b.probe("x"); probe("x"); } };
  }
  class Inner {
    void run(Base b, Child c, GrandChild g) { c.probe("x"); g.probe("x"); b.probe("x"); probe("x"); Child.super.probe("x"); Base.fixed("x"); }
  }
  static class Nested {
    void run(Base b, Child c) { c.probe("x"); b.probe("x"); Base.fixed("x"); }
  }
  void refs(Base b, Child c) {
    java.util.function.Consumer<String> x = this::probe, y = super::probe, z = c::probe, w = b::probe, f = Base::fixed;
  }
  <T extends Child> void var(T c) { c.probe("x"); }
  <T extends Base> void up(T b) { b.probe("x"); }
}
class GrandChild extends Child { void run(Child c) { c.probe("x"); this.probe("x"); } }
class Other extends Base { Other() { super((Object) "x"); } }
class Away extends Base { Away() { super("x"); } void run(Child c) { c.probe("x"); } }
//- q/Fields.java
package q;
import static p.Holder.*;
class Fields extends p.Holder {
  static void pick(Object x) {}
  static void pick(String x) {}
  void run(Fields f) { pick(open); pick(f.open); pick(hidden); }
  static Object hidden2;
}
class Outer {
  static Object shut = null;
  static void pick(Object x) {}
  static void pick(String x) {}
  class Under extends p.Holder {
    void run(Under f) { pick(shut); pick(open); }
  }
}
class Reader {
  static void pick(Object x) {}
  static void pick(String x) {}
  void run() { pick(shown); }
}
class Cloner implements Cloneable {
  Object run(int[] a, String[] b) throws Throwable { a.clone(); pick(b.clone()); finalize(); return clone(); }
  static void pick(Object x) {}
  static void pick(String[] x) {}
}
//- p/Near.java
package p;
public class Near { void m(String x) {} public void m(Object x) {} protected void up(String x) {} public void up(Object x) {} protected static class Kept { public void go() {} } static class Shut { public void go() {} } private static class Own { public void go() {} } }
//- q/Mid.java
package q;
public class Mid extends p.Near { @Override protected void up(String x) {} void types() { new Kept2().run(); Shut s = null; s.go(); Own o = null; o.go(); } class Kept2 { void run() { Kept k = null; k.go(); } } }
class Shut { void go() {} }
class Own { void go() {} }
//- p/Low.java
package p;
public class Low extends q.Mid { void run(Low l, q.Mid m, Near n) { l.m("x"); m.m("x"); n.m("x"); m.up("x"); l.up("x"); } }
//- p/Holder.java
package p;
public class Holder {
  protected String open;
  static String shut;
  public static String hidden;
  public static String shown;
}
