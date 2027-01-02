//- m1/src/main/java/api/Receiver.java
package api;
public class Receiver extends a.Base { }
//- m2/src/main/java/api/Receiver.java
package api;
public class Receiver extends b.Base { }
//- m3/src/main/java/a/Base.java
package a;
public class Base { public void run() { } }
//- m4/src/main/java/b/Base.java
package b;
public class Base { public void run() { } }
//- m5/src/main/java/c/Use.java
package c;
class Use {
  static void pick(a.Base b) { }
  static void pick(Object b) { }
  static api.Receiver make() { return null; }
  void t(api.Receiver r) { r.run(); make().run(); pick(r); pick(make()); new api.Receiver().run(); }
  static class Mine extends api.Receiver { void u() { run(); this.run(); super.run(); } }
}
