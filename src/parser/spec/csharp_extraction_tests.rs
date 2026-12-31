//! What the C# walker writes down (ADR-0069).

use std::collections::BTreeSet;

use super::guard_grammar::{node_types_json, parse_node_types};
use crate::parser::{parse_file, Language, ParseResult, LABEL_CALL_SITE};

fn parse(source: &str) -> ParseResult {
    parse_file(source, "A.cs", Language::CSharp).expect("a C# file")
}

/// The nodes other than call sites: `{label} {id after the file} {visibility}`.
fn symbols(read: &ParseResult) -> Vec<String> {
    let all = read.nodes.iter().filter(|it| it.label != LABEL_CALL_SITE);
    let line = |it: &crate::parser::ExtractedNode| {
        let id = it.qualified_name.trim_start_matches("A.cs::");
        format!("{} {id} {}", it.label, it.visibility)
    };
    all.map(|it| line(it).trim_end().to_string()).collect()
}

fn of<'r>(read: &'r ParseResult, id: &str, property: &str) -> &'r str {
    let found = read.nodes.iter().find(|it| it.qualified_name == id);
    let node = found.unwrap_or_else(|| panic!("no {id} in {:?}", symbols(read)));
    let value = node.properties.iter().find(|(name, _)| name == property);
    value.map_or("", |(_, value)| value)
}

/// Each call: `{line} {name} {value it is made on} {shape}`.
fn calls(read: &ParseResult) -> Vec<String> {
    let sites = read.nodes.iter().filter(|it| it.label == LABEL_CALL_SITE);
    let line = |id: &str, line: u64| {
        let part = |name: &str| of(read, id, name).to_string();
        let (name, on, shape) = (
            part("callee_name"),
            part("receiver_hint"),
            part("callee_shape"),
        );
        format!("{line} {name} [{on}] {shape}")
    };
    sites
        .map(|it| line(&it.qualified_name, it.start_line))
        .collect()
}

/// The kinds and the fields that the walker names are those of the grammar: a wrong one reads nothing, in silence.
#[test]
fn csharp_kinds_are_real() {
    let (kinds, fields) = parse_node_types(node_types_json(Language::CSharp));
    let sources = [
        include_str!("csharp.rs"),
        include_str!("walkers/csharp/mod.rs"),
        include_str!("walkers/csharp/bodies.rs"),
        include_str!("walkers/csharp/declarations.rs"),
        include_str!("walkers/csharp/members.rs"),
        include_str!("walkers/csharp/scope.rs"),
        include_str!("walkers/csharp/targets.rs"),
        include_str!("walkers/csharp/text.rs"),
    ];
    // The properties of the nodes of the graph.
    let ours = [
        "bases",
        "callee_name",
        "callee_shape",
        "code_context",
        "entry_kind",
        "is_glob",
        "is_async",
        "lsp_col",
        "parse_tree_too_deep",
        "receiver_hint",
        "receiver_hint_via",
        "receiver_type",
        "return_type",
        "signature",
        "target_type",
        "trait_name",
        "type_annotation",
    ];
    let mut read = 0;
    let mut wrong = BTreeSet::new();
    for source in sources {
        let words = source.split('"').skip(1).step_by(2);
        let is_kind =
            |it: &&str| it.contains('_') && it.chars().all(|c| c.is_ascii_lowercase() || c == '_');
        for word in words.filter(is_kind).filter(|it| !ours.contains(it)) {
            read += 1;
            if !kinds.contains(word) && !fields.contains(word) {
                wrong.insert(word);
            }
        }
        for call in ["child_by_field_name(\"", "field(\""] {
            let named = source
                .split(call)
                .skip(1)
                .filter_map(|it| it.split('"').next());
            wrong.extend(named.filter(|it| !fields.contains(*it)));
        }
    }
    assert!(read > 100, "the words of the walker were read: {read}");
    assert_eq!(wrong, BTreeSet::new());
}

const ORDERS: &str = "\
global using System.Text;
using static System.Math;
using Json = System.Text.Json;
namespace Shop.Orders;

public partial class Order<T>(int id) : Base<T>(id), IOrder where T : struct, IItem
{
    private readonly List<T> _items = Load();
    public string Name { get; set; }
    public int Count => _items.Count;
    public T this[int at] => _items[at];
    public event EventHandler Changed;
    public Order(string name) : this(name.Length) { }
    ~Order() { }
    public static Order<T> operator +(Order<T> a, T b) => a;
    public static implicit operator int(Order<T> it) => 1;
    void IOrder.Close() { }
    internal async Task<int> AddAsync(T item, int times = 1, params string[] notes) { int Inner() => 1; }
    void AddAsync(T? item) { }
    private enum State { Open }
    struct Line { }
}
public interface IOrder { void Close(); int Size { get; } }
public delegate Task<int> Made<T>(T item);
record Point(int X);
static class Extensions
{
    public static int Twice(this int n) => n;
    extension(string text) { public bool IsLong() => true; }
}
";

