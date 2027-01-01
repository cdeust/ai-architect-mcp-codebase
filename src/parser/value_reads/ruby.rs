//! The row of `grammars` for Ruby.

use super::grammars::{Names::At, ValueGrammar, Where, NOTHING};
use super::Role::{Bind, Callee, Named, Read, Skip, Word};
use Where::{Any, Field, Only};

pub(super) static RUBY: ValueGrammar = ValueGrammar {
    // A bare word that is no local variable calls the method of that name, and no call site is recorded for it.
    bare_is_member: true,
    symbols: &["simple_symbol", "bare_symbol"],
    expressions: &["call", "element_reference"],
    strings: &["string_content"],
    finders: &[
        ("send", At(0)),
        ("public_send", At(0)),
        ("__send__", At(0)),
        ("method", At(0)),
        ("instance_method", At(0)),
    ],
    skipped: &["undef"],
    scopes: &["method", "singleton_method", "block", "do_block", "lambda"],
    // source: Ruby documentation, "Assignment": a local variable exists from the assignment on, as the parser reads it.
    binds_in_order: true,
    closed_scopes: &["method", "singleton_method"],
    transparent: &["parenthesized_statements"],
    roles: &[&[
        ("delimited_symbol", Any, Named),
        // `{ name: }` is `{ name: name }`.
        ("pair", Only("key"), Word),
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
