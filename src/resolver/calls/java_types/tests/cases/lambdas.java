//- p/A.java
package p;
import java.util.function.*;
interface Text { void take(String v); }
interface Num { void take(Integer v); }
interface Prim { void take(int v); }
interface GiveText { Object take(String v); }
interface GiveNum { String take(Integer v); }
interface Wide { Object take(String v); }
interface Narrow { String take(String v); }
interface Many { void take(String... v); }
interface Arr { void take(String[] v); }
class A {
  static void pick(Text x) {}
  static void pick(Num x) {}
  static void back(Num x) {}
  static void back(Text x) {}
  static void boxed(Prim x) {}
  static void boxed(Num x) {}
  static void gives(GiveText x) {}
  static void gives(GiveNum x) {}
  static void best(Wide x) {}
  static void best(Narrow x) {}
  static void uses(Consumer<String> x) {}
  static void uses(Function<Integer, String> x) {}
  static void lower(Consumer<? super String> x) {}
  static void lower(IntConsumer x) {}
  static <T> void open(Function<T, String> x) {}
  static <T> void open(ToIntFunction<T> x) {}
  static void dims(Arr x) {}
  static void dims(Text x) {}
  void run() {
    pick((Integer v) -> {});
    pick((String v) -> {});
    back((Integer v) -> {});
    back((String v) -> {});
    boxed((int v) -> {});
    boxed((Integer v) -> {});
    gives((String v) -> "");
    gives((Integer v) -> "");
    best((String v) -> "");
    uses((String v) -> {});
    uses((Integer v) -> "");
    lower((String v) -> {});
    lower((int v) -> {});
    open((String v) -> "");
    open((String v) -> 1);
    dims((String[] v) -> {});
    dims((String v) -> {});
  }
}
