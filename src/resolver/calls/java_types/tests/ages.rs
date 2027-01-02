//! What a call means under the release of Java that compiles the project. Each answer that is certain was compared on
//! 1 January 2027 with the bytecode of `javac` 21 under `--release` 8, 11, 17, 20 and 21, where it accepts the source.
use super::*;

const TEXT: &str = "package p; import java.nio.*; class Text {
  static void take(Integer it) {}
  static void take(Object it) {}
  static void view(Buffer it) {}
  static void view(ByteBuffer it) {}
  static void rank(Object it) {}
  static void rank(Comparable<?> it) {} }";

/// The first call of `source` in a module whose sources are for `release`.
fn first(source: &str, release: Option<u8>) -> String {
    let setting = release.map(|it| format!("<maven.compiler.source>{it}</maven.compiler.source>"));
    let pom = format!(
        "<project><artifactId>m</artifactId><properties>{}</properties></project>",
        setting.unwrap_or_default()
    );
    let sources = [
        ("m/pom.xml", pom.as_str()),
        ("m/src/main/java/p/A.java", source),
        ("m/src/main/java/p/Text.java", TEXT),
        (
            "m/src/main/java/q/Record.java",
            "package q; public class Record {\n  public static void note() {} }",
        ),
    ];
    let all = bound(&sources);
    let first = all.first().and_then(|it| it.split_once("-> "));
    first.map_or_else(String::new, |it| it.1.to_owned())
}

#[track_caller]
fn check_first(source: &str, expected: &[(Option<u8>, &str)]) {
    for (release, target) in expected {
        assert_eq!(first(source, *release), *target, "{release:?}");
    }
}

#[test]
fn a_method_younger_than_the_release_hides_no_older_one() {
    // For Java 17 it is `Bag.getFirst`, which gives an `Integer`; for Java 21 that of `ArrayList`, which gives a `String`.
    let bag = "package p; import java.util.*;
class Bag extends ArrayList<String> {
  Integer getFirst(Object... all) { return 1; } }
class A { void t(Bag it) { Text.take(it.getFirst()); } }";
    let expected = [
        (None, "Text.take:3?"),
        (Some(8), "Text.take:3?"),
        (Some(17), "Text.take:3?"),
        (Some(21), "Text.take:3"),
    ];
    check_first(bag, &expected);
    // For Java 20 it is that of `First`.
    let both = "package p; import java.util.*;
interface First { default String getFirst() { return null; } }
abstract class Both extends ArrayList<String> implements First {}
class A { void t(Both it) { it.getFirst(); } }";
    check_first(both, &[(None, "-?"), (Some(20), "-?"), (Some(21), "-")]);
    // `ByteBuffer.flip()` gives a `ByteBuffer` since Java 9; before, it is that of `Buffer`.
    let flip =
        "package p; import java.nio.*; class A { void t(ByteBuffer it) { Text.view(it.flip()); } }";
    let expected = [
        (None, "Text.view:5?"),
        (Some(8), "Text.view:5?"),
        (Some(11), "Text.view:5"),
    ];
    check_first(flip, &expected);
}

#[test]
fn a_member_that_java_21_has_no_more_leaves_a_doubt_before() {
    let stop = "package p; class A extends Thread {
  void stop(Object it) {}
  void t(Throwable it) { stop(it); } }";
    let expected = [
        (None, "A.stop:2?"),
        (Some(8), "A.stop:2?"),
        (Some(11), "A.stop:2"),
    ];
    check_first(stop, &expected);
}

#[test]
fn a_younger_member_of_a_superclass_hides_no_name_around_it() {
    let method = "package p; class A { void threadId() {}
  class Worker extends Thread { void t() { threadId(); } } }";
    check_first(method, &[(None, "-?"), (Some(17), "-?"), (Some(21), "-")]);
    // `Thread.Builder` came with Java 19.
    let class = "package p; class Builder { static void build() {} }
class A extends Thread { void t() { Builder.build(); } }";
    check_first(class, &[(None, "?"), (Some(17), "?")]);
}

#[test]
fn a_younger_type_of_the_api_is_not_the_one_of_an_import_on_demand() {
    // For Java 14 and after the name is ambiguous, and the source does not compile.
    let own = "package p; import q.*; class A { void t() { Record.note(); } }";
    check_first(own, &[(None, "Record.note:2"), (Some(11), "Record.note:2")]);
    let unread = "package p; import org.lib.*; class A { void t(Record it) { Text.rank(it); } }";
    check_first(
        unread,
        &[(Some(11), "Text.rank:6?"), (Some(17), "Text.rank:6")],
    );
}

