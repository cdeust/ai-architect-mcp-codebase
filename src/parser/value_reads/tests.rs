use super::grammars::{grammar, Where};
use crate::parser::{grammar_for, parse_file_for_index, Language};

const LANGUAGES: [(Language, &str); 11] = [
    (Language::Rust, "a.rs"),
    (Language::Python, "a.py"),
    (Language::TypeScript, "a.tsx"),
    (Language::Java, "a.java"),
    (Language::Kotlin, "a.kt"),
    (Language::Swift, "a.swift"),
    (Language::ObjC, "a.m"),
    (Language::C, "a.c"),
    (Language::Cpp, "a.cpp"),
    (Language::Go, "a.go"),
    (Language::Ruby, "a.rb"),
];

/// A kind that the grammar does not have would never fit, and its names would be lost or wrong in silence.
#[test]
fn every_kind_and_field_is_of_its_grammar() {
    let mut unknown = Vec::new();
    for (language, file) in LANGUAGES {
        let rules = grammar(language);
        let parsed_with = grammar_for(language, file).expect("a grammar");
        let has = |kind: &str| parsed_with.id_for_node_kind(kind, true) != 0;
        let lists = [
            rules.names,
            rules.taken_when_bound,
            rules.symbols,
            rules.references,
            rules.strings,
            rules.decorators,
            rules.skipped,
            rules.types,
            rules.expressions,
            rules.scopes,
            rules.closed_scopes,
            rules.classes,
            rules.transparent,
            rules.function_values,
        ];
        let renames = rules
            .renames
            .iter()
            .flat_map(|(kind, clause)| [*kind, *clause]);
        let kinds = lists.into_iter().flatten().copied().chain(renames);
        let roles = || rules.roles.iter().copied().flatten();
        for kind in kinds.chain(roles().map(|(kind, _, _)| *kind)) {
            if !has(kind) {
                unknown.push((file, kind));
            }
        }
        for (kind, place, _) in roles() {
            let is_known = match place {
                Where::Kind(kind) => has(kind),
                Where::Field(name) | Where::Leading(name) | Where::Only(name) => {
                    parsed_with.field_id_for_name(name).is_some()
                }
                Where::After(token) => {
                    has(token) || parsed_with.id_for_node_kind(token, false) != 0
                }
                Where::Any | Where::First | Where::Leaf => true,
            };
            if !is_known {
                unknown.push((file, kind));
            }
        }
    }
    assert_eq!(unknown, []);
}

/// What a source reads as values, on one line.
pub(super) fn reads(language: Language, source: &str) -> String {
    let (_, file) = LANGUAGES
        .into_iter()
        .find(|(it, _)| *it == language)
        .expect("listed");
    let parsed = parse_file_for_index(source, file, language).expect("parse");
    assert_eq!(parsed.parsed.parse_errors, 0, "{source}");
    parsed.value_reads.into_iter().collect::<Vec<_>>().join(" ")
}

#[test]
fn rust_reads_paths_tables_fields_and_the_tokens_of_a_macro() {
    let source = "use a::imported;\n#[arg(value_parser = parse_size)]\n#[serde(default = \"limit::max\")]\n\
                  struct Q;\nconst T: [fn(); 1] = [in_table];\n\
                  fn f(cb: fn(i32), Wrap(x): Wrap) -> R {\n  T[i]();\n  (s.called)();\n  let y: Ty = S { cb: in_field, x };\n\
                  \x20 it.map(Foo::bar).map(m::<u8>).each(<T as Tr>::of);\n  cb(y);\n  x.assigned = right;\n\
                  \x20 group!(in_macro, g2(1), a.b, X::Y, key: v);\n  match e { Kind::A(w) => w, other => other }\n}\n";
    assert_eq!(
        reads(Language::Rust, source),
        ".max .of Foo::bar T X::Y a e i in_field in_macro in_table it m max parse_size right s v"
    );
}

#[test]
fn python_reads_members_and_what_decorators_and_getattr_are_given() {
    let source = "from m import imported\n\n@app.route('/')\ndef view(a, b=default): return a\n\n\
                  class K:\n    @property\n    def size(self): return self.cached\n    @hook\n    def saved(self): pass\n\
                  \x20   alias = given\n\n\
                  def f(cb, xs, o):\n    TABLE['x'](); o.called(); cb(); o.cb = handler\n    local = getattr(o, 'found')\n\
                  \x20   run(local, cb, key=value)\n    return [z for z in xs if z.ok]\n";
    assert_eq!(reads(Language::Python, source), ".cached .found .given .hook .ok .property .saved TABLE app default found given handler hook property saved value view");
}

