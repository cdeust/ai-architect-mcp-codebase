//- p/Loops.java
package p;

/** Where a statement ends, and with it whether the pattern or the field is what `s` names after it (JLS §14.22, §6.3.2.2). */
class Loops {
  Integer s = 1;
  boolean more;
  static void pick(String it) { }
  static void pick(Integer it) { }
  interface Job { void run() throws Exception; }
  interface Get { String get() throws Exception; }
  static void go(Job it) { }
  static void go(Get it) { }

  void again(Object o) { if (!(o instanceof String s)) do { continue; } while (false); pick(s); }
  void asks(Object o) { if (!(o instanceof String s)) do { continue; } while (more); pick(s); }
  void forever(Object o) { if (!(o instanceof String s)) do { continue; } while (true); pick(s); }
  void gives(Object o) { if (!(o instanceof String s)) do { return; } while (false); pick(s); }
  void throwing(Object o) { if (!(o instanceof String s)) do { throw new Error(); } while (more); pick(s); }
  void leaves(Object o) { if (!(o instanceof String s)) do { break; } while (true); pick(s); }
  void either(Object o) { if (!(o instanceof String s)) do { if (more) continue; return; } while (false); pick(s); }
  void neither(Object o) { if (!(o instanceof String s)) do { if (more) return; else throw new Error(); } while (false); pick(s); }
  void named(Object o) { if (!(o instanceof String s)) a: do { continue a; } while (false); pick(s); }
  void outer(Object o) { if (!(o instanceof String s)) a: do { do { continue a; } while (more); } while (false); pick(s); }
  void inner(Object o) { if (!(o instanceof String s)) a: do { do { continue; } while (true); } while (false); pick(s); }
  void through(Object o) { if (!(o instanceof String s)) a: do { while (true) { continue a; } } while (false); pick(s); }
  void around(Object o) { a: for (;;) { if (!(o instanceof String s)) do { continue a; } while (false); pick(s); return; } }
  void each(Object o) { if (!(o instanceof String s)) do { switch (o.hashCode()) { case 1: continue; default: return; } } while (false); pick(s); }
  void kept(Object o) { if (!(o instanceof String s)) do { try { continue; } finally { more = true; } } while (false); pick(s); }
  void stopped(Object o) { if (!(o instanceof String s)) do { try { continue; } finally { return; } } while (false); pick(s); }
  void unbroken(Object o) { if (!(o instanceof String s)) while (true) { try { break; } finally { return; } } pick(s); }
  void broken(Object o) { if (!(o instanceof String s)) while (true) { try { break; } finally { more = true; } } pick(s); }
  void late(Object o) { if (!(o instanceof String s)) while (true) { try { return; } finally { break; } } pick(s); }
  void block(Object o) { if (!(o instanceof String s)) a: { try { break a; } finally { return; } } pick(s); }
  void caught(Object o) { if (!(o instanceof String s)) do { try { return; } catch (Error e) { continue; } } while (false); pick(s); }
  void body(Object o) { while (!(o instanceof String s)) { do { continue; } while (more); } pick(s); }
  void whole(Object o) { while (!(o instanceof String s)) { do { break; } while (more); } pick(s); }
  void left(Object o) { while (!(o instanceof String s)) { break; } pick(s); }
  void hidden(Object o) { while (!(o instanceof String s)) { try { break; } finally { for (;;) { more = true; } } } pick(s); }
  void inward(Object o) { while (!(o instanceof String s)) { try { while (true) { break; } } finally { more = true; } } pick(s); }
  void onward(Object o) { a: while (!(o instanceof String s)) { do { try { break a; } finally { continue; } } while (true); } pick(s); }
  void returns(Object o) { while (!(o instanceof String s)) { try { return; } finally { continue; } } pick(s); }
  void halted(Object o) { if (!(o instanceof String s)) a: { try { break a; } finally { for (;;) { more = true; } } } pick(s); }

  void shapes() {
    go(() -> { do { continue; } while (true); });
    go(() -> { do { continue; } while (more); });
    go(() -> { do { if (more) continue; return ""; } while (true); });
    go(() -> { while (true) { try { break; } finally { more = true; } } });
    go(() -> { a: do { do { continue a; } while (true); } while (false); });
  }
}
