//! The rows of the graph: what was written comes back, and what no index writes is refused (review of #677).
use super::*;

#[test]
fn a_unit_comes_back_from_its_bytes() {
    let source = "package p;
import java.util.*;
class A<T extends Number & Comparable<T>> {
  int[] a = {1, 2}, b[];
  <X> List<? super X> m(Map<String, ? extends T>... all) throws Exception {
    for (var it : all) { switch (it.size()) { case 1 -> m(); default -> { break; } } }
    return new ArrayList<>() { public int size() { return super.size(); } };
  }
}";
    let unit = unit(source);
    let bytes = pack("p/A.java", &unit).expect("a unit is written");
    assert_eq!(unpack(&bytes), Some(unit));
    assert_eq!(unpack(b"another form"), None);
}

#[test]
fn a_deep_chain_of_calls_is_read_and_written() {
    // source: more links than a recursive format of serde_json accepts (its limit is 128 levels).
    let chain = ".a()".repeat(400);
    let unit = unit(&format!("class A {{ A a() {{ return this{chain}; }} }}"));
    let calls = unit.exprs.iter().filter(|it| matches!(it, Expr::Call(_)));
    assert_eq!(calls.count(), 400);
    assert_eq!(
        unpack(&pack("p/A.java", &unit).expect("a unit is written")),
        Some(unit)
    );
}

/// A frame of zstd that says `byte` so many times 128 KiB: four bytes for each (RFC 8878 §3.1.1.2, a block `RLE`).
fn repeated(byte: u8, blocks: usize) -> Vec<u8> {
    let window_of_128_kib = 7 << 3;
    let mut frame = vec![0x28, 0xB5, 0x2F, 0xFD, 0, window_of_128_kib];
    for at in 1..=blocks {
        let header = u32::from(at == blocks) | 1 << 1 | (128 * 1024) << 3;
        frame.extend(&header.to_le_bytes()[..3]);
        frame.push(byte);
    }
    frame
}

/// 1 TiB, more than the memory of any machine that runs this.
#[test]
fn a_row_that_expands_past_the_limit_is_refused_before_it_is_expanded() {
    let small = repeated(b' ', 1);
    assert_eq!(
        zstd::decode_all(&small[..]).map(|it| it.len()).ok(),
        Some(128 * 1024)
    );
    let bomb = repeated(b' ', 8 << 20);
    assert_eq!(unpack(&bomb), None);
    // Within the size of a row, and far past its own.
    assert_eq!(unpack(&small), None);
    // A window that the decoder would have to allocate: 2^31 bytes.
    let wide = [0x28, 0xB5, 0x2F, 0xFD, 0, (31 - 10) << 3, 1, 0, 0];
    assert_eq!(unpack(&wide), None);
}

/// The index reads no source past `MAX_PARSE_BYTES`; this one has that size, with the densest statement measured.
/// source: see `MAX_ROW`.
#[test]
fn the_largest_source_has_a_row() {
    let (head, tail) = ("class A { void a() { ", "} }");
    let count = (crate::parser::MAX_PARSE_BYTES as usize - head.len() - tail.len()) / 4;
    let unit = unit(&(head.to_owned() + &"a();".repeat(count) + tail));
    assert_eq!(unit.stmts.len(), count + 1);
    let bytes = pack("p/A.java", &unit).expect("a row");
    assert!(unpack(&bytes) == Some(unit));
}

/// What a generator writes again and again compresses up to ten thousand times: the row is then longer than its frame asks,
/// and never the one of a file that may call every name.
#[test]
fn a_source_that_repeats_itself_has_a_row() {
    for (head, each, tail) in [
        (
            "class A { void m(int i) { switch (i) { ",
            "case 1: ",
            "} } }",
        ),
        ("class A { ", "@B int a; ", "}"),
        ("", "import a.B; ", ""),
        ("class A { int a", ", a", "; }"),
    ] {
        for count in [500, 60_000] {
            let unit = unit(&(head.to_owned() + &each.repeat(count) + tail));
            let bytes = pack("p/A.java", &unit).expect("a row");
            assert!(unpack(&bytes) == Some(unit), "{each} {count}");
            assert!(bytes.len() < 200_000, "{each} {count}: {}", bytes.len());
        }
    }
}

