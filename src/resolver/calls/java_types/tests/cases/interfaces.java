//- p/A.java
package p;
interface Parent { default void go() {} default void stay() {} int SIZE = 1; }
interface Child extends Parent { default void go() {} String SIZE = ""; }
interface Third extends Child { default void go() {} }
class First implements Parent, Child {}
class Second implements Child, Parent {}
class Deep implements Parent, Third, Child {}
abstract class Top implements Parent {}
class Bottom extends Top implements Child {}
abstract class Own { public void go() {} }
class Mixed extends Own implements Parent, Child {}
interface Join extends Parent, Child {}
interface Plain { void go(); }
abstract class Both implements Plain, Child { public abstract void go(); }
interface Gen<T> { default void put(T x) {} }
interface Text extends Gen<String> { default void put(String x) {} }
class Put implements Gen<String>, Text {}
class A {
  void run(First a, Second b, Deep c, Bottom d, Mixed e, Join f, Both g, Put h) {
    a.go(); a.stay(); b.go(); c.go(); d.go(); e.go(); f.go(); g.go(); h.put("");
  }
  <T extends Parent & Child> void var(T x) { x.go(); x.stay(); }
  <T extends Child & Parent> void rav(T x) { x.go(); }
  <T extends Top & Child> void mix(T x) { x.go(); }
  void cast(Object x) { ((Parent & Child) x).go(); }
  void ref(First a) { Runnable r = a::go; }
}