#[test]
fn typescript_reads_shorthands_patterns_and_the_strings_between_brackets() {
    let source = "import d, { a as b } from 'm';\nexport { exported };\nexport default byDefault;\n\
                  class K { p = init; m({ u, v: vv = dv }: Z, ...rest: any[]) { u(); return this.member; } }\n\
                  const { h, i: ii } = o;\nconst fn = (q: any) => q;\n\
                  const obj = { short, key: val, meth() {} };\nobj['lit'](); obj[name](); obj.called(); fn!(asked as T);\n\
                  o.assigned = right;\nnew Foo(given);\nfn(fn);\n";
    assert_eq!(
        reads(Language::TypeScript, source),
        ".h .i .lit .member .u .v asked dv fn given init name o obj right short val"
    );
}

/// A component is a function that the markup calls; `<div>` is no name of the file, and `x.constructor` is a class.
#[test]
fn typescript_reads_the_components_of_markup() {
    let source = "function A(p) { const l = p; go(l.inside, p.deep, mod.save, p.constructor, p['constructor']);\n\
                  return <Page title={head}><div/><ui.Card/></Page>; }\n";
    assert_eq!(
        reads(Language::TypeScript, source),
        ".Card .deep .inside .save Page head mod ui"
    );
}

/// A mark of pytest gives the test back to its module.
#[test]
fn python_leaves_a_marked_test_alone() {
    let source = "@pytest.mark.parametrize('a', cases)\ndef test_a(a): pass\n\n@pytest.fixture\ndef given(): pass\n\n\
                  @contextlib.contextmanager\ndef open_a(): pass\n";
    assert_eq!(
        reads(Language::Python, source),
        ".contextmanager .fixture .mark cases contextlib given pytest"
    );
}

#[test]
fn java_and_kotlin_read_method_references_and_not_bare_names() {
    let java = "class A { int f(int p) { run(this::bound); run(A::fixed); run(B.C::new); run(D<E>::new); g(p, z.w, NAME);\n\
                c.getMethod(\"lit\", x); log(\"text\"); return this.f(p); } }\n";
    assert_eq!(reads(Language::Java, java), ".C .D .bound .fixed .lit lit");
    let kotlin = "class A { fun f(p: Int) { run(::top); run(this::bound); g(p, z.w, name)\n\
                  c.getMethod(\"lit\"); log(\"text\") } }\n";
    assert_eq!(reads(Language::Kotlin, kotlin), ".bound .lit .top lit");
}

#[test]
fn go_reads_members_tables_and_the_name_given_to_reflection() {
    let source = "package a\nimport r \"reflect\"\nvar T, U = map[string]func(){\"x\": inTable}, right\n\
                  func (k *K) F(cb func(), vs ...V) (n int) {\n\tT[\"x\"]()\n\ts := S{Key: inField}\n\tx, y = w, w2\n\
                  \tr.ValueOf(k).MethodByName(\"Lit\").Call(nil)\n\tpkg.Fn(o.M, (*K).G, cb, s)\n\tlog(\"text\")\n\
                  \tswitch t := v.(type) { case A: use(t) }\n\tst.assigned = nn\n\treturn\n}\n";
    assert_eq!(
        reads(Language::Go, source),
        ".G .Lit .M K Lit T inField inTable nn o pkg r right st v w w2"
    );
}

#[test]
fn c_and_cpp_read_addresses_tables_and_designated_fields() {
    let c = "static F T[] = { in_table, [IDX] = at_index, &address };\nstruct ops o = { .read = in_field };\n\
             void f(F cb, int (*g)(int)) { F l = loc, *m; s->cb = right; s->cb(); (*cb)(); T[i]();\n\
             for (int i = 0; i < n; i++) x = y; reg(&fn, (void*)cast, st.fld, cb, l, m); dlsym(h, \"lit\"); log(\"text\"); }\n\
             enum E { A = va };\n";
    assert_eq!(
        reads(Language::C, c),
        ".lit T address at_index cast fn h i in_field in_table lit loc n right s st va y"
    );
    let cpp = "void K::f(F cb, int n = dn) { auto l = &K::meth; std::bind(&K::m2, this); go([&](int q){ return q; });\n\
               for (auto& r : rs) { use(r); } auto [a1, b1] = pr; X x{ini}; ns::g(ns::h); tmpl<targ>(); this->fld; use(cb, l, n); }\n";
    assert_eq!(
        reads(Language::Cpp, cpp),
        ".dn .fld .h .ini .m2 .meth .pr .rs .targ dn ini pr rs targ"
    );
}

