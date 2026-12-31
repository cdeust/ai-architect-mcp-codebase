//! JLS §18: what a generic call gives.
use super::check;

#[test]
fn a_chain_of_streams_keeps_the_type_of_its_elements() {
    check(
        "package p;
import java.util.*;
import java.util.stream.*;
class A {
  String name() { return \"\"; }
  List<A> parts() { return null; }
  void m(Object o) {}
  void m(String o) {}
  void m(A o) {}
  void t(List<A> list, Map<String, List<A>> map) {
    list.stream().map(a -> a.name()).forEach(x -> m(x));
    list.stream().flatMap(a -> a.parts().stream()).filter(a -> a != null).forEach(this::m);
    m(list.stream().map(A::name).collect(Collectors.joining()));
    for (var e : map.entrySet()) { m(e.getKey()); m(e.getValue().get(0)); }
    list.stream().collect(Collectors.toMap(A::name, a -> a)).forEach((k, v) -> { m(k); v.name(); });
    m(list.stream().findFirst().orElseThrow());
    list.stream().collect(Collectors.groupingBy(A::name)).values().forEach(v -> v.get(0).parts());
    list.sort(Comparator.comparing(A::name).thenComparing(a -> a.name()));
  }
}",
        &[
            "11 name -> A.name:5",
            "11 m -> A.m:8",
            "12 parts -> A.parts:6",
            "12 m -> A.m:9",
            "13 m -> A.m:8",
            "13 name -> A.name:5",
            "14 m -> A.m:8",
            "14 m -> A.m:9",
            "15 name -> A.name:5",
            "15 m -> A.m:8",
            "15 name -> A.name:5",
            "16 m -> A.m:9",
            "17 name -> A.name:5",
            "17 parts -> A.parts:6",
            "18 name -> A.name:5",
            "18 name -> A.name:5",
        ],
    );
}

#[test]
fn a_wildcard_is_read_as_its_bound() {
    check(
        "package p;
import java.util.*;
class A<T extends CharSequence> {
  T get() { return null; }
  void m(Object o) {}
  void m(CharSequence o) {}
  void m(int o) {}
  void t(List<?> any, List<? extends A<?>> list, List<? super String> up) {
    m(any.get(0)); m(list.get(0).get()); m(up.get(0));
    any.forEach(x -> m(x));
    Iterator<?> it = any.iterator(); m(it.next());
  }
}",
        &[
            "9 m -> A.m:5",
            "9 m -> A.m:6",
            "9 get -> A.get:4",
            "9 m -> A.m:5",
            "10 m -> A.m:5",
            "11 m -> A.m:5",
        ],
    );
}

#[test]
fn the_target_fixes_what_the_arguments_leave_open() {
    check(
        "package p;
import java.util.*;
class A {
  static <T> T id(T x) { return x; }
  static <T> List<T> none() { return null; }
  void m(List<String> l) {}
  void m(int x) {}
  void n(Object x) {}
  void n(Integer x) {}
  void t() { m(none()); m(new ArrayList<>()); m(id(1)); n(id(2)); n(true ? 1 : 2); }
}",
        &[
            "10 m -> A.m:6",
            "10 none -> A.none:5",
            "10 m -> A.m:6",
            "10 m -> A.m:7",
            "10 id -> A.id:4",
            "10 n -> A.n:9",
            "10 id -> A.id:4",
            "10 n -> A.n:9",
        ],
    );
}