#[test]
fn a_younger_supertype_of_an_old_type_is_likely() {
    // `StringBuilder` is a `Comparable` since Java 11.
    let link = "package p; class A { void t(StringBuilder it) { Text.rank(it); } }";
    let expected = [
        (None, "Text.rank:6?"),
        (Some(8), "Text.rank:6?"),
        (Some(11), "Text.rank:7"),
    ];
    check_first(link, &expected);
}

#[test]
fn a_younger_member_without_an_older_rival_is_certain() {
    // The program compiles, so that its release has the method.
    let of =
        "package p; import java.util.*; class A { void t() { Text.take(List.of(1).get(0)); } }";
    check_first(of, &[(None, "Text.take:2"), (Some(8), "Text.take:2")]);
    let slice = "package p; import java.nio.*; class A { void t(ByteBuffer it) { Text.view(it.slice()); } }";
    check_first(slice, &[(None, "Text.view:5"), (Some(8), "Text.view:5")]);
}

/// Three modules, each with its own release, in one graph: the walk of one leaves nothing to the next.
#[test]
fn each_module_has_the_api_of_its_own_release() {
    let source = "package p; import java.util.*; class Text {
  static void take(Integer it) {}
  static void take(Object it) {}
  void t(Bag it) { take(it.getFirst()); } }
class Bag extends ArrayList<String> {
  Integer getFirst(Object... all) { return 1; } }";
    let check = |builds: &[(&str, &str)], expected: [&str; 3]| {
        let sources = ["a", "b", "c"].map(|it| (format!("{it}/src/main/java/p/Text.java"), source));
        let sources = sources.iter().map(|it| (it.0.as_str(), it.1));
        let all: Vec<_> = builds.iter().copied().chain(sources).collect();
        let found = bound(&all);
        let found = found.iter().filter_map(|it| it.split_once("take -> "));
        assert_eq!(found.map(|it| it.1).collect::<Vec<_>>(), expected);
    };
    let (old, young) = ("Text.take:3?", "Text.take:3");
    let pom = |name: &str, settings: &str| {
        format!("<project><parent><artifactId>root</artifactId></parent><artifactId>{name}</artifactId><properties>{settings}</properties></project>")
    };
    let root = "<project><artifactId>root</artifactId><properties><jdk>21</jdk><maven.compiler.source>${jdk}</maven.compiler.source></properties></project>";
    let (a, b, c) = (pom("a", ""), pom("b", "<jdk>17</jdk>"), pom("c", ""));
    let maven = [
        ("pom.xml", root),
        ("a/pom.xml", &*a),
        ("b/pom.xml", &*b),
        ("c/pom.xml", &*c),
    ];
    check(&maven, [young, old, young]);
    // Without the parent, no one knows what it asks for.
    check(&maven[1..], [old, old, old]);
    let gradle = [
        ("build.gradle", "subprojects { sourceCompatibility = 21 }"),
        ("a/build.gradle", ""),
        ("b/build.gradle", "compileJava { options.release = 17 }"),
        ("c/build.gradle", ""),
    ];
    check(&gradle, [young, old, young]);
}

/// Review of #677: `ExecutorService` is an `AutoCloseable` since Java 19, and each way to it in a diamond of interfaces kept
/// that fact, twice as many at each layer.
#[test]
fn a_younger_supertype_is_one_fact_whatever_the_ways_to_it() {
    let layers = |count: usize| {
        let each = (1..=count).map(|it| {
            let below = it - 1;
            format!("interface B{it} extends D{below} {{}} interface C{it} extends D{below} {{}} interface D{it} extends B{it}, C{it} {{}}\n")
        });
        let all: String = each.collect();
        format!("package p; class A {{ static void on(Object o) {{}}\n static void on(AutoCloseable o) {{}}\n void t(D{count} it) {{ on(it); }} }}\ninterface D0 extends java.util.concurrent.ExecutorService {{}}\n{all}")
    };
    for count in [0, 1, 40] {
        let expected = [(Some(17), "A.on:1?"), (Some(21), "A.on:2")];
        check_first(&layers(count), &expected);
    }
}
