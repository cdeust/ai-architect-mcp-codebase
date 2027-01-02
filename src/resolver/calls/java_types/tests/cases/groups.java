//- p/A.java
package p;
class A {
  String x;
  String y;
  static void pick(String s) { }
  static void pick(Integer i) { }
  static void pick(Long i) { }
  void one(Object o) {
    switch (o) {
      case Integer x: pick(x); break;
      default: pick(x);
    }
  }
  void two(Object o) {
    switch (o) {
      case Integer x when x > 1: pick(x); break;
      case Long x: pick(x); break;
      default: pick(x);
    }
  }
  void three(Object o, int i) {
    switch (i) {
      case 1:
        if (!(o instanceof Integer x)) break;
        pick(x);
        break;
      case 2:
        pick(x);
        Integer y = 1;
        pick(y);
      default:
        y = 2;
        pick(y);
    }
    pick(y);
  }
  void four(Object o, Object q) {
    switch (o) {
      case Integer i when q instanceof Long x: pick(x); break;
      default: pick(x);
    }
  }
  void five(Object o) {
    switch (o) {
      case Integer x -> pick(x);
      default -> pick(x);
    }
  }
  record R(Integer x, Long y) { }
  void six(Object o) {
    switch (o) {
      case R(var x, var y): pick(x); pick(y); break;
      default: pick(x); pick(y);
    }
  }
}
