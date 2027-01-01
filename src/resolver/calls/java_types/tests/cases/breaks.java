//- p/A.java
package p;
class A {
  Integer s; boolean c; int i;
  static void pick(String x) { }
  static void pick(Integer x) { }
  void t0(Object o) { while (!(o instanceof String s)) { l0: do { break l0; } while (true); { break; } } pick(s); }
  void t1(Object o) { while (!(o instanceof String s)) { l0: do { break l0; } while (true); break; } pick(s); }
  void t2(Object o) { while (!(o instanceof String s)) { do { break; } while (true); break; } pick(s); }
  void t3(Object o) { while (!(o instanceof String s)) { l0: { break l0; } break; } pick(s); }
  void t4(Object o) { while (!(o instanceof String s)) { l0: do { break l0; } while (c); break; } pick(s); }
  void t5(Object o) { while (!(o instanceof String s)) { l0: while (true) { break l0; } break; } pick(s); }
  void t6(Object o) { while (!(o instanceof String s)) { l0: for (;;) { break l0; } break; } pick(s); }
  void t7(Object o) { while (!(o instanceof String s)) { do { if (c) break; } while (true); break; } pick(s); }
  void t8(Object o) { while (!(o instanceof String s)) { { l0: do { if (c) break l0; } while (true); } break; } pick(s); }
  void t9(Object o) { while (!(o instanceof String s)) { { break; } } pick(s); }
  void t10(Object o) { while (!(o instanceof String s)) { try { if (c) throw new RuntimeException(); } catch (RuntimeException e) { break; } } pick(s); }
  void t11(Object o) { while (!(o instanceof String s)) { try { } finally { break; } } pick(s); }
  void t12(Object o) { while (!(o instanceof String s)) { i = 1; try { i = 2; } catch (RuntimeException e) { break; } } pick(s); }
  void t13(Object o) { while (!(o instanceof String s)) { l0: do { do { break l0; } while (true); } while (true); break; } pick(s); }
  void t14(Object o) { while (!(o instanceof String s)) { while (true) { break; } break; } pick(s); }
  void t15(Object o) { if (!(o instanceof String s)) { while (true) { break; } } pick(s); }
  void t16(Object o) { if (!(o instanceof String s)) { do { break; } while (true); } pick(s); }
  void t17(Object o) { if (!(o instanceof String s)) { l: for (;;) { break l; } } pick(s); }
  void t18(Object o) { if (!(o instanceof String s)) { while (true) { if (c) break; } } pick(s); }
  void t19(Object o) { if (!(o instanceof String s)) { l: { break l; } } pick(s); }
  void t20(Object o) { for (; !(o instanceof String s); ) { while (true) { break; } break; } pick(s); }
  void t21(Object o) { m: while (!(o instanceof String s)) { while (true) { break; } break m; } pick(s); }
  void t22(Object o) { m: while (!(o instanceof String s)) { while (true) { break m; } } pick(s); }
  void t23(Object o) { m: while (!(o instanceof String s)) { while (true) { if (c) break; } break; } pick(s); }
  void t24(Object o) { while (!(o instanceof String s)) { while (true) { if (c) break; i = 1; } break; } pick(s); }
  void t25(Object o) { while (!(o instanceof String s)) { if (c) { while (true) { break; } } break; } pick(s); }
  void t26(Object o) { while (!(o instanceof String s)) { switch (i) { case 1: break; default: return; } break; } pick(s); }
  void t27(Object o) { while (!(o instanceof String s)) { switch (i) { default: break; } break; } pick(s); }
  void t28(Object o) { while (!(o instanceof String s)) { for (; true; ) { break; } break; } pick(s); }
  void t29(Object o) { while (!(o instanceof String s)) { do { continue; } while (c); break; } pick(s); }
  void t30(Object o) { while (!(o instanceof String s)) { do { if (c) continue; return; } while (c); break; } pick(s); }
  void t31(Object o) { while (!(o instanceof String s)) { l: if (c) { break l; } else return; break; } pick(s); }
  void t32(Object o) { while (!(o instanceof String s)) { try { return; } catch (RuntimeException e) { } break; } pick(s); }
  void t33(Object o) { while (!(o instanceof String s)) { try { throw new RuntimeException(); } catch (RuntimeException e) { break; } } pick(s); }
  void t34(Object o) { while (!(o instanceof String s)) { try { return; } finally { i = 1; } } pick(s); }
  void t35(Object o) { while (!(o instanceof String s)) { switch (i) { case 1 -> { break; } default -> { return; } } break; } pick(s); }
  void t36(Object o) { if (!(o instanceof String s)) { switch (i) { case 1 -> { break; } default -> { return; } } } pick(s); }
  void t37(Object o) { if (!(o instanceof String s)) { do { continue; } while (c); } pick(s); }
  void t38(Object o) { while (!(o instanceof String s)) { try { if (c) i = 1; } catch (RuntimeException e) { i = 2; break; } } pick(s); }
  void t39(Object o) { l: while (c) { while (!(o instanceof String s)) { if (c) break l; } pick(s); } }
  void t40(Object o) { l: { if (!(o instanceof String s)) { while (true) { break l; } } pick(s); } }
  void t41(Object o) { while (!(o instanceof String s)) { switch (i) { case 1 -> { i = 2; } default -> { return; } } break; } pick(s); }
  void t42(Object o) { while (!(o instanceof String s)) { switch (i) { case 1 -> { return; } default -> { i = 2; } } break; } pick(s); }
  void t43(Object o) { while (!(o instanceof String s)) { switch (i) { case 1 -> i = 2; default -> { return; } } break; } pick(s); }
  void t44(Object o) { while (!(o instanceof String s)) { switch (i) { case 1 -> { return; } case 2 -> { break; } } break; } pick(s); }
  void t45(Object o) { while (!(o instanceof String s)) { switch (i) { default -> { break; } case 1 -> { return; } } break; } pick(s); }
  void t46(Object o) { while (!(o instanceof String s)) { switch (i) { default -> { } } break; } pick(s); }
  void t47(Object o) { while (!(o instanceof String s)) { try { try { { c = !c; } } finally { if (c) { throw new Error(); } else continue; } } catch (Error e3) { switch (i) { case 1 -> {  } case 2 -> {  } default -> { do { { } } while (c); } } break; } } pick(s); }
}
