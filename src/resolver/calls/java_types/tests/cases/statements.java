package p;
import static p.K.*;
import java.io.*;
import java.util.*;
import java.util.concurrent.*;
class K {
  static void is(int x) {}
  static void is(long x) {}
  static void is(String x) {}
  static void is(Object x) {}
  static void is(Integer x) {}
  static void is(Exception x) {}
  static void is(One x) {}
  static void is(Two x) {}
  static int go(Runnable x) { return 1; }
  static <T> T go(Callable<T> x) { return null; }
}
class One extends Exception { void one() {} }
class Two extends Exception { void one() {} void two() {} }
sealed interface Shape permits Round, Flat {}
record Round(One at, int size) implements Shape {}
record Flat(Two at, Round in) implements Shape {}
enum Color { RED, BLUE; void paint() {} }
class A {
  void loops(int[] ints, List<String> list) {
    for (int i = 0, j = 1; i < 3; i++, step(j)) is(i);
    for (long l = 0; ; ) { is(l); break; }
    int k; for (k = 0; k < 3; k++) { }
    while (more()) { is(k); }
    do { String s = ""; is(s); } while (more());
    for (int it : ints) is(it);
    for (String it : list) is(it);
    outer: for (;;) { if (more()) continue outer; break outer; }
    synchronized (this) { more(); }
    assert more() : text();
    ;
  }
  void tries() {
    try { risky(); } catch (One e) { is(e); e.one(); } catch (Two | RuntimeException e) { is(e); } finally { more(); }
    try (Reader r = open(); var w = new Own()) { r.read(); w.use(); } catch (Exception e) { is(e); }
    Own shared = new Own();
    try (shared) { shared.use(); }
  }
  void patterns(Object o, Shape shape) {
    if (o instanceof One it && more()) it.one();
    if (!(o instanceof Two two)) return;
    two.two();
    if (!(o instanceof String s) || s.isEmpty()) { more(); } else { is(s); }
    while (!(o instanceof Integer n)) { o = text(); }
    is(n);
    if (shape instanceof Round(One at, var size)) { is(at); is(size); }
    if (shape instanceof Flat(var at, Round(var inner, int size))) { is(at); is(inner); }
    switch (shape) {
      case Round(var at, int size) when more() -> is(at);
      case Round r -> is(r.size());
      case Flat(Two at, var in) -> { is(at); is(in.at()); }
    }
  }
  int switches(Color color, String text, int i) {
    switch (color) { case RED: color.paint(); break; case BLUE: more(); default: is(1); }
    is(switch (text) { case "a" -> 1; case "b" -> { more(); yield 2; } default -> 3; });
    is(switch (i) { case 1: yield "a"; default: yield text(); });
    var one = switch (i) { case 1, 2 -> new One(); default -> throw new RuntimeException(text()); };
    one.one();
    return switch (color) { case RED -> 1; case BLUE -> i; };
  }
  void completes(int i) {
    go(() -> { more(); });
    go(() -> { return more(); });
    go(() -> { throw new One(); });
    go(() -> { while (true) { more(); } });
    go(() -> { while (true) { if (more()) break; } });
    go(() -> { for (;;) { more(); } });
    go(() -> { for (;;) { if (more()) return; } });
    go(() -> { do { more(); } while (true); });
    go(() -> { if (more()) return 1; else return 2; });
    go(() -> { if (more()) { return; } });
    go(() -> { try { return risky(); } finally { more(); } });
    go(() -> { try { more(); } catch (RuntimeException e) { return; } });
    go(() -> { switch (i) { case 1: return 1; default: return 2; } });
    go(() -> { switch (i) { case 1 -> more(); default -> { } } });
    go(() -> { synchronized (this) { return 1; } });
    go(() -> { for (int x : new int[2]) { if (more()) return x; } return 0; });
    go(() -> { one: while (true) { while (true) { break one; } } });
    go(() -> { do { if (more()) break; } while (true); });
    go(() -> more());
    go(this::more);
    go(this::nothing);
  }
  void locals() {
    class Local { void own() { is(1); more(); } }
    new Local().own();
    record Pair(int a, String b) { Pair { is(a); is(b); } }
    is(new Pair(1, "").b());
    enum Kind { K; int k() { return 1; } }
    is(Kind.K.k());
  }
  static class Own implements AutoCloseable { public void close() {} void use() {} }
  static { is("static"); }
  { is(1L); }
  Reader open() { return null; }
  boolean more() { return true; }
  void nothing() {}
  String text() { return ""; }
  int risky() throws One, Two { return 1; }
  void step(int i) {}
}
