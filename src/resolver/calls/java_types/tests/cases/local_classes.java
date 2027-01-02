//- p/C.java
package p;
class C {
  static class Local { void probe() {} }
  static class Late { void probe() {} }
  static Local made() { return null; }
  void take(Local x) {}
  void after() { { class Local { void probe() {} } new Local().probe(); } new Local().probe(); }
  void before() { new Late().probe(); class Late { void probe() {} } new Late().probe(); }
  void within() {
    class Local { void probe() {} Local next() { return new Local(); } void again() { next().probe(); new Local().probe(); } }
    new Local().probe();
    new Object() { void in() { new Local().probe(); } };
    Runnable r = () -> new Local().probe();
    made().probe();
    Local one = null; one.probe();
  }
  void loop(boolean b) {
    while (b) { class Local { void probe() {} } new Local().probe(); }
    if (b) { class Local { void probe() {} } } else { new Local().probe(); }
    new Local().probe();
  }
  void other() {
    { class Local { void probe() {} } }
    class User { Local it; Local give() { return it; } void use() { it.probe(); } }
    new User().give().probe();
    new Object() { Local it; void use() { it.probe(); } };
  }
  void arm(int i) {
    switch (i) { case 1: class Local { void probe() {} } new Local().probe(); break; case 2: new Local().probe(); }
    new Local().probe();
  }
  void casts(Object o) { { class Local { void probe() {} } } ((Local) o).probe(); if (o instanceof Local l) l.probe(); Local[] all = null; all[0].probe(); }
  { { class Local { void probe() {} } new Local().probe(); } new Local().probe(); }
  void names() { { class Only { void probe() {} } new Only().probe(); } { class Only { void probe() {} } new Only().probe(); } new Only().probe(); }
  void statics() { { class Local { static void fixed() {} } Local.fixed(); } }
  void own(Local x) { class Local { void probe() {} } x.probe(); new Local().probe(); }
  Local result() { class Local { void probe() {} } return null; }
  void chain() { result().probe(); { class Local { void probe() {} } class Under extends Local { Local it; } new Under().probe(); new Under().it.probe(); } class Free extends Local {} new Free().probe(); }
  Runnable field = () -> { { class Local { void probe() {} } new Local().probe(); } new Local().probe(); };
  void inner() { class Local { void probe() {} } { new Object() { class Mine { Local it; } void t() { new Mine().it.probe(); } }; } }
}
class Only { void probe() {} }
