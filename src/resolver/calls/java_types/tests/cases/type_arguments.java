//- p/A.java
package p;
class Base {}
class Leaf extends Base {}
class Other {}
interface Named {}
class Both extends Base implements Named {}
class A {
  static <T extends Base> String pick(Leaf x) { return ""; }
  static String pick(Base x) { return ""; }
  static <T> void arity(Leaf x) {}
  static <T, U> void arity(Base x) {}
  static <T extends Comparable<T>> void self(Leaf x) {}
  static void self(Base x) {}
  static <T extends Base & Named> void both(Leaf x) {}
  static void both(Base x) {}
  static <T, U extends T> void two(Leaf x) {}
  static void two(Base x) {}
  <T extends Base> A(Leaf x) {}
  A(Base x) {}
  static void plain(Leaf x) {}
  static void plain(Base x) {}
  void run(Leaf l) {
    A.<Other>pick(l);
    A.<Base>pick(l);
    A.<Leaf>pick(l);
    pick(l);
    A.<Leaf>arity(l);
    A.<Leaf, Leaf>arity(l);
    A.<String>self(l);
    A.<Other>self(l);
    A.<Both>both(l);
    A.<Base>both(l);
    A.<Base, Leaf>two(l);
    A.<Leaf, Base>two(l);
    A.<Other>plain(l);
    A.<Other, Leaf>plain(l);
    new <Base>A(l);
    new <Other>A(l);
  }
}