#[test]
fn each_declaration_is_a_symbol_with_its_visibility() {
    let read = parse(ORDERS);
    assert_eq!(read.error_ranges, []);
    let expected = "\
Import global-using@1:System.Text
Import using-static@2:System.Math
Import using-alias@3:System.Text.Json
Module Shop.Orders
Struct Shop.Orders::Order public
Method Shop.Orders::Order::.ctor public
Field Shop.Orders::Order::_items private
Field Shop.Orders::Order::Name public
Method Shop.Orders::Order::Count public
Method Shop.Orders::Order::this[] public
Field Shop.Orders::Order::Changed public
Method Shop.Orders::Order::Order public
Method Shop.Orders::Order::~Order private
Method Shop.Orders::Order::operator + public
Method Shop.Orders::Order::implicit operator int public
Method Shop.Orders::Order::Close public
Method Shop.Orders::Order::AddAsync internal
Function Shop.Orders::Order::AddAsync::Inner private
Method Shop.Orders::Order::AddAsync@19 private
Enum Shop.Orders::Order::State private
Variant Shop.Orders::Order::State::Open
Struct Shop.Orders::Order::Line private
Trait Shop.Orders::IOrder public
Method Shop.Orders::IOrder::Close public
Method Shop.Orders::IOrder::Size public
TypeAlias Shop.Orders::Made
Struct Shop.Orders::Point internal
Field Shop.Orders::Point::X public
Struct Shop.Orders::Extensions internal
Method Shop.Orders::Extensions::Twice public
Method Shop.Orders::Extensions::IsLong public";
    let found = symbols(&read);
    assert_eq!(found, expected.lines().collect::<Vec<_>>());
}

#[test]
fn a_signature_says_what_a_call_needs() {
    let read = parse(ORDERS);
    let signature =
        |id: &str| of(&read, &format!("A.cs::Shop.Orders::{id}"), "signature").to_string();
    assert_eq!(
        signature("Order"),
        "partial primary <T:struct&IItem>(int id)"
    );
    assert_eq!(signature("Order::Count"), "property ()");
    assert_eq!(signature("Order::Order"), "constructor (string name)");
    assert_eq!(
        signature("Order::AddAsync"),
        "(T item, int times=, params string[] notes)"
    );
    assert_eq!(signature("Order::AddAsync@19"), "(T? item)");
    assert_eq!(signature("Order::Line"), "struct ()");
    assert_eq!(signature("Extensions::Twice"), "static (this int n)");
    assert_eq!(signature("Extensions::IsLong"), "(this string text)");
    let property =
        |id: &str, name: &str| of(&read, &format!("A.cs::Shop.Orders::{id}"), name).to_string();
    assert_eq!(property("Order", "bases"), "Base<T>,IOrder");
    assert_eq!(property("Order::Close", "trait_name"), "IOrder");
    assert_eq!(
        property("Made", "target_type"),
        "delegate <T>(T item)Task<int>"
    );
}

/// The members of a type of the file, whose code is `body`.
fn in_a_method(body: &str) -> Vec<String> {
    calls(&parse(&format!(
        "class A {{\nvoid F(Order o, int n) {{\n{body}\n}}\nvoid G() {{ }}\n}}\n"
    )))
}

#[test]
fn a_call_says_the_value_it_is_made_on_and_its_arguments() {
    assert_eq!(
        in_a_method("o.Add(1, \"a\");"),
        ["3 Add [:Order] member(:int;:string)"]
    );
    assert_eq!(
        in_a_method("F(o, times: 2);"),
        ["3 F [] direct(:Order;times~:int)"]
    );
    assert_eq!(
        in_a_method("o.Lines[0].Sum<int>();"),
        ["3 Sum [:Order|.Lines|[]] member<int>()"]
    );
    assert_eq!(
        in_a_method("var x = await o.Load(); x.Run();")[1],
        "3 Run [:Order|.Load(0)|await] member()"
    );
    assert_eq!(
        in_a_method("foreach (var it in o.All) it.Run();"),
        ["3 Run [:Order|.All|each] member()"]
    );
    assert_eq!(
        in_a_method("if (n is Line line) line.Run();"),
        ["3 Run [:Line] member()"]
    );
    assert_eq!(
        in_a_method("o?.Next?.Run();"),
        ["3 Run [:Order|.Next] member()"]
    );
    assert_eq!(
        in_a_method("base.F(null, n);"),
        ["3 F [base] member(null;:int)"]
    );
    assert_eq!(
        in_a_method("Path.Join(n ?? 1);"),
        ["3 Join [=Path] member(:int|??)"]
    );
}

