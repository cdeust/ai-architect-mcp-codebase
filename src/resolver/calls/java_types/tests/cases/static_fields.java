//- p/One.java
package p;
public class One { public static final Integer VALUE = 1; public static final Integer ALONE = 1; public final Integer OWN = 1; static final Integer SHUT = 1; }
//- p/Two.java
package p;
public class Two { public static final String VALUE = ""; public static final String OWN = ""; public static final String SHUT = ""; public static String VALUE() { return ""; } }
//- q/A.java
package q;
import static p.One.*;
import static p.Two.VALUE;
import static p.Two.*;
class A {
  static void pick(Integer x) {}
  static void pick(String x) {}
  void run() { pick(VALUE); pick(ALONE); pick(OWN); pick(SHUT); pick(VALUE()); }
  void hides(Integer VALUE) { pick(VALUE); }
}
//- q/B.java
package q;
import static p.Two.VALUE;
import static p.One.*;
class B {
  static void pick(Integer x) {}
  static void pick(String x) {}
  void run() { pick(VALUE); }
}
