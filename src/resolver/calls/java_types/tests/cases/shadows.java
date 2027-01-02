//- p/Local.java
package p;
public class Local {
  public static void pick(String s) { }
  public static void none() { }
  public static void own(String s) { }
  public static String NAME = "";
}
//- p/A.java
package p;
import static ext.Api.pick;
import static ext.Api.none;
import static p.Local.*;
class A {
  void t(String s) { pick(s); none(); own(s); }
}
