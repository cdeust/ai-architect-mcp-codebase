//! What each C# call reaches (ADR-0069). The sources say it themselves: `//@name` ends the line of a declaration, and
//! `//= name other` the line of the calls that reach `name` and `other`, in the order of their columns. `open` is a call
//! that the resolver must not decide. The answers follow ECMA-334, not what the server said.

use std::collections::BTreeMap;

use ai_architect_mcp::graph_store::GraphStore;
use ai_architect_mcp::{indexer, resolver};

/// What every source can name: each method of `Shape` returns nothing, so a chain ends there.
const SHARED: &str = "
using System; using System.Collections.Generic; using System.Linq; using System.Threading.Tasks;
enum Color { Red }
struct Point { public int X; }
class Shape {
  public void Draw() { } //@draw
  public Shape Next; public Shape[] Parts; public Point At { get; set; }
}
class Round : Shape, IDisposable {
  public void Dispose() { } //@dispose
  public void Roll() { } //@roll
}
";

/// The line of each `::call@{line}:{column}#..` of `id`, and its column.
fn place_of(id: &str) -> (usize, usize) {
    let (_, place) = id.rsplit_once("::call@").expect("a call site");
    let place = place.split('#').next().expect("a place");
    let (line, column) = place.split_once(':').expect("a line and a column");
    (
        line.parse().expect("a line"),
        column.parse().expect("a column"),
    )
}

/// The lines that each call of the graph reaches, by its place.
fn reached(store: &GraphStore) -> BTreeMap<(usize, usize), String> {
    let rows = |query: &str| store.execute_query(query).expect("the graph").rows;
    let sites = rows("MATCH (s:CallSite) RETURN s.id");
    let mut found: BTreeMap<_, _> = sites
        .iter()
        .map(|row| (place_of(&row[0]), "open".to_string()))
        .collect();
    for label in ["Method", "Function", "Struct"] {
        let edges = format!(
            "MATCH (s:CallSite)-[:Calls_CallSite_{label}]->(m:{label}) RETURN s.id, m.start_line"
        );
        for row in rows(&edges) {
            found.insert(place_of(&row[0]), row[1].clone());
        }
    }
    found
}

