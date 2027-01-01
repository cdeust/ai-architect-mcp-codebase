//! The rows of `grammars` for C, C++ and Objective-C.

use super::grammars::{Names::At, Row, ValueGrammar, Where, NOTHING};
use super::Role::{Apart, Before, Bind, Callee, Given, Member, Name, Read, Skip};
use Where::{Any, Field, First, Leaf, Only};

const EXPRESSIONS: &[&str] = &["call_expression", "subscript_expression"];

/// What C, C++ and Objective-C have in common.
const C_ROLES: &[Row] = &[
    ("call_expression", Field("function"), Callee),
    ("function_definition", Field("declarator"), Name),
    ("function_declarator", Field("parameters"), Apart),
    // `void f(void);` in a body declares the function of the file, and no variable.
    ("function_declarator", Leaf, Skip),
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

pub(super) static C: ValueGrammar = ValueGrammar {
    strings: &["string_content"],
    finders: &[("dlsym", At(1)), ("GetProcAddress", At(1))],
    scopes: &["function_definition", "compound_statement", "for_statement"],
    // source: ISO/IEC 9899:2018, 6.2.1: the scope of a name begins just after its declarator.
    binds_in_order: true,
    expressions: EXPRESSIONS,
    roles: &[C_ROLES],
    ..NOTHING
};

pub(super) static CPP: ValueGrammar = ValueGrammar {
    strings: &["string_content"],
    finders: &[("dlsym", At(1)), ("GetProcAddress", At(1))],
    binds_in_order: true,
    classes: &["class_specifier", "struct_specifier", "union_specifier"],
    class_names_its_methods: true,
    builds_by_declaration: true,
    skipped: &["using_declaration"],
    expressions: EXPRESSIONS,
    transparent: &["parenthesized_expression", "template_function"],
    scopes: &[
        "template_declaration",
        "function_definition",
        "lambda_expression",
        "compound_statement",
        "for_statement",
        "for_range_loop",
        "if_statement",
        "while_statement",
        "switch_statement",
        "catch_clause",
    ],
    roles: &[
        &[
            ("qualified_identifier", Field("scope"), Skip),
            // `run<f>()`: where a type can stand too, the grammar takes the name for one. The type of an alias and the
            // one behind `->` are read as well: `A a(1)` after `using A = K;`, and `return {1};`, call the constructor of
            // `K` and do not name it.
            ("type_descriptor", Only("type"), Given),
            ("qualified_identifier", Field("name"), Member),
            // `k.save` is a function when `save` is static.
            ("field_expression", Field("argument"), Read),
            ("field_expression", Field("field"), Member),
            ("lambda_expression", Field("declarator"), Name),
            // `template <typename Args>`: the name is that of a type, below.
            ("type_parameter_declaration", Leaf, Bind),
            ("variadic_type_parameter_declaration", Leaf, Bind),
            ("optional_type_parameter_declaration", Field("name"), Bind),
            ("abstract_function_declarator", Field("parameters"), Apart),
            ("optional_parameter_declaration", Field("declarator"), Bind),
            ("for_range_loop", Field("declarator"), Bind),
            ("for_range_loop", Field("right"), Before),
            ("field_initializer", First, Skip),
        ],
        C_ROLES,
    ],
    ..NOTHING
};

pub(super) static OBJC: ValueGrammar = ValueGrammar {
    symbols: &["selector_expression"],
    strings: &["string_content"],
    finders: &[
        ("NSSelectorFromString", At(0)),
        ("sel_registerName", At(0)),
        ("dlsym", At(1)),
    ],
    scopes: &[
        "method_definition",
        "function_definition",
        "block_literal",
        "compound_statement",
        "for_statement",
        "catch_clause",
    ],
    binds_in_order: true,
    expressions: &[
        "call_expression",
        "subscript_expression",
        "message_expression",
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
