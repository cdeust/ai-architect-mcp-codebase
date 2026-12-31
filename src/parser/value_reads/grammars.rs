//! What `value_reads` needs of each grammar: one row of data for each language.
//!
//! source: `node-types.json` of each grammar crate at the version of `Cargo.lock`; the test
//! `every_kind_and_field_is_of_its_grammar` compares them.

use super::Role::{self, Bind, Callee, Member, Name, Named, Read, Skip, Tag, Taken};
use crate::parser::Language;

/// Where a child stands in its parent.
#[derive(Debug, Clone, Copy)]
pub(super) enum Where {
    Any,
    Field(&'static str),
    /// The first named child, for a grammar without a field there.
    First,
    /// Any child that has none itself.
    Leaf,
    /// Right after this token.
    After(&'static str),
}
use Where::{After, Any, Field, First, Leaf};

type Row = (&'static str, Where, Role);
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
    /// The functions that find a member by the string they are given.
    pub finders: Kinds,
    /// What gives the definition after it to a function, unless that function has one of the inert names.
    pub decorators: Kinds,
    pub inert_decorators: Kinds,
    /// The object whose members are all inert decorators.
    pub marks: Option<&'static str>,
    /// Nothing below is a value.
    pub skipped: Kinds,
    /// What binds names of its own.
    pub scopes: Kinds,
    pub classes: Kinds,
    /// What stands around a callee and changes nothing to it.
    pub transparent: Kinds,
    /// The values that make a declared name the name of a function.
    pub function_values: Kinds,
    /// The first row that fits says the role of a child. A child without a row is read, or has the role of its parent
    /// in a pattern and in what is assigned. Grammars that share rows share a list of them.
    pub roles: &'static [&'static [Row]],
}

const NOTHING: ValueGrammar = ValueGrammar {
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
    scopes: &[],
    classes: &[],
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
    }
}

static RUST: ValueGrammar = ValueGrammar {
    skipped: &[
        "use_declaration",
        "type_arguments",
        "type_parameters",
        "scoped_type_identifier",
        "visibility_modifier",
        "lifetime",
        "label",
        "extern_crate_declaration",
    ],
    scopes: &["function_item", "closure_expression", "block", "match_arm"],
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
        ("let_condition", Field("pattern"), Bind),
        ("for_expression", Field("pattern"), Bind),
        ("match_arm", Field("pattern"), Bind),
        ("match_pattern", Field("condition"), Read),
        ("tuple_struct_pattern", Field("type"), Skip),
        ("struct_pattern", Field("type"), Skip),
        ("field_pattern", Field("pattern"), Bind),
        ("assignment_expression", Field("left"), Name),
    ]],
    ..NOTHING
};

static PYTHON: ValueGrammar = ValueGrammar {
    strings: &["string_content"],
    finders: &["getattr", "methodcaller", "attrgetter"],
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
        "type",
        "global_statement",
        "nonlocal_statement",
    ],
    scopes: &["function_definition", "lambda"],
    classes: &["class_definition"],
    roles: &[&[
        ("call", Field("function"), Callee),
        ("attribute", Field("object"), Read),
        ("attribute", Field("attribute"), Member),
        ("subscript", Any, Read),
        ("keyword_argument", Field("name"), Skip),
        ("function_definition", Field("name"), Skip),
        ("class_definition", Field("name"), Skip),
        ("default_parameter", Field("value"), Read),
        ("typed_default_parameter", Field("value"), Read),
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
        "getMethod",
        "getDeclaredMethod",
        "findVirtual",
        "findStatic",
        "findSpecial",
    ],
    roles: &[&[
        ("method_invocation", Field("name"), Callee),
        ("method_reference", After("::"), Member),
    ]],
    ..NOTHING
};

static KOTLIN: ValueGrammar = ValueGrammar {
    reads_bare_names: false,
    strings: &["string_content"],
    finders: &["getMethod", "getDeclaredMethod"],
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
    strings: &["line_str_text"],
    finders: &["NSSelectorFromString", "Selector"],
    skipped: &["import_declaration", "user_type", "value_argument_label"],
    scopes: &[
        "function_declaration",
        "init_declaration",
        "lambda_literal",
        "statements",
    ],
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
        ("pattern", Any, Bind),
        ("for_statement", Field("item"), Bind),
        ("if_statement", Field("bound_identifier"), Bind),
        ("guard_statement", Field("bound_identifier"), Bind),
        ("while_statement", Field("bound_identifier"), Bind),
        ("directly_assignable_expression", First, Name),
    ]],
    ..NOTHING
};