/// Compares each marked line of `SHARED` and `source` with the graph.
fn check(source: &str) {
    let dir = tempfile::tempdir().expect("tempdir");
    let (sources, graph) = (dir.path().join("src"), dir.path().join("graph"));
    let text = format!("{SHARED}{source}");
    std::fs::create_dir(&sources).expect("mkdir");
    std::fs::write(sources.join("A.cs"), &text).expect("write");
    let index = indexer::index_codebase(&sources, &graph).expect("index");
    assert_eq!(
        index.coverage.counts(),
        Default::default(),
        "the source is read whole"
    );
    let store = GraphStore::open_or_create(&graph).expect("open");
    resolver::resolve_graph(&store).expect("resolve");
    let found = reached(&store);
    let lines: Vec<&str> = text.lines().collect();
    let names: BTreeMap<String, &str> = lines
        .iter()
        .enumerate()
        .filter_map(|(at, line)| Some(((at + 1).to_string(), line.split_once("//@")?.1.trim())))
        .collect();
    let (mut wrong, mut checked) = (Vec::new(), 0);
    for (at, line) in lines.iter().enumerate() {
        let Some((code, wanted)) = line.split_once("//=") else {
            continue;
        };
        let here = found.range((at + 1, 0)..(at + 2, 0)).map(|(_, to)| {
            let name = names.get(to).copied();
            name.unwrap_or(if to == "open" {
                "open"
            } else {
                "a line without a name"
            })
        });
        let here = here.collect::<Vec<_>>().join(" ");
        checked += 1;
        if here != wanted.trim() {
            wrong.push(format!("{}\n    reaches {here}, not{wanted}", code.trim()));
        }
    }
    assert!(checked > 0, "no line says what it reaches");
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// ECMA-334 §10.2.3 (numbers), §12.6.4.4 to §12.6.4.7 (the better conversion).
#[test]
fn a_number_goes_to_the_nearest_type_that_takes_it() {
    check(
        "class A {
  void N(int n) { } //@int
  void N(long n) { } //@long
  void N(double n) { } //@double
  void N(string s) { } //@string
  void N(object o) { } //@object
  void Run(byte b, uint u, float f, char c, decimal d, int? n, Shape s, Color e) {
    N(1); //= int
    N(1L); //= long
    N(1.5); //= double
    N(b); //= int
    N(u); //= long
    N(f); //= double
    N(c); //= int
    N('x'); //= int
    N(d); //= object
    N(true); //= object
    N(\"x\"); //= string
    N($\"{b}\"); //= string
    N(s); //= object
    N(e); //= object
    N(n); //= object
    N((long)b); //= long
    N(null); //= string
  }
}",
    );
}

/// ECMA-334 §10.2.8 (references), §10.2.9 (boxing), §10.2.6 (nullable), §10.2.7 (null).
#[test]
fn a_value_goes_where_its_type_converts() {
    check(
        "class A {
  void S(Shape s) { } //@shape
  void S(object o) { } //@any
  void V(int? n) { } //@maybe
  void V(Shape s) { } //@vshape
  void E(Enum e) { } //@enum
  void E(Shape s) { } //@eshape
  void P(ValueType v) { } //@value
  void P(Shape s) { } //@pshape
  void D(IDisposable d) { } //@disposable
  void D(string s) { } //@dstring
  void Z(int n) { } //@zint
  void Z(Point p) { } //@zpoint
  void Z(Shape s) { } //@zshape
  void Run(Round r, Point p, Color c, Shape shape) {
    S(r); //= shape
    S(p); //= any
    S(c); //= any
    V(1); //= maybe
    V(r); //= vshape
    E(c); //= enum
    E(r); //= eshape
    P(p); //= value
    P(c); //= value
    P(shape); //= pshape
    D(r); //= disposable
    Z(null); //= zshape
    Z(p); //= zpoint
    Z(default(Point)); //= zpoint
  }
}",
    );
}

/// ECMA-334 §17.2.3 (arrays), §18.2.3.3 (variance).
#[test]
fn a_collection_goes_to_the_nearest_one() {
    check(
        "class A {
  void I(IEnumerable<int> all) { } //@seq
  void I(List<int> all) { } //@list
  void I(int[] all) { } //@array
  void C(IEnumerable<Shape> all) { } //@shapes
  void C(IEnumerable<string> all) { } //@texts
  void M(IDictionary<string, int> all) { } //@map
  void M(string s) { } //@mtext
  void K(IEnumerable<KeyValuePair<string, int>> all) { } //@pairs
  void K(IEnumerable<string> all) { } //@names
  void Run(List<int> list, int[] array, HashSet<int> set, List<Round> rounds, Dictionary<string, int> map) {
    I(list); //= list
    I(array); //= array
    I(set); //= seq
    C(rounds); //= shapes
    C(new[] { \"x\" }); //= texts
    M(map); //= map
    K(map); //= pairs
  }
}",
    );
}

/// ECMA-334 §12.6.2.2 (named arguments), §12.6.4.2 (the expanded form), §12.6.4.3 (the ties).
#[test]
fn a_form_that_needs_less_comes_first() {
    check(
        "class A {
  void O(string f, params object[] rest) { } //@rest
  void O(string f) { } //@one
  void Q(int a, int b = 0) { } //@optional
  void Q(int a) { } //@exact
  void G<T>(T it) { } //@generic
  void G(string s) { } //@plain
  void H<T>(T it) { } //@itself
  void H<T>(IEnumerable<T> all) { } //@each
  void Run(List<int> list, object[] many) {
    O(\"x\"); //= one
    O(\"x\", 1); //= rest
    O(\"x\", 1, 2); //= rest
    O(\"x\", many); //= rest
    Q(1); //= exact
    Q(1, b: 2); //= optional
    Q(b: 1, a: 2); //= optional
    G(\"x\"); //= plain
    G(1); //= generic
    G<string>(\"x\"); //= generic
    H(list); //= itself
  }
}",
    );
}

/// ECMA-334 §12.6.3 (inference), §15.2.5 (constraints). A call inside a chain keeps the number of its arguments and not
/// their types, so what it gives is not known when they alone decide it: `Same(s).Draw()` leaves `Draw` open.
#[test]
fn a_type_argument_follows_from_the_call() {
    check(
        "class Box<T> {
  public T Item; public T Take() => Item; //@take
  public List<T> All;
}
class ShapeBox : Box<Shape> { }
class A<TOwn> where TOwn : Shape {
  T Same<T>(T it) => it; //@same
  T First<T>(IEnumerable<T> all) => default; //@first
  T Make<T>() => default; //@make
  T Open<T>(Box<T> box) => default; //@openbox
  T Last<T>(params T[] all) => default; //@last
  void W<T>(T it) where T : struct { } //@structure
  void W(string s) { } //@wtext
  void Bounded<T>(T it, TOwn own) where T : Round {
    it.Roll(); //= roll
    own.Draw(); //= draw
    Same(own).Draw(); //= same open
  }
  void Run(Shape s, List<Round> rounds, Box<Round> box, ShapeBox shapes, Point p) {
    Same(s).Draw(); //= same open
    First(rounds).Roll(); //= first open
    First(s.Parts).Draw(); //= first open
    Make<Round>().Roll(); //= make roll
    Open(box).Roll(); //= openbox open
    Open(shapes).Draw(); //= openbox open
    Last(s, s).Draw(); //= last open
    box.Take().Roll(); //= take roll
    shapes.Take().Draw(); //= take draw
    shapes.All[0].Draw(); //= draw
    W(p); //= structure
    W(1); //= structure
    W(\"x\"); //= wtext
  }
}",
    );
}

/// ECMA-334 §12.19 (anonymous functions), §20.2 (delegates).
#[test]
fn a_function_goes_to_the_delegate_of_its_shape() {
    check(
        "delegate Shape Maker(Round r);
class A {
  void L(Action run) { } //@action
  void L(Func<int> run) { } //@func
  void K(Action<int> run) { } //@one
  void K(Action<int, int> run) { } //@two
  void M(Maker make) { } //@maker
  void M(string s) { } //@mtext
  void Each(List<Round> all, Action<Round> run) { } //@each
  void Show(Round r) { } //@show
  Func<Shape> _make; Maker _maker;
  void Run(List<Round> rounds, Round round) {
    L(() => { }); //= action
    L(() => 1); //= func
    K(x => { }); //= one
    K((x, y) => { }); //= two
    K(delegate (int x) { }); //= one
    M(r => { r.Roll(); return r; }); //= maker roll
    M(\"x\"); //= mtext
    Each(rounds, r => r.Roll()); //= each roll
    Each(rounds, Show); //= each show
    Each(run: r => r.Roll(), all: rounds); //= each roll
    var made = _make();
    made.Draw(); //= draw
    var other = _maker(round);
    other.Draw(); //= draw
  }
}",
    );
}

/// ECMA-334 §12.8.7 (member access), §12.8.12 (elements), §12.13.13 (types), §13.9.5 (foreach). The parts of a tuple are
/// not followed.
#[test]
fn a_local_takes_the_type_of_its_value() {
    check(
        "class A {
  Dictionary<string, Shape> _map; Round _round;
  Shape this[int at] => null;
  Task<Round> Load() => null; //@load
  bool Try(out Round r) { r = null; return true; } //@try
  (Shape a, Round b) Two() => default; //@two
  void Pass(Round r) { } //@pass
  async Task Run(object o, Shape[] all, IEnumerable<Round> rounds, Shape s) {
    var loaded = await Load(); //= load
    loaded.Roll(); //= roll
    foreach (var it in all) it.Draw(); //= draw
    foreach (Shape it in rounds) it.Draw(); //= draw
    foreach (var pair in _map) pair.Value.Draw(); //= draw
    foreach (var (key, value) in _map) value.Draw(); //= open
    _map[\"x\"].Draw(); //= draw
    if (o is Round r) r.Roll(); //= roll
    (o as Round).Roll(); //= roll
    ((Round)o).Roll(); //= roll
    if (Try(out var t)) t.Roll(); //= try roll
    if (_map.TryGetValue(\"x\", out var held)) held.Draw(); //= open draw
    if (Try(out Round u)) u.Roll(); //= try roll
    if (Try(out var given)) Pass(given); //= try pass
    s?.Next?.Draw(); //= draw
    (s ?? s.Next).Draw(); //= draw
    all[0].Next.Parts[1].Draw(); //= draw
    this[1].Draw(); //= draw
    for (var it = s; it != null; it = it.Next) it.Draw(); //= draw
    using (var it = _round) it.Roll(); //= roll
    switch (o) { case Round it: it.Roll(); break; } //= roll
    rounds.Where(it => true).First().Roll(); //= open open roll
    var two = Two(); //= two
    two.b.Roll(); //= open
  }
}",
    );
}

/// ECMA-334 §12.6.4.1: a method that a nearer type declares is chosen before those of its bases.
#[test]
fn a_nearer_method_comes_before_a_better_one() {
    check(
        "class Base {
  public void F(int n) { } //@base
  public virtual void G(int n) { } //@virtual
  public static void Help() { } //@help
  protected void Own() { } //@own
}
class Near : Base {
  public void F(object o) { } //@near
  public override void G(int n) { //@override
    base.G(n); //= virtual
  }
  void Run() {
    F(1); //= near
    base.F(1); //= base
    ((Base)this).F(1); //= base
    G(1); //= override
    ((Base)this).G(1); //= virtual
    Own(); //= own
    Help(); //= help
    Near.Help(); //= help
    Local(1); //= local
    void Local(int n) { } //@local
  }
}",
    );
}

/// ECMA-334 §12.8.17.2 (creation), §15.11.2 (constructor initialisers), and `new(..)` whose place says the type.
#[test]
fn a_creation_reaches_the_constructor_of_the_type_that_is_asked_for() {
    check(
        "class Line {
  public Line(int n) { } //@int
  public Line(string s) : this(1) { } //= int
  public Line Tail; public List<Line> All;
}
class Bold : Line {
  public Bold() : base(1) { } //= int
}
class A {
  Line _line = new(1); //= int
  Line Give() => new(1); //= int
  void Take(Line line) { } //@take
  Line Run() {
    Line line = new(1); //= int
    line = new(1); //= int
    line.Tail = new(1); //= int
    Take(new(1)); //= take int
    var other = new Line(1) { Tail = new(1) }; //= int int
    Line[] many = { new(1) }; //= int
    return new(1); //= int
  }
}",
    );
}

/// ECMA-334 §14.5 (usings) and §12.8.10.3 (extensions).
#[test]
fn a_using_brings_names_into_the_file() {
    check(
        "namespace Tools {
  static class Helper {
    public static void Help() { } //@help
    public static void Paint(this Shape s) { } //@paint
    public static T Kept<T>(this T it) where T : Shape => it; //@kept
    public static void Count<T>(this IEnumerable<T> all, int n) { } //@count
  }
}
namespace App {
  using static Tools.Helper;
  using Tools;
  using Alias = Tools.Helper;
  using Ring = global::Round;
  class A {
    void Run(Round r, List<Round> all, Ring ring) {
      Help(); //= help
      Alias.Help(); //= help
      ring.Roll(); //= roll
      r.Paint(); //= paint
      r.Kept().Roll(); //= kept roll
      all.Count(1); //= count
      Tools.Helper.Paint(r); //= paint
    }
  }
}",
    );
}

/// What the types that are known do not tell stays open. `F(m)` is decided all the same: no library derives a type from
/// `Shape`, and the call compiles, so the other overload takes it.
#[test]
fn a_call_that_the_source_does_not_decide_is_open() {
    check(
        "class A : Unread {
  void F(int n) { } //@int
  void F(Shape s) { } //@shape
  void G(Other o) { } //@other
  void G(Unseen u) { } //@unseen
  void Run(Missing m, dynamic d) {
    F(m); //= int
    F(m.Value); //= open
    F(d); //= open
    G(m); //= open
    m.Draw(); //= open
    Elsewhere(); //= open
    nameof(F).ToString(); //= open
  }
}",
    );
}

/// ECMA-334 §10.5.4 (written conversions), §10.2.4 (`0` as an enumeration), §8.3.12 (nullable structures).
#[test]
fn a_type_can_say_what_it_converts_to() {
    check(
        "struct Id {
  public static implicit operator Id(string s) => default;
  public static implicit operator int(Id id) => 0;
  public void Print() { } //@print
}
class A {
  void F(Id id) { } //@id
  void F(Shape s) { } //@shape
  void G(int n) { } //@int
  void G(Shape s) { } //@gshape
  void H(Color c) { } //@color
  void H(string s) { } //@hstring
  void N(Id? id) { } //@maybe
  void N(string s) { } //@nstring
  void Run(Id id, Id? maybe, Color? color) {
    F(\"x\"); //= id
    G(id); //= int
    H(0); //= color
    H(Color.Red); //= color
    N(id); //= maybe
    N(maybe); //= maybe
    maybe?.Print(); //= print
    maybe.Value.Print(); //= print
    (maybe ?? id).Print(); //= print
  }
}",
    );
}

/// ECMA-334 §15.2.5 (constraints), §13.9.5.2 (what a `foreach` reads), §18.2.4 (the bases of an interface).
#[test]
fn a_member_comes_from_what_the_type_must_be() {
    check(
        "interface INamed { string Name { get; }
  Shape Skin { get; }
  void Rename(string name); //@rename
}
interface IUser : INamed { }
class Shapes : List<Shape> { }
class Drawer : IEnumerable<Round> {
  public Shape this[string name] => null;
  public IEnumerator<Round> GetEnumerator() => null;
}
class A<TOwn> where TOwn : INamed {
  void Seen(IEnumerable<Shape> all) { } //@seen
  void Seen(string s) { } //@sstring
  void Run<T>(T it, TOwn own, IUser user, Shapes shapes, Drawer drawer) where T : IUser {
    it.Rename(\"x\"); //= rename
    it.Skin.Draw(); //= draw
    own.Rename(it.Name); //= rename
    own.Skin.Draw(); //= draw
    user.Rename(\"x\"); //= rename
    user.Skin.Draw(); //= draw
    foreach (var one in shapes) one.Draw(); //= draw
    foreach (var one in drawer) one.Roll(); //= roll
    shapes[0].Draw(); //= draw
    drawer[\"x\"].Draw(); //= draw
    Seen(shapes); //= seen
    shapes.ForEach(one => one.Draw()); //= open draw
  }
}",
    );
}

/// ECMA-334 §18.6.2 (explicit implementations), §15.6.5 (overrides of a generic base), §7.7.1 (a local name hides).
#[test]
fn a_generic_base_gives_its_members_with_their_types() {
    check(
        "abstract class Store<T> {
  protected T Kept;
  public abstract T Load(int id); //@abstract
  public void Save(T it) { } //@save
  public void Save(string raw) { } //@raw
}
class ShapeStore : Store<Shape>, IComparable {
  public override Shape Load(int id) => null; //@load
  int IComparable.CompareTo(object o) => 0;
  void Run(Store<Round> rounds, Round round, Action<Shape> act) {
    Kept.Draw(); //= draw
    Load(1).Draw(); //= load draw
    Save(round); //= save
    Save(\"x\"); //= raw
    rounds.Load(1).Roll(); //= abstract roll
    rounds.Save(round); //= save
    Pick(Load(1)); //= pick load
    Action<Round> run = it => it.Roll(); //= roll
    Func<Round, Shape> next = it => { it.Roll(); return it.Next; }; //= roll
    void Pick(Shape s) { } //@pick
  }
}",
    );
}