#[test]
fn objc_and_swift_read_selectors_and_members() {
    let objc = "@implementation K\n- (void)foo:(id)a { [t add:self action:@selector(doIt:with:)]; [o msg:cb];\n\
                self.assigned = v; x = self.other; void (^blk)(int) = ^(int q){ q; }; reg(fn, a);\n\
                NSSelectorFromString(@\"lit\"); }\n@end\n";
    assert_eq!(
        reads(Language::ObjC, objc),
        ".doIt:with: .lit .other @swift.doIt cb doIt:with: fn lit o self t v"
    );
    let swift = "func f(_ cb: @escaping () -> Void, n: Int = dn) { run(given, cb); let g = h; g(); o.assigned = v\n\
                 xs.map(K.member); xs.map { q in q }; if let z = y { z() }; sel(#selector(K.doIt)); fn(name: arg) }\n";
    assert_eq!(
        reads(Language::Swift, swift),
        ".K .arg .dn .doIt .given .h .member .o .v .xs .y K arg dn given h o v xs y"
    );
}

#[test]
fn ruby_reads_symbols_and_bare_words() {
    let source = "class K < B\n  before_action :sym, only: :lit\n  def f(a, b = db, k: dk, &blk)\n    g = h\n    word\n\
                  \x20   a.map(&:sym2)\n    send('sent')\n    log('text')\n    o.called\n    xs.each { |q| q }\n    use(a, g, blk)\n\
                  \x20 end\nend\n";
    assert_eq!(
        reads(Language::Ruby, source),
        ".db .dk .h .lit .o .sent .sym .sym2 .word .xs db dk h lit o sent sym sym2 word xs"
    );
}

/// Only the argument that is the name is looked up: the third one of `getattr` is what it gives for want of a member.
#[test]
fn a_finder_reads_the_argument_that_is_a_name() {
    let python =
        "getattr(o, 'found', 'fallback')\nmethodcaller('sent', 'given')\nattrgetter('a.b', 'c')\n\
                  getattr(o, 'x' if y else 'z')\ngetattr(o, # why\n  'after')\n";
    assert_eq!(
        reads(Language::Python, python),
        ".a .after .b .c .found .sent .x .z a after b c found o sent x y z"
    );
    let java = "class A { void f() { l.findVirtual(T.class, \"lit\", type(\"no\")); c.getMethod(\"m\", g(\"n\")); } }\n";
    assert_eq!(reads(Language::Java, java), ".lit .m lit m");
    let kotlin = "fun f() { c.getMethod(\"m\", g(\"n\")) }\n";
    assert_eq!(reads(Language::Kotlin, kotlin), ".m m");
    let swift = "func f() { go(Selector(\"a:b:\"), \"no\") }\n";
    assert_eq!(reads(Language::Swift, swift), ".a:b: @swift.a a:b:");
}

/// A function runs after the whole file is read, so the import that names its finder can stand below it. Another import
/// of the same name, or one of what finds nothing, does not make a string the name of a member.
#[test]
fn a_finder_is_known_by_its_alias_wherever_the_import_stands() {
    let call = "def ask(o): lookup(o, 'found')\n";
    let import = |name: &str| format!("from builtins import {name} as lookup\n");
    for source in [
        import("getattr") + call,
        call.to_string() + &import("getattr"),
    ] {
        assert_eq!(reads(Language::Python, &source), ".found found", "{source}");
    }
    let nested =
        "if a():\n  def ask(o): lookup(o, 'found')\n  from builtins import getattr as lookup\n";
    assert_eq!(reads(Language::Python, nested), ".found found");
    for source in [import("max") + call, call.to_string() + &import("max")] {
        let source = source + "getattr\nfrom builtins import getattr as other\n";
        assert_eq!(reads(Language::Python, &source), "getattr", "{source}");
    }
}

