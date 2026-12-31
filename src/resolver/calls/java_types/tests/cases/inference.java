package p;
import static p.K.*;
import java.util.*;
import java.util.function.*;
import java.util.stream.*;
class K {
  static void is(int x) {}
  static void is(long x) {}
  static void is(String x) {}
  static void is(Object x) {}
  static void is(One x) {}
  static void is(Two x) {}
  static void is(Up x) {}
  static void is(List<?> x) {}
}
interface Up { void up(); default void with() {} }
class One implements Up { int n;
  One() {}
  One(int n) {}
  One(One it) {}
  public void up() {} static One make() { return null; } One next() { return this; } static int by(One a, One b) { return 0; } int to(One b) { return 0; } }
class Two implements Up { public void up() {} String name; String name() { return name; } }
class Box<T> { T it; Box(T it) {} T get() { return it; } static <E> Box<E> of(E it) { return null; } <R> Box<R> map(Function<? super T, ? extends R> f) { return null; } Box<T> or(Supplier<? extends Box<T>> f) { return this; } }
class Pair<A, B> { A a; B b; static <A, B> Pair<A, B> of(A a, B b) { return null; } Pair<B, A> swap() { return null; } }
class A {
  static <T> T same(T it) { return it; }
  static <T> T pick(T a, T b) { return a; }
  static <T extends Up> T up(Class<T> of) { return null; }
  static <T> List<T> list(T... all) { return null; }
  static <K, V extends Comparable<V>> Map<K, V> sorted(Map<K, V> it) { return it; }
  void generics(One one, Two two) {
    is(same(one));
    is(same(1));
    pick(one, two).up();
    is(pick(one, two));
    is(up(One.class));
    is(list(one, one).get(0));
    is(Box.of(two).get());
    is(new Box<>(one).get());
    is(new Box<>(one).it);
    is(Pair.of(one, two).swap().a);
    is(Pair.of(one, two).swap().b);
    is(A.<Two>same(two));
    Box<One> box = new Box<>(new One(3));
    is(box.map(it -> new Two()).get());
    is(box.map(One::next).map(One::new).get());
    is(box.or(() -> Box.of(One.make())).get());
    for (var it : Map.of("a", one).entrySet()) { is(it.getKey()); is(it.getValue()); }
  }
  void streams(List<One> ones, Map<String, List<Two>> twos) {
    ones.stream().map(One::next).filter(it -> it.n > 0).forEach(it -> it.up());
    ones.stream().map(it -> it.n).forEach(it -> is(it));
    ones.stream().mapToInt(it -> it.n).forEach(it -> is(it));
    ones.stream().sorted(One::by).findFirst().get().up();
    ones.stream().sorted(One::to).findFirst().ifPresent(One::up);
    ones.stream().sorted(Comparator.comparing(it -> it.n)).toList().get(0).up();
    is(ones.stream().collect(Collectors.toList()).get(0));
    is(ones.stream().collect(Collectors.groupingBy(it -> it.n)).get(1).get(0));
    is(ones.stream().collect(Collectors.toMap(it -> it.n, Function.identity())).get(1));
    twos.values().stream().flatMap(List::stream).map(Two::name).forEach(K::is);
    twos.entrySet().stream().flatMap(it -> it.getValue().stream()).forEach(it -> it.name());
    is(twos.computeIfAbsent("a", it -> new ArrayList<>()).get(0));
    is(Stream.of(1, 2).map(it -> new One(it)).reduce((a, b) -> b).orElseThrow());
    is(Optional.of(new Two()).map(Two::name).orElse(""));
    One[] all = ones.toArray(One[]::new);
    is(Arrays.stream(all).toList().get(0));
    is(Arrays.asList(all).get(0));
    ones.forEach(One::new);
    Supplier<One> make = One::new;
    IntFunction<One> sized = One::new;
    Function<One, One> copy = One::new;
    is(make.get());
    BiFunction<One, One, Integer> to = One::to;
    BiFunction<One, One, Integer> by = One::by;
    Runnable r = super::toString;
    Function<Integer, int[]> array = int[]::new;
  }
  void targets(boolean z) {
    One one = z ? same(new One()) : null;
    List<One> none = Collections.emptyList();
    is(z ? none.get(0) : new One());
    Function<One, Function<Two, String>> curried = a -> b -> { a.up(); return b.name(); };
    is(curried.apply(null).apply(null));
    is(((Function<One, Two>) it -> { it.up(); return new Two(); }).apply(null));
    Supplier<Supplier<Two>> deep = () -> () -> new Two();
    deep.get().get().up();
    BinaryOperator<One> either = (One a, One b) -> a.next();
    is(either.apply(one, one));
    new Thread(() -> one.up()).start();
    var anon = new Two() { void extra() { up(); } };
    anon.extra();
    anon.name();
  }
}