/// Names that repeat into more than a row holds, and a type deeper than any that the parser gives: the row says that the
/// file may call every name.
#[test]
fn a_unit_without_a_row_is_written_as_a_file_that_may_call_every_name() {
    let anything = Some(unread("p/A.java", None));
    let typed = |ty: TypeRef| {
        let mut unit = unit("class A { int a; }");
        unit.types[0].fields[0].ty = ty;
        unpack(&pack("p/A.java", &unit).expect("a row"))
    };
    let of = |levels: usize| {
        let inner = |ty, _| TypeRef::Named(vec![("B".into(), vec![ty])]);
        typed((1..levels).fold(TypeRef::named("I"), inner))
    };
    assert!(of(512).is_some_and(|it| it.types.len() == 1 && !it.is_unread()));
    assert_eq!(of(513), anything);
    assert_eq!(typed(TypeRef::named(&"x".repeat(33 << 20))), anything);
    assert!(anything.is_some_and(|it| it.is_unread() && it.mentions == [ANY.into()]));
}

/// The reader of JSON takes 127 levels, and a tree of it took four for each of these.
#[test]
fn a_type_of_any_form_is_read_back_however_deep() {
    let deepest = (1..512).rev().map(|it| {
        let (open, close) = ("B<".repeat(it), ">".repeat(it));
        format!("class A {{ {open}I{close} f; }}")
    });
    let deepest = deepest
        .into_iter()
        .find(|it| parse_file_for_index(it, "p/A.java", Language::Java).is_ok());
    for source in [
        &deepest.expect("one is accepted")[..],
        "class A<T extends B<?> & C<? super T[]>> { a.M<K, int[][]>.E<? extends V>[] f; void m(int... x) { \
         try { var y = (A & B) z; } catch (E | F e) { } } }",
    ] {
        let unit = unit(source);
        let row = pack("p/A.java", &unit).expect("a row");
        assert!(unpack(&row) == Some(unit), "{source:.60}");
    }
}

/// Each type argument is an array of 250 dimensions. When `[]` made a level, these 40,000 in a source of 80 KB overflowed
/// the stack of this test; the release program read them.
#[test]
fn the_dimensions_of_an_array_are_no_levels() {
    let close = format!("{}>", "[]".repeat(250)).repeat(160);
    let unit = unit(&format!("class A {{ {}I{close} f; }}", "B<".repeat(160)));
    let read = unpack(&pack("p/A.java", &unit).expect("a row"));
    assert!(read == Some(unit));
}

