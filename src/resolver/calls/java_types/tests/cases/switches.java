//- p/A.java
package p;
class A {
  static void sw(byte b) { }
  static void sw(int b) { }
  static void sw(Object b) { }
  static void rf(String b) { }
  static void rf(CharSequence b) { }
  static void rf(Object b) { }
  void one(int i, byte b) { sw(switch (i) { case 0 -> b; default -> 1; }); }
  void two(int i, byte b) { sw(switch (i) { case 0 -> b; default -> b; }); }
  void three(boolean i, byte b) { sw(i ? b : 1); }
  void four(int i, byte b) { var x = switch (i) { case 0 -> b; default -> 1; }; sw(x); }
  void five(int i, String b, StringBuilder c) { rf(switch (i) { case 0 -> b; default -> c; }); }
  void six(int i, String b) { rf(switch (i) { case 0 -> b; default -> null; }); }
  void seven(int i, byte b) { sw((switch (i) { case 0 -> b; default -> 1; })); }
  void eight(int i, byte b) { sw(true ? switch (i) { case 0 -> b; default -> 1; } : b); }
  void nine(int i, byte b) { sw(switch (i) { case 0 -> b; default -> null; }); }
}
