//- p/A.java
package p;
class A {
  String x = "";
  static int pick(String x) { return 0; }
  static int pick(Integer x) { return 0; }
  int whileBreak(Object o) { while (!(o instanceof Integer x)) { break; } return pick(x); }
  int whileNone(Object o) { while (!(o instanceof Integer x)) { o = 1; } return pick(x); }
  int whileInner(Object o) { while (!(o instanceof Integer x)) { for (;;) { break; } o = 1; } return pick(x); }
  int whileSwitch(Object o, int i) { while (!(o instanceof Integer x)) { switch (i) { case 1: break; } o = 1; } return pick(x); }
  int whileIf(Object o, boolean b) { while (!(o instanceof Integer x)) { if (b) break; o = 1; } return pick(x); }
  int whileOuter(Object o) { out: { while (!(o instanceof Integer x)) { break out; } return pick(x); } return 0; }
  int whileNamed(Object o) { out: while (!(o instanceof Integer x)) { for (;;) { break out; } } return pick(x); }
  int whileNested(Object o) { while (!(o instanceof Integer x)) { in: for (;;) { for (;;) break in; } o = 1; } return pick(x); }
  int doBreak(Object o) { do { if (o == null) break; o = 1; } while (!(o instanceof Integer x)); return pick(x); }
  int doNone(Object o) { do { o = 1; } while (!(o instanceof Integer x)); return pick(x); }
  int forBreak(Object o) { for (; !(o instanceof Integer x); o = 1) { break; } return pick(x); }
  int forNone(Object o) { for (; !(o instanceof Integer x); o = 1) { } return pick(x); }
  int forNamed(Object o) { out: for (; !(o instanceof Integer x); o = 1) { while (true) { break out; } } return pick(x); }
  int lambda(Object o) { while (!(o instanceof Integer x)) { Runnable r = () -> { while (true) { break; } }; o = 1; } return pick(x); }
  int ifElse(Object o) { while (true) { if (!(o instanceof Integer x)) break; return pick(x); } return pick(x); }
  int ifReturn(Object o) { if (!(o instanceof Integer x)) return 0; return pick(x); }
  int ifBoth(Object o) { if (!(o instanceof Integer x)) { return 0; } else { return pick(x); } }
  int dead(Object o) { while (!(o instanceof Integer x)) { while (true) { } } return pick(x); }
  int whileContinue(Object o) { while (!(o instanceof Integer x)) { o = 1; continue; } return pick(x); }
  int named(Object o) { out: while (!(o instanceof Integer x)) { o = 1; } return pick(x); }
  int namedOther(Object o) { out: { in: while (!(o instanceof Integer x)) { break out; } return pick(x); } return pick(x); }
  int ifLeaves(Object o) { out: { if (!(o instanceof Integer x)) { while (true) { break out; } } return pick(x); } return pick(x); }
  int ifInner(Object o) { if (!(o instanceof Integer x)) { in: while (true) { for (;;) break in; } } return pick(x); }
  int doNamed(Object o) { out: do { for (;;) { if (o == null) break out; o = 1; break; } } while (!(o instanceof Integer x)); return pick(x); }
  int synced(Object o) { synchronized (this) { while (!(o instanceof Integer x)) { o = 1; } return pick(x); } }
}
//- p/B.java
package p;
class B {
  String x;
  static void pick(String s) { }
  static void pick(Integer i) { }
  void one(Object o) {
    out: if (!(o instanceof Integer x)) break out;
    pick(x);
  }
  void two(Object o) {
    outer: inner: while (!(o instanceof Integer x)) { break outer; }
    pick(x);
  }
  void three(Object o) {
    outer: inner: while (!(o instanceof Integer x)) { break inner; }
    pick(x);
  }
  void four(Object o) {
    out: if (!(o instanceof Integer x)) return;
    pick(x);
  }
  void five(Object o) {
    out: inner: while (!(o instanceof Integer x)) { o = 1; }
    pick(x);
  }
  void six(Object o) {
    out: { if (!(o instanceof Integer x)) break out; pick(x); }
    pick(x);
  }
  void seven(Object o) {
    out: if (!(o instanceof Integer x)) { for (;;) { break out; } }
    pick(x);
  }
  void eight(Object o) {
    out: if (!(o instanceof Integer x)) { inner: for (;;) { break inner; } return; }
    pick(x);
  }
  void nine(Object o) {
    for (;;) { if (!(o instanceof Integer x)) break; pick(x); }
    pick(x);
  }
}