#[test]
fn a_creation_names_the_type_that_its_place_asks_for() {
    assert_eq!(
        in_a_method("var x = new Line(o);"),
        ["3 Line [:Line] new(:Order)"]
    );
    assert_eq!(
        in_a_method("Line x = new(o);"),
        ["3 Line [:Line] new(:Order)"]
    );
    assert_eq!(in_a_method("Line? x = new();"), ["3 Line [:Line?] new()"]);
    let nested = in_a_method("var x = new List<Line> { new(1) };");
    assert_eq!(nested[1], "3 new [:List<Line>|in.0.Add(1)] new(:int)");
    assert_eq!(
        in_a_method("o.Add(new(1));")[1],
        "3 new [:Order|in.0.Add(1)] new(:int)"
    );
}

#[test]
fn a_function_written_in_place_says_its_parameters_and_binds_them() {
    let found = in_a_method("o.Each(it => it.Run(), (a, b) => a + b);");
    let taker = ":Order|in.0.Each(λ1;λ2=)|λ0";
    assert_eq!(
        found,
        [
            "3 Each [:Order] member(λ1;λ2=)".to_string(),
            format!("3 Run [{taker}] member()")
        ]
    );
    assert_eq!(
        in_a_method("o.Each(() => { n++; });"),
        ["3 Each [:Order] member(λ0!)"]
    );
    assert_eq!(
        in_a_method("o.Each((Line it) => it.Run());")[1],
        "3 Run [:Line] member()"
    );
}

#[test]
fn a_method_given_by_its_name_is_a_use_of_it() {
    assert_eq!(in_a_method("o.Each(G);")[1], "3 G [] group");
    assert_eq!(
        in_a_method("var G = 1; o.Each(G);").len(),
        1,
        "a local hides the method"
    );
}

/// The grammar reads the first branch of a group and leaves the others in one node, without an error.
#[test]
fn every_branch_of_a_condition_is_read() {
    let source = "class A {\n#if X\n  void F() { a(); }\n#elif Y\n  void G() { b(); }\n#else\n  void H() { c(); }\n#endif\n}\n";
    let read = parse(source);
    assert_eq!(
        calls(&read),
        ["3 a [] direct()", "5 b [] direct()", "7 c [] direct()"]
    );
    let methods = [
        "Struct A internal",
        "Method A::F private",
        "Method A::G private",
        "Method A::H private",
    ];
    assert_eq!(symbols(&read), methods);
    assert_eq!(read.error_ranges, []);
}

#[test]
fn a_branch_past_the_most_readings_is_said_unread() {
    let mut source = "class A {\n#if X0\n".to_string();
    for at in 1..=18 {
        source.push_str(&format!("#elif X{at}\nint f{at};\n"));
    }
    source.push_str("#endif\n}\n");
    let read = parse(&source);
    // 16 readings after the file itself: the branches 17 and 18, on lines 35 to 38.
    assert_eq!(read.error_ranges, [(35, 38)]);
}

#[test]
fn a_file_with_a_byte_order_mark_or_without_a_type_is_read() {
    let read = parse("\u{feff}namespace N { class A { } }\n");
    assert_eq!(symbols(&read), ["Module N", "Struct N::A internal"]);
    let read = parse("using N;\nvar a = new A();\na.Run();\n");
    assert_eq!(
        symbols(&read),
        ["Import using@1:N", "Function <Main>$ public"]
    );
    assert_eq!(calls(&read), ["2 A [:A] new()", "3 Run [:A] member()"]);
}

/// The deepest nesting that `MAX_TREE_DEPTH` lets through is walked on a stack of 2 MiB, that of a thread of Rust.
// source: doc.rust-lang.org/std/thread, "Stack size".
#[test]
fn a_deep_expression_is_read_or_refused_and_never_overflows() {
    for depth in [100usize, 1_000, 20_000] {
        let source = format!(
            "class A {{ int F() => {}1{}; }}",
            "(".repeat(depth),
            ")".repeat(depth)
        );
        let read = std::thread::Builder::new()
            .stack_size(2 << 20)
            .spawn(move || parse_file(&source, "A.cs", Language::CSharp).map(|it| it.nodes.len()))
            .expect("a thread")
            .join()
            .expect("no overflow");
        assert!(depth > 100 || read == Ok(2), "{depth}: {read:?}");
    }
}
