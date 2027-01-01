//! The methods that code without a source calls. Each case was compiled with the processor that it names, on 31 December
//! 2026, and the calls of the generated classes read in the bytecode.
use super::resolved;
use crate::graph_store::java_units::Doubt;

/// `Class.method:line` of each method of the sources whose callers may not all be there, in the order of the names.
fn doubted(sources: &[(&str, &str)]) -> Vec<String> {
    let (found, _, nodes) = resolved(sources);
    let annotated = found.doubts.iter().filter(|it| *it.1 == Doubt::Annotated);
    let named = annotated.map(|(id, _)| {
        let name = id.split_once(".java::").map_or("", |it| it.1);
        let words = name
            .split("::")
            .map(|it| it.split('#').next().unwrap_or(it));
        format!(
            "{}:{}",
            words.collect::<Vec<_>>().join("."),
            nodes[id.as_str()]
        )
    });
    let mut named: Vec<String> = named.collect();
    named.sort();
    named
}

/// MapStruct 1.6.3 writes `UserMapImpl`: it reads each property of `User`, and of the class of each property, and builds
/// a `UserDto` by its builder.
#[test]
fn an_implementation_that_a_processor_writes_reads_the_properties_of_its_signatures() {
    let mapper = "package p;
@org.mapstruct.Mapper
interface UserMap extends BaseMap<User, UserDto> {}
interface BaseMap<S, T> {
  T to(S it);
  default String trim(String it) { return it; }
}
";
    let from = "package p;
class User {
  public String getName() { return \"\"; }
  public java.util.List<Part> getParts() { return null; }
  public String describe() { return \"\"; }
  public boolean issue() { return true; }
}
class Part {
  public int getSize() { return 1; }
  public int weigh(int it) { return it; }
}
class Other {
  public int getSize() { return 1; }
}
";
    let to = "package p;
class UserDto {
  static Builder builder() { return new Builder(); }
  static UserDto of(String name) { return null; }
  static class Builder {
    Builder name(String it) { return this; }
    UserDto build() { return null; }
    void reset(int a, int b) {}
  }
}
";
    let found = doubted(&[
        ("p/M.java", mapper),
        ("p/User.java", from),
        ("p/UserDto.java", to),
    ]);
    let expected = [
        "BaseMap.to:5",
        "BaseMap.trim:6",
        "Part.getSize:9",
        "User.getName:3",
        "User.getParts:4",
        "UserDto.Builder.build:7",
        "UserDto.Builder.name:6",
        "UserDto.builder:3",
    ];
    assert_eq!(found, expected);
}

/// Avaje Jsonb, Micronaut and RecordBuilder read and set the properties of the class that carries the annotation, those
/// that it inherits included. An annotation of the language is read by nobody.
#[test]
fn the_properties_of_an_annotated_class_are_read() {
    let source = "package p;
@io.avaje.jsonb.Json class A extends Base {
  private int size;
  A(int size) {}
  public String getName() { return \"\"; }
  public int size() { return size; }
  public void size(int it) {}
  public int count() { return 1; }
  private int getHidden() { return 1; }
}
class Base { public void setId(int id) {} Base() {} }
@Deprecated class B { public String getName() { return \"\"; } }
@Value.Immutable abstract class C { abstract int size(); }
";
    let expected = [
        "A.A:4",
        "A.getName:5",
        "A.size:6",
        "A.size:7",
        "Base.setId:11",
        "C.size:13",
    ];
    assert_eq!(doubted(&[("p/A.java", source)]), expected);
    let documented = "package p;
import net.jcip.annotations.Immutable;
@Immutable abstract class C { abstract int size(); }
";
    assert!(doubted(&[("p/C.java", documented)]).is_empty());
}

/// Lombok 1.18.36.
#[test]
fn lombok_calls_the_methods_that_the_source_writes() {
    let source = "package p;
import lombok.*;
@Data class A {
  int size; static int all;
  public int getSize() { return size; }
  public int getAll() { return all; }
  public int other() { return 1; }
}
@ToString class B {
  @ToString.Include int more() { return 1; }
  int plain() { return 1; }
}
class C {
  @Builder C(int a) {}
  C(int a, int b) {}
  @Builder(builderMethodName = \"from\", builderClassName = \"F\") static C of(int a) { return null; }
}
@Value @With class D {
  int a; int b; int c = 1;
  D(int a, int b) { this.a = a; this.b = b; }
  D(int a) { this(a, 1); }
}
@Builder(toBuilder = true) @AllArgsConstructor class E {
  int a;
  static class EBuilder { EBuilder a(int it) { return this; } EBuilder twice() { return this; } }
}
class F { @lombok.experimental.Delegate G it; }
class G extends H { public void one() {} }
class H { public void two() {} private void three() {} }
";
    let expected = [
        "A.getSize:5",
        "B.more:10",
        "C.C:14",
        "C.of:16",
        "D.D:20",
        "E.EBuilder.a:25",
        "G.one:28",
        "H.two:29",
    ];
    assert_eq!(doubted(&[("p/A.java", source)]), expected);
}

/// Cleanup: "calls close() at the end of the current scope", or the method that it names.
#[test]
fn a_cleanup_calls_the_method_that_ends_the_use() {
    let source = "package p;
import lombok.Cleanup;
class A {
  void t() { @Cleanup A a = new A(); @Cleanup(\"end\") A b = a; }
  void close() {} void end() {} void other() {}
}
";
    let (found, ..) = resolved(&[("p/A.java", source)]);
    let named = found.doubts.iter().filter(|it| *it.1 == Doubt::Mentioned);
    let named: Vec<&str> = named.map(|it| it.0.as_str()).collect();
    assert_eq!(named.len(), 2);
    assert!(named[0].contains("::close#") && named[1].contains("::end#"));
}

/// AutoValue 1.11.0 compares the values of each property.
#[test]
fn a_class_that_a_processor_writes_compares_the_values_of_its_properties() {
    let source = "package p;
@com.google.auto.value.AutoValue
abstract class Money {
  abstract Unit unit();
}
class Unit {
  public int hashCode() { return 1; }
  public boolean equals(Object it) { return true; }
  public int other(int it) { return it; }
}
class Free { public int hashCode() { return 1; } }";
    let found = doubted(&[("p/A.java", source)]);
    let of_unit: Vec<&str> = found
        .iter()
        .map(String::as_str)
        .filter(|it| !it.starts_with("Money"))
        .collect();
    assert_eq!(of_unit, ["Unit.equals:8", "Unit.hashCode:7"]);
}

/// MapStruct 1.6.3 writes `it.hasName()`, and maps `it.part` by `getSize()` and `setSize()`.
#[test]
fn a_processor_asks_for_a_presence_and_follows_a_public_field() {
    let source = "package p;
@org.mapstruct.Mapper
interface M { Out to(In it); }
class In {
  public Part part;
  public String getName() { return null; }
  public boolean hasName() { return true; }
}
class Part {
  public String getSize() { return null; }
  public int weigh() { return 1; }
}
class Out { public Piece part; }
class Piece { public void setSize(String it) {} }";
    let found = doubted(&[("p/M.java", source)]);
    let found: Vec<&str> = found.iter().map(String::as_str).collect();
    assert_eq!(
        found,
        [
            "In.getName:6",
            "In.hasName:7",
            "M.to:3",
            "Part.getSize:10",
            "Piece.setSize:14"
        ]
    );
}