/// Which import a call sees is not followed, so what each finder of that name takes is read.
#[test]
fn one_word_for_two_finders_reads_what_either_takes() {
    let run = "def run(): attrgetter('found')(K())()\n";
    let other = "def other():\n  from builtins import getattr as attrgetter\n";
    let import = "from operator import attrgetter\n";
    for source in [
        [import, run, other],
        [import, other, run],
        [other, import, run],
    ] {
        let source = source.concat();
        assert_eq!(reads(Language::Python, &source), ".found found", "{source}");
    }
    let first = "def first(o):\n  from builtins import getattr as look\n  look(o, 'second')()\n";
    let whole = "def whole(o):\n  from operator import attrgetter as look\n  look('first')(o)()\n";
    for source in [[first, whole], [whole, first]] {
        let source = source.concat();
        let expected = ".first .second first second";
        assert_eq!(reads(Language::Python, &source), expected, "{source}");
    }
}

/// The arguments of the type stand between `::` and the name, and are no name themselves.
#[test]
fn java_reads_a_method_reference_with_type_arguments() {
    let source =
        "class A { void f() { run(A::<String>typed); run(B<C>::<D, E>both); run(F::<G>new); } }\n";
    assert_eq!(reads(Language::Java, source), ".F .both .typed");
}

/// The names around a binding that come before it, or that it does not reach, are those of functions.
#[test]
fn a_binding_hides_what_the_language_says_and_no_more() {
    let rust = "fn f() { let a = a; let Some(b) = v else { return b }; while let Some(c) = c { c; } c;\n\
                for d in d { d; } move |e: T| e; match x { g if g > 1 => g, _ => g }; let h = 1; || h; }\n";
    assert_eq!(reads(Language::Rust, rust), "a b c d g v x");
    let go =
        "package a\nfunc f() {\n\tif a := a; a { use(a) } else { use(a) }\n\tuse(a)\n\tvar b = b\n\
              \tfor i, c := range c { use(i, c, b) }\n\tselect { case d := <-d: use(d) }\n}\n";
    assert_eq!(reads(Language::Go, go), "a b c d");
    let python = "def f(a=a, b: int = b):\n    lambda c=c: c\n    [d for e in e for d in e if d]\n\
                  \x20   def g():\n        nonlocal h\n        h = h\n    return a, b\n";
    assert_eq!(reads(Language::Python, python), "a b c e h");
    let around = "def f():\n    a = b = c = 1\n    def g():\n        nonlocal a\n        global b\n        a = use(a, b, c)\n";
    assert_eq!(reads(Language::Python, around), "b");
    let c = "void f(void) { F a = a; { int b; b; } b; for (int i = 0; i;) i; i; }\n";
    assert_eq!(reads(Language::C, c), "b i");
}

/// An alias that is only imported, or only called, hands nothing over.
#[test]
fn an_alias_of_an_import_is_the_name_it_stands_for() {
    let rust = "use a::{b::one as x, two as y, three as z};\nfn f() { let g = x; y(); }\n";
    assert_eq!(reads(Language::Rust, rust), ".one one x");
    let behind = "use self::a::{one as x, two as y};\nfn f() { run(self::x); run(other::y); }\n";
    assert_eq!(reads(Language::Rust, behind), ".one one other::y self::x");
    let python = "from m import one as x, two as y, three as z\nrun(x)\ny()\ndef f(z): use(z)\n";
    assert_eq!(reads(Language::Python, python), ".one one x");
    let twice = "def f():\n    from m import one as g\n    run(g)\n\
                 def h():\n    from m import two as g\n    g()\n";
    assert_eq!(reads(Language::Python, twice), ".one .two g one two");
    let typescript = "import d, { one as x, two as y, three as z } from 'm';\nrun(x); y();\n";
    assert_eq!(reads(Language::TypeScript, typescript), ".one one x");
    let kotlin = "import m.one as x\nimport m.two as y\nfun f() { run(::x); y() }\n";
    assert_eq!(reads(Language::Kotlin, kotlin), ".one .x one");
}

/// What a macro of the file calls has no call site in the graph; what it only builds or defines is no name.
#[test]
fn the_definition_of_a_macro_of_rust_reads_what_it_names_and_calls() {
    let source = "macro_rules! m { ($x:expr) => { handed(one, $x); two!(); A::three(); o.four(); fn five() {} }; }\n\
                  fn f() { m!(six(1)); }\n";
    assert_eq!(reads(Language::Rust, source), ".four A::three handed o one");
    let typed = "macro_rules! m { () => { one::<Unread>(); run(two::<Vec<Vec<Unread>>>); Vec::<Unread>::three(); a < b; }; }\n";
    assert_eq!(reads(Language::Rust, typed), ".three a b one run two");
}
