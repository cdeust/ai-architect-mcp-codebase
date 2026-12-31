package p;
import static p.K.*;
import static p.Consts.ONE;
import static p.Consts.make;
import java.util.*;
import java.util.function.*;
class K {
  static void is(int x) {}
  static void is(char x) {}
  static void is(byte x) {}
  static void is(short x) {}
  static void is(String x) {}
  static void is(Object x) {}
  static void is(Up x) {}
  static void is(One x) {}
  static void is(Two x) {}
  static void is(Class<?> x) {}
  static void is(Character x) {}
}
interface Up { void up(); int UP = 1; }
interface More { void more(); }
class One implements Up, More { public void up() {} public void more() {} static final Two two = null; class In { One out() { return One.this; } class Deep { void t() { up(); } } } static class Nest { One one; } In in() { return new In(); } }
class Two extends One { public void up() { super.up(); } void over(Object x) {}
  void over(String x) {} }
class Consts { static final One ONE = null; static Two make(int x) { return null; }
  static Two make(String x) { return null; } static final int LIMIT = 9; }
@interface Mark { int value() default 1; Class<?> of() default One.class; }
abstract class Gen<T extends One & More> {
  T it; T[] many;
  abstract T get();
  void t() { it.up(); it.more(); get().in(); many[0].up(); many.clone()[0].up(); is(it.two); }
  <X extends T> X own(X x) { x.up(); return x; }
}
class Sub extends Gen<Two> { Two get() { return it; } void u() { get().over("x"); it.over(1); many[0].over("x"); own(it).over(""); this.<Two>own(null).over(null); } }
class A {
  void imported(One one, boolean z, byte b, short s, char c, Integer boxed, Character letter) {
    is(ONE);
    is(make(1));
    make("x").over("");
    is(One.two);
    is(one.two.two);
    is(Up.UP);
    is(z ? c : 1);
    is(z ? c : -1);
    is(z ? b : 1);
    is(z ? b : -1);
    is(z ? b : s);
    is(z ? b : c);
    is(z ? s : 0);
    is(z ? c : boxed);
    is(z ? letter : 1);
    is(z ? c : c);
    is(z ? c : 'x');
    is(z ? +1 : c);
    is(z ? one : null);
    is(z ? ONE : new Two());
    is(One.class);
    is(int.class);
    is(one.in().new Deep());
    one.in().out().up();
    one.new In().out().up();
    new One.Nest().one.up();
    is(new One().in().out());
  }
  void functions(List<Two> twos, One one) {
    Consumer<String> a = new Two()::over;
    Consumer<Object> b = new Two()::over;
    BiConsumer<Two, String> c = Two::over;
    BiConsumer<Two, Integer> d = Two::over;
    Function<String, Two> e = Consts::make;
    IntFunction<Two> f = Consts::make;
    twos.forEach(One::up);
    twos.forEach(it -> it.over(it));
    Function<One, One.In> g = One::in;
    Function<One.In, One> h = One.In::out;
    g.andThen(h).apply(one).up();
    Runnable i = one::up;
    Up j = one::more;
    Up k = () -> { };
    k.up();
    j.up();
    BiFunction<Integer, Integer, Integer> l = Math::max;
    Supplier<List<Two>> m = ArrayList::new;
    m.get().get(0).over("");
  }
  void nested() {
    class Up { void own() {} }
    new Up().own();
    p.Up other = null;
    other.up();
    Runnable r = () -> { class In { void deep() { nested(); } } new In().deep(); };
    int[] a = new int[] { Consts.LIMIT, Consts.LIMIT };
    is(a[0]);
    Object o = switch (a[0]) { case Consts.LIMIT -> make(2); default -> { try { yield make(""); } finally { nested(); } } };
    is(o);
  }
}