/// What C, C++ and Objective-C have in common.
const C_ROLES: &[Row] = &[
    ("call_expression", Field("function"), Callee),
    ("function_definition", Field("declarator"), Name),
    ("function_declarator", Field("parameters"), Read),
    ("array_declarator", Field("size"), Read),
    ("init_declarator", Field("value"), Read),
    ("init_declarator", Field("declarator"), Bind),
    ("declaration", Field("declarator"), Bind),
    ("parameter_declaration", Field("declarator"), Bind),
    ("assignment_expression", Field("left"), Name),
    ("enumerator", Field("name"), Skip),
    ("preproc_def", Field("name"), Skip),
    ("preproc_function_def", Any, Skip),
    ("preproc_ifdef", Field("name"), Skip),
    ("preproc_if", Field("condition"), Skip),
    ("preproc_elif", Field("condition"), Skip),
    ("initializer_pair", Field("designator"), Skip),
    ("sizeof_expression", Any, Skip),
];

static C: ValueGrammar = ValueGrammar {
    strings: &["string_content"],
    finders: &["dlsym", "GetProcAddress"],
    scopes: &["function_definition", "compound_statement", "for_statement"],
    roles: &[C_ROLES],
    ..NOTHING
};

static CPP: ValueGrammar = ValueGrammar {
    strings: &["string_content"],
    finders: &["dlsym", "GetProcAddress"],
    skipped: &["template_argument_list", "using_declaration"],
    transparent: &["parenthesized_expression", "template_function"],
    scopes: &[
        "function_definition",
        "lambda_expression",
        "compound_statement",
        "for_statement",
        "for_range_loop",
    ],
    roles: &[
        &[
            ("qualified_identifier", Field("scope"), Skip),
            ("qualified_identifier", Field("name"), Member),
            ("optional_parameter_declaration", Field("declarator"), Bind),
            ("for_range_loop", Field("declarator"), Bind),
            ("field_initializer", First, Skip),
        ],
        C_ROLES,
    ],
    ..NOTHING
};

static OBJC: ValueGrammar = ValueGrammar {
    symbols: &["selector_expression"],
    strings: &["string_content"],
    finders: &["NSSelectorFromString", "sel_registerName", "dlsym"],
    scopes: &[
        "method_definition",
        "function_definition",
        "block_literal",
        "compound_statement",
    ],
    roles: &[
        &[
            ("message_expression", Field("method"), Skip),
            // `self.name` sends `name`.
            ("field_expression", Field("argument"), Read),
            ("field_expression", Field("field"), Member),
            ("class_implementation", First, Skip),
            ("method_definition", Leaf, Skip),
            ("method_parameter", Any, Bind),
        ],
        C_ROLES,
    ],
    ..NOTHING
};

static GO: ValueGrammar = ValueGrammar {
    strings: &[
        "interpreted_string_literal_content",
        "raw_string_literal_content",
    ],
    finders: &["MethodByName"],
    skipped: &["import_declaration", "package_clause"],
    scopes: &[
        "function_declaration",
        "method_declaration",
        "func_literal",
        "block",
        "if_statement",
        "for_statement",
        "expression_case",
        "type_case",
        "communication_case",
    ],
    roles: &[&[
        ("call_expression", Field("function"), Callee),
        ("selector_expression", Field("operand"), Read),
        ("selector_expression", Field("field"), Member),
        ("keyed_element", Field("key"), Skip),
        ("function_declaration", Field("name"), Skip),
        ("parameter_declaration", Field("name"), Bind),
        ("variadic_parameter_declaration", Field("name"), Bind),
        ("short_var_declaration", Field("left"), Bind),
        ("range_clause", Field("left"), Bind),
        ("receive_statement", Field("left"), Bind),
        ("type_switch_statement", Field("alias"), Bind),
        ("var_spec", Field("name"), Bind),
        ("const_spec", Field("name"), Bind),
        ("assignment_statement", Field("left"), Name),
    ]],
    ..NOTHING
};

static RUBY: ValueGrammar = ValueGrammar {
    // A bare word that is no local variable calls the method of that name, and no call site is recorded for it.
    bare_is_member: true,
    symbols: &["simple_symbol"],
    strings: &["string_content"],
    finders: &[
        "send",
        "public_send",
        "__send__",
        "method",
        "instance_method",
    ],
    skipped: &["undef"],
    scopes: &["method", "singleton_method"],
    transparent: &["parenthesized_statements"],
    roles: &[&[
        ("call", Field("receiver"), Read),
        ("call", Field("method"), Callee),
        ("method", Field("name"), Skip),
        ("singleton_method", Field("name"), Skip),
        ("alias", Field("name"), Skip),
        ("method_parameters", Any, Bind),
        ("block_parameters", Any, Bind),
        ("lambda_parameters", Any, Bind),
        ("optional_parameter", Field("value"), Read),
        ("keyword_parameter", Field("value"), Read),
        ("assignment", Field("left"), Bind),
        ("operator_assignment", Field("left"), Bind),
        ("for", Field("pattern"), Bind),
        ("exception_variable", Any, Bind),
    ]],
    ..NOTHING
};