/// Tokens that take what is not there, leave something, or go on from what is no name.
#[test]
fn tokens_that_make_no_type_are_refused() {
    let read = |text: &str| serde_json::from_str::<TypeRef>(text).ok();
    assert_eq!(read(r#"[{"N":["A",0]}]"#), Some(TypeRef::named("A")));
    for text in [
        "[]",
        r#"[{"A":1}]"#,
        r#"["I",{"A":0}]"#,
        r#"["I",{"A":256}]"#,
        r#"["I","I"]"#,
        r#"[{"N":["A",1]}]"#,
        r#"[{"M":["A",0]}]"#,
        r#"["I",{"M":["A",0]}]"#,
        r#"[{"All":18446744073709551615}]"#,
    ] {
        assert_eq!(read(text), None, "{text}");
    }
}

/// What a walk of the resolver would follow out of the unit, in a circle, or again and again.
#[test]
fn a_row_whose_indices_make_no_tree_is_refused() {
    let source = "class A { int a = 1 + 2; void m() { new A() { }; } static class B { } }";
    let damaged = |change: fn(&mut Unit)| {
        let mut unit = unit(source);
        assert!(unit.is_whole());
        change(&mut unit);
        assert!(!unit.is_whole());
        let text = serde_json::to_vec(&unit).expect("a text");
        let bytes = zstd::encode_all(&text[..], 1).expect("a frame");
        assert_eq!(unpack(&bytes), None);
    };
    fn sum(unit: &mut Unit) -> usize {
        let is_sum = |it: &Expr| matches!(it, Expr::Binary(..));
        unit.exprs.iter().position(is_sum).expect("a sum")
    }
    damaged(|it| it.types[1].parent = Some(1));
    damaged(|it| it.types[0].parent = Some(1));
    damaged(|it| it.types[1].parent = Some(9));
    damaged(|it| it.types[1].within = Some(9));
    damaged(|it| it.types[0].methods[0].mods = Mods::VARARGS);
    damaged(|it| it.types[0].methods[0].body = Some(99));
    damaged(|it| it.types[0].fields[0].init = Some(99));
    damaged(|it| {
        let at = sum(it);
        it.exprs[at] = Expr::Not(at as u32);
    });
    damaged(|it| {
        let at = sum(it);
        if let Expr::Binary(op, a, _) = it.exprs[at] {
            it.exprs[at] = Expr::Binary(op, a, a);
        }
    });
    damaged(|it| {
        for expr in &mut it.exprs {
            if let Expr::New(new) = expr {
                new.body = Some(0);
            }
        }
    });
    // A local type that no code holds: a walk starts where there is no type around, and another one reads each method.
    damaged(|it| {
        let id = it.stmts.len() as u32;
        it.stmts.push(Stmt::Block(vec![id]));
        let mut alone = it.types[0].clone();
        (alone.parent, alone.is_local) = (None, true);
        alone.fields.clear();
        alone.methods[0].body = Some(id);
        it.types.push(alone);
    });
    damaged(|it| {
        let mut alone = it.types[1].clone();
        alone.is_local = true;
        alone.methods = it.types[0].methods.clone();
        alone.methods[0].body = Some(99);
        it.types.push(alone);
    });
    damaged(|it| {
        let ty = it.types[1].extends[0].clone();
        it.named_by_annotations.push((Some(99), ty));
    });
    damaged(|it| {
        // Each holds the one before: no source nests so deep.
        let first = it.exprs.len() as u32;
        it.exprs.push(Expr::Null);
        it.exprs.extend((first..first + 2000).map(Expr::Not));
        it.types[0].fields[0].init = Some(first + 2000);
    });
}

/// The bound of the nesting is twice that of the parser: no source that it accepts comes near.
#[test]
fn the_deepest_source_that_the_parser_accepts_is_whole() {
    let nested = |open: &str, middle: &str, close: &str| {
        let text = |times: usize| {
            format!(
                "class A {{ void m() {{ {}{middle}{} }} }}",
                open.repeat(times),
                close.repeat(times)
            )
        };
        let read = |it: &usize| parse_file_for_index(&text(*it), "p/A.java", Language::Java).ok();
        let deepest = (1..crate::parser::MAX_TREE_DEPTH)
            .rev()
            .find_map(|it| read(&it));
        deepest
            .and_then(|it| it.java_unit)
            .expect("one is accepted")
    };
    for (open, middle, close) in [
        ("{", "", "}"),
        ("if (x) ", ";", ""),
        ("x: ", ";", ""),
        ("Runnable r = () -> {", "", "};"),
        ("new Object() { void m() { ", "", "} };"),
        ("class B { void m() { ", "", "} }"),
        ("int i = switch (1) { default -> { ", "", "} };"),
        ("try { } finally { ", "", "}"),
        ("for (;;) ", ";", ""),
    ] {
        assert!(nested(open, middle, close).is_whole(), "{open}");
    }
}

/// Review of #677: each row kept to its own bound, and nothing held what all of them take.
#[test]
fn the_rows_of_a_graph_have_a_bound_together() {
    const MB: usize = 1 << 20;
    let expanded = std::cell::Cell::new(0);
    let read = |rows: &[(usize, usize)], count: usize| {
        let all: Vec<_> = rows.iter().cycle().take(rows.len() * count).collect();
        let sizes: Vec<usize> = all.iter().map(|it| it.0).collect();
        expanded.set(0);
        let lengths = |some: std::ops::Range<usize>| {
            let some: Vec<u64> = all[some].iter().map(|it| it.1 as u64).collect();
            expanded.set(expanded.get() + some.iter().sum::<u64>());
            Ok(some)
        };
        within_all(&sizes, lengths).expect("no row fails")
    };
    // Rows as those of real sources: 13 times their size at most.
    assert_eq!(read(&[(10_000, 130_000), (500, 4_000)], 50_000), 100_000);
    // A few that a generator wrote, among them.
    assert_eq!(read(&[(128 * 1024, 32 * MB)], 16), 16);
    // 128 KB that expand to 32 MB, four hundred times: 12.5 GB.
    let most = read(&[(128 * 1024, 32 * MB)], 400);
    assert_eq!(most, (512 + 32 * 400 / 8) / 32);
    // Those past the bound are not expanded to learn that they are.
    assert!(expanded.get() <= ((most + 16) * 32 * MB) as u64);
    let row = pack("p/A.java", &unit("class A { }")).expect("a row");
    assert!(length(&row) > 100 && length(&repeated(b' ', 8 << 20)) == 0);
}
