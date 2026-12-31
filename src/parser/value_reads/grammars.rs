//! What `value_reads` needs of each grammar: one row of data for each language.
//!
//! source: `node-types.json` of each grammar crate at the version of `Cargo.lock`; the test
//! `every_kind_and_field_is_of_its_grammar` compares them.

use super::c_family::{C, CPP, OBJC};
use super::ruby::RUBY;
use super::Role::{
    self, Around, Before, Bind, Callee, Free, Member, Name, Named, Outside, Read, Skip, Tag, Taken,
};
use crate::parser::Language;

/// Where a child stands in its parent.
#[derive(Debug, Clone, Copy)]
pub(super) enum Where {
    Any,
    Field(&'static str),
    /// Any child of this kind.
    Kind(&'static str),
    /// This field, when the parent has no other named child.
    Only(&'static str),
    /// The first named child, for a grammar without a field there.
    First,
    /// Any child that has none itself.
    Leaf,
    /// Right after this token, or after the type arguments that follow it.
    After(&'static str),
    /// This field of the first of the siblings that are of the same kind.
    Leading(&'static str),
}
use Where::{After, Any, Field, First, Kind, Leading};

/// Which arguments of a finder are names.
#[derive(Debug, Clone, Copy)]
pub(super) enum Names {
    At(usize),
    Every,
}
use Names::{At, Every};

pub(super) type Row = (&'static str, Where, Role);
type Kinds = &'static [&'static str];

pub(super) struct ValueGrammar {
    /// The leaves that spell a name in an expression.
    pub names: Kinds,
    /// Whether a function is a value by its bare name. In Java and Kotlin only `Type::name` hands one over.
    pub reads_bare_names: bool,
    /// Whether a bare name can be a method, called on the object that needs no word.
    pub bare_is_member: bool,
    /// The leaves of a pattern that read the member they bind (`{ b } = a`).
    pub taken_when_bound: Kinds,
    /// The one member that never is the method of its name.
    pub no_member: Option<&'static str>,
    /// A name written as a value of its own (`:save`).
    pub symbols: Kinds,
    /// What names a constructor by its type when it ends in `new` (`Box::new`).
    pub references: Kinds,
    /// The text of a string, without its quotes.
    pub strings: Kinds,
    /// The functions that find a member by its name, and where they take it.
    pub finders: &'static [(&'static str, Names)],
    /// What gives the definition after it to a function, unless that function has one of the inert names.
    pub decorators: Kinds,
    pub inert_decorators: Kinds,
    /// The object whose members are all inert decorators.
    pub marks: Option<&'static str>,
    /// Nothing below is a value.
    pub skipped: Kinds,
    /// Below, only what a call is given is a value.
    pub types: Kinds,
    /// What is read inside, even in a pattern or in what is assigned (`a[pick(f)] = 1`), and in a type.
    pub expressions: Kinds,
    /// The imports among them that can give another name, and the part of them that does.
    pub renames: &'static [(&'static str, &'static str)],
    /// What binds names of its own.
    pub scopes: Kinds,
    /// Whether a name is bound from its declaration on. Else it is in all of the scope that binds it.
    pub binds_in_order: bool,
    /// The scopes that see no variable of the ones around them.
    pub closed_scopes: Kinds,
    pub classes: Kinds,
    /// Whether a function of a class names the methods of it by their bare name.
    pub class_names_its_methods: bool,
    /// Whether a declaration can build a variable from a function (`thread t(run);`).
    pub builds_by_declaration: bool,
    /// Whether a function is named by the labels that a call gives it (`add(_:to:)`).
    pub labels_name: bool,
    /// What stands around a callee and changes nothing to it.
    pub transparent: Kinds,
    /// The values that make a declared name the name of a function.
    pub function_values: Kinds,
    /// The first row that fits says the role of a child. A child without a row is read, or has the role of its parent
    /// in a pattern and in what is assigned. Grammars that share rows share a list of them.
    pub roles: &'static [&'static [Row]],
}

pub(super) const NOTHING: ValueGrammar = ValueGrammar {
    names: &["identifier"],
    reads_bare_names: true,
    bare_is_member: false,
    taken_when_bound: &[],
    no_member: None,
    symbols: &[],
    references: &[],
    strings: &[],
    finders: &[],
    decorators: &[],
    inert_decorators: &[],
    marks: None,
    skipped: &[],
    types: &[],
    expressions: &[],
    renames: &[],
    scopes: &[],
    binds_in_order: false,
    closed_scopes: &[],
    classes: &[],
    class_names_its_methods: false,
    builds_by_declaration: false,
    labels_name: false,
    transparent: &["parenthesized_expression"],
    function_values: &[],
    roles: &[],
};

/// Every language has a row: a new one does not compile without it.
pub(super) fn grammar(language: Language) -> &'static ValueGrammar {
    match language {
        Language::Rust => &RUST,
        Language::Python => &PYTHON,
        Language::TypeScript => &TYPESCRIPT,
        Language::Java => &JAVA,
        Language::Kotlin => &KOTLIN,
        Language::Swift => &SWIFT,
        Language::ObjC => &OBJC,
        Language::C => &C,
        Language::Cpp => &CPP,
        Language::Go => &GO,
        Language::Ruby => &RUBY,
        Language::Cobol | Language::CSharp => &NO_GRAMMAR,
    }
}

/// COBOL has no grammar: its reader gives the names itself (ADR-0070). No answer on C# is `exact`, so none asks which of its
/// names are values (ADR-0069).
static NO_GRAMMAR: ValueGrammar = ValueGrammar {
    names: &[],
    transparent: &[],
    ..NOTHING
};

static RUST: ValueGrammar = ValueGrammar {
    renames: &[("use_declaration", "use_as_clause")],
    expressions: &["call_expression", "index_expression"],
    skipped: &[
        "use_declaration",
        "type_arguments",
        "type_parameters",
        "scoped_type_identifier",
        "visibility_modifier",
        "lifetime",
        "label",
        "extern_crate_declaration",
        "function_type",
    ],
    scopes: &[
        "function_item",
        "closure_expression",
        "block",
        "match_arm",
        "if_expression",
        "while_expression",
        "for_expression",
    ],
    // source: The Rust Reference, "Scopes": a `let` binding from its end on, and an item sees no local variable.
    binds_in_order: true,
    closed_scopes: &["function_item"],
    transparent: &["parenthesized_expression", "generic_function"],
    roles: &[&[
        ("call_expression", Field("function"), Callee),
        // A field holds a value. It never names a method: that takes a path.
        ("field_expression", Field("field"), Skip),
        ("scoped_identifier", Field("path"), Skip),
        ("scoped_identifier", Field("name"), Member),
        ("macro_invocation", Field("macro"), Skip),
        ("attribute", First, Skip),
        ("function_item", Field("name"), Skip),
        ("function_signature_item", Field("name"), Skip),
        ("const_item", Field("name"), Skip),
        ("static_item", Field("name"), Skip),
        ("mod_item", Field("name"), Skip),
        ("macro_definition", Field("name"), Skip),
        ("enum_variant", Field("name"), Skip),
        ("const_parameter", Field("name"), Skip),
        ("parameter", Field("pattern"), Bind),
        ("parameter", Field("type"), Skip),
        ("closure_parameters", Any, Bind),
        ("let_declaration", Field("pattern"), Bind),
        ("let_declaration", Field("type"), Skip),
        ("let_declaration", Field("value"), Before),
        ("let_declaration", Field("alternative"), Before),
        ("let_condition", Field("pattern"), Bind),
        ("let_condition", Field("value"), Before),
        ("if_expression", Field("alternative"), Before),
        ("for_expression", Field("pattern"), Bind),
        ("for_expression", Field("value"), Before),
        ("match_arm", Field("pattern"), Bind),
        ("match_pattern", Field("condition"), Read),
        ("tuple_struct_pattern", Field("type"), Skip),
        ("struct_pattern", Field("type"), Skip),
        // `{ field: name }` binds `name`, and `{ name }` too.
        ("field_pattern", Kind("field_identifier"), Skip),
        ("field_pattern", Field("pattern"), Bind),
        ("assignment_expression", Field("left"), Name),
    ]],
    ..NOTHING
};

static PYTHON: ValueGrammar = ValueGrammar {
    renames: &[("import_from_statement", "aliased_import")],
    strings: &["string_content"],
    finders: &[
        ("getattr", At(1)),
        ("methodcaller", At(0)),
        ("attrgetter", Every),
    ],
    decorators: &["decorator"],
    // They change how the function is reached by its name, and hand it to nobody.
    // source: Python 3 documentation, "Built-in Functions", `abc`, `contextlib`, `functools` and `typing`.
    inert_decorators: &[
        "property",
        "cached_property",
        "setter",
        "getter",
        "deleter",
        "staticmethod",
        "classmethod",
        "abstractmethod",
        "overload",
        "override",
        "final",
        "no_type_check",
        "contextmanager",
        "asynccontextmanager",
        "lru_cache",
    ],
    // `pytest.mark.slow` writes a mark on the test. https://docs.pytest.org/en/stable/how-to/mark.html
    marks: Some("mark"),
    skipped: &[
        "import_statement",
        "import_from_statement",
        "future_import_statement",
    ],
    types: &["type"],
    expressions: &["call"],
    scopes: &[
        "function_definition",
        "lambda",
        "list_comprehension",
        "set_comprehension",
        "dictionary_comprehension",
        "generator_expression",
    ],
    classes: &["class_definition"],
    roles: &[&[
        ("call", Field("function"), Callee),
        ("attribute", Field("object"), Read),
        ("attribute", Field("attribute"), Member),
        ("subscript", Any, Read),
        ("keyword_argument", Field("name"), Skip),
        ("function_definition", Field("name"), Skip),
        ("class_definition", Field("name"), Skip),
        // source: The Python Language Reference, "Function definitions": evaluated when the definition is executed, and
        // "Displays": the first iterable of a comprehension is evaluated in the scope around it.
        ("default_parameter", Field("value"), Outside),
        ("typed_default_parameter", Field("value"), Outside),
        ("typed_default_parameter", Field("type"), Outside),
        ("typed_parameter", Field("type"), Outside),
        ("function_definition", Field("return_type"), Outside),
        ("for_in_clause", Leading("right"), Outside),
        ("global_statement", Any, Free),
        ("nonlocal_statement", Any, Around),
        ("function_definition", Field("parameters"), Bind),
        ("lambda", Field("parameters"), Bind),
        ("assignment", Field("left"), Bind),
        ("augmented_assignment", Field("left"), Bind),
        ("named_expression", Field("name"), Bind),
        ("for_statement", Field("left"), Bind),
        ("for_in_clause", Field("left"), Bind),
        ("as_pattern", Field("alias"), Bind),
        ("case_clause", Field("alternative"), Bind),
    ]],
    ..NOTHING
};

static TYPESCRIPT: ValueGrammar = ValueGrammar {
    renames: &[("import_statement", "import_specifier")],
    names: &["identifier", "shorthand_property_identifier"],
    taken_when_bound: &["shorthand_property_identifier_pattern"],
    // `x.constructor` is the class of `x`.
    no_member: Some("constructor"),
    strings: &["string_fragment"],
    skipped: &["import_statement", "export_clause", "type_annotation"],
    scopes: &[
        "function_declaration",
        "function_expression",
        "generator_function",
        "generator_function_declaration",
        "arrow_function",
        "method_definition",
        "statement_block",
        "catch_clause",
        "for_statement",
        "for_in_statement",
        "switch_body",
    ],
    transparent: &["parenthesized_expression", "non_null_expression"],
    function_values: &[
        "arrow_function",
        "function_expression",
        "generator_function",
    ],
    roles: &[&[
        ("call_expression", Field("function"), Callee),
        ("new_expression", Field("constructor"), Callee),
        ("member_expression", Field("object"), Read),
        ("member_expression", Field("property"), Member),
        ("subscript_expression", Field("object"), Read),
        // `a["b"]()` calls `b` by a name that no call site has, so it is read in a callee as well.
        ("subscript_expression", Field("index"), Named),
        ("function_declaration", Field("name"), Skip),
        ("function_expression", Field("name"), Skip),
        ("generator_function", Field("name"), Skip),
        ("generator_function_declaration", Field("name"), Skip),
        ("enum_declaration", Field("name"), Skip),
        ("internal_module", Field("name"), Skip),
        ("jsx_self_closing_element", Field("name"), Tag),
        ("jsx_opening_element", Field("name"), Tag),
        ("jsx_closing_element", Any, Skip),
        ("variable_declarator", Field("name"), Bind),
        ("variable_declarator", Field("type"), Skip),
        ("required_parameter", Field("pattern"), Bind),
        ("optional_parameter", Field("pattern"), Bind),
        ("arrow_function", Field("parameter"), Bind),
        ("catch_clause", Field("parameter"), Bind),
        ("for_in_statement", Field("left"), Bind),
        // `export default f` hands `f` to imports, which name it.
        ("export_statement", Field("value"), Callee),
        ("pair_pattern", Field("key"), Taken),
        ("pair_pattern", Field("value"), Bind),
        ("assignment_pattern", Field("right"), Read),
        ("object_assignment_pattern", Field("right"), Read),
        ("assignment_expression", Field("left"), Name),
    ]],
    ..NOTHING
};

static JAVA: ValueGrammar = ValueGrammar {
    reads_bare_names: false,
    references: &["method_reference"],
    strings: &["string_fragment"],
    finders: &[
        ("getMethod", At(0)),
        ("getDeclaredMethod", At(0)),
        ("findVirtual", At(1)),
        ("findStatic", At(1)),
        ("findSpecial", At(1)),
    ],
    roles: &[&[
        ("method_invocation", Field("name"), Callee),
        ("method_reference", After("::"), Member),
    ]],
    ..NOTHING
};

static KOTLIN: ValueGrammar = ValueGrammar {
    skipped: &["import"],
    renames: &[("import", "import")],
    reads_bare_names: false,
    strings: &["string_content"],
    finders: &[("getMethod", At(0)), ("getDeclaredMethod", At(0))],
    roles: &[&[
        ("call_expression", First, Callee),
        ("callable_reference", After("::"), Member),
        ("navigation_expression", After("::"), Member),
    ]],
    ..NOTHING
};

static SWIFT: ValueGrammar = ValueGrammar {
    names: &["simple_identifier"],
    bare_is_member: true,
    labels_name: true,
    expressions: &["call_expression"],
    strings: &["line_str_text"],
    finders: &[("NSSelectorFromString", At(0)), ("Selector", At(0))],
    skipped: &["import_declaration", "user_type", "value_argument_label"],
    scopes: &[
        "function_declaration",
        "init_declaration",
        "lambda_literal",
        "statements",
        "if_statement",
        "while_statement",
        "for_statement",
        "switch_entry",
        "catch_block",
    ],
    binds_in_order: true,
    transparent: &["tuple_expression", "navigation_expression"],
    roles: &[&[
        ("call_expression", First, Callee),
        ("navigation_expression", Field("target"), Read),
        ("navigation_suffix", Field("suffix"), Member),
        ("function_declaration", Field("name"), Skip),
        ("function_declaration", Field("default_value"), Read),
        ("parameter", Field("name"), Bind),
        ("parameter", Field("external_name"), Skip),
        ("lambda_parameter", Field("name"), Bind),
        ("property_declaration", Field("name"), Bind),
        ("property_declaration", Field("value"), Before),
        ("pattern", Any, Bind),
        ("for_statement", Field("item"), Bind),
        ("for_statement", Field("collection"), Before),
        // The names of a condition are not those of its `else`.
        ("if_statement", Field("bound_identifier"), Bind),
        ("if_statement", Field("condition"), Before),
        ("if_statement", After("else"), Before),
        ("guard_statement", Field("bound_identifier"), Bind),
        ("guard_statement", Field("condition"), Before),
        ("guard_statement", After("else"), Before),
        ("while_statement", Field("bound_identifier"), Bind),
        ("while_statement", Field("condition"), Before),
        ("directly_assignable_expression", First, Name),
    ]],
    ..NOTHING
};

static GO: ValueGrammar = ValueGrammar {
    strings: &[
        "interpreted_string_literal_content",
        "raw_string_literal_content",
    ],
    finders: &[("MethodByName", At(0))],
    skipped: &["import_declaration", "package_clause"],
    expressions: &["call_expression", "index_expression"],
    scopes: &[
        "function_declaration",
        "method_declaration",
        "func_literal",
        // `var f func(save int)` binds no `save` around it.
        "function_type",
        "block",
        "if_statement",
        "for_statement",
        "expression_switch_statement",
        "type_switch_statement",
        "expression_case",
        "type_case",
        "communication_case",
    ],
    // source: The Go Programming Language Specification, "Declarations and scope": from the end of the declaration on.
    binds_in_order: true,
    roles: &[&[
        ("call_expression", Field("function"), Callee),
        ("selector_expression", Field("operand"), Read),
        ("selector_expression", Field("field"), Member),
        // The field of a struct, or a key that the program computes.
        ("keyed_element", Field("key"), Name),
        ("function_declaration", Field("name"), Skip),
        ("parameter_declaration", Field("name"), Bind),
        ("variadic_parameter_declaration", Field("name"), Bind),
        ("short_var_declaration", Field("left"), Bind),
        ("short_var_declaration", Field("right"), Before),
        ("range_clause", Field("left"), Bind),
        ("range_clause", Field("right"), Before),
        ("receive_statement", Field("left"), Bind),
        ("receive_statement", Field("right"), Before),
        ("type_switch_statement", Field("alias"), Bind),
        ("type_switch_statement", Field("value"), Before),
        ("var_spec", Field("name"), Bind),
        ("var_spec", Field("value"), Before),
        ("const_spec", Field("name"), Bind),
        ("const_spec", Field("value"), Before),
        ("assignment_statement", Field("left"), Name),
    ]],
    ..NOTHING
};
