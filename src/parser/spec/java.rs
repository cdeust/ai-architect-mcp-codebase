// parser::spec::java — the Java LangSpec row (ADR-0055 phase 3; issue #220
// phase 2: migrated to the declarative deep path). Java's type system carries
// the full OO spread the spec model must express structurally: interfaces and
// annotations (→ `Trait`), enums with constants (→ `Enum` + `Variant`),
// records (→ `Struct`), class-member fields (→ `Constant`), and — the two
// genuinely behavioral divergences — modifier-keyword visibility
// (`public`/`private`/`protected`, not a name convention) and a SPLIT
// inheritance model (`extends` one superclass vs `implements` an interface
// list, with different property keys and edge kinds).
//
// issue #220 phase 2: production now runs Java through
// `JavaDeclarativeConventions` (below) — all six required
// `LanguageConventions` methods, plus the *defaulted* `node_visibility`, are
// driven by `JAVA_RULES: ConventionSpec` through the shared
// `DeclarativeConventions` engine (`declarative.rs`), exactly as Go's phase 1
// migration. `class_inheritance` — an EIGHTH, also-defaulted trait method
// Java overrides for its extends/implements split — is NOT part of
// `ConventionSpec` (design comment §2 sketches a declarative
// `implements_field` extension but scopes it below the six required methods)
// and stays hand-written (`java_inheritance.rs`): an honest, METHOD-granularity escape hatch, not a
// whole-trait one. Folding it into a shared node-kind-matching mechanism
// risked a real parity break — `extract_superclass` keeps a superclass's
// generic type args verbatim by stripping the `extends` keyword from the
// WHOLE field text, not by walking `type_identifier`/`scoped_type_identifier`
// children the way Python's default `class_inheritance` does — a shape
// distinct from every proven `ConventionSpec` variant. See the PR body's
// "what needed the escape hatch" section.
//
// The hand-written `JavaConventions` (`java_hand_written.rs`) is KEPT, unused by `JAVA_SPEC`, as
// the rollback path and the parity oracle for
// `java_declarative_parity_tests.rs` (ADR rollback discipline — never deleted
// in the same PR that introduces its declarative row). The PRE-EXISTING
// `java_parity_tests.rs` (ADR-0055 walker→spec migration) is untouched and
// still pins the same corpus against a frozen ground-truth transcript — see
// `java_declarative_parity_tests.rs`'s module doc comment for why both are
// kept as independent oracles rather than merged.
//
// Every node-kind string in JAVA_SPEC is a real kind in tree-sitter-java's
// node-types.json (the spec-validation guard asserts it).
// source: tree-sitter-java 0.23.5 src/node-types.json
// (github.com/tree-sitter/tree-sitter-java, pinned in Cargo.lock).

use tree_sitter::Node;

use super::conventions::{CallEntry, ClassInheritance, ImportEntry, LanguageConventions};
use super::declarative::DeclarativeConventions;
use super::declarative_rules::{
    CallEntryRule, CallSiteQnScheme, CalleeDispatchRow, CalleeTransform, ConventionSpec,
    ImportRule, ModifierSource, PropertySet, QnScheme, RefToRule, VisibilityRule,
};
use super::java_inheritance::java_class_inheritance;
use super::lang_spec::LangSpec;
use crate::parser::Language;

// Java-grammar node kinds / fields read by the conventions (the structural
// ones are in JAVA_SPEC and validated by the guard).
// source: tree-sitter-java 0.23.5 node-types.json.
pub(super) const JAVA_MODIFIERS: &str = "modifiers";
pub(super) const JAVA_CALL_NAME_FIELD: &str = "name";
pub(super) const JAVA_CALL_TYPE_FIELD: &str = "type";

/// Java's six-required-method + `node_visibility` behavior as a
/// `ConventionSpec` data row (issue #220 phase 2). Every value below is read
/// directly off `JavaConventions` (`java_hand_written.rs`, preserved as the parity
/// oracle) — this row reproduces it exactly, proven by
/// `java_declarative_parity_tests.rs`.
pub(super) static JAVA_RULES: ConventionSpec = ConventionSpec {
    // JavaConventions::node_visibility / visibility_from_modifiers: scan the
    // declaration's immediate children for a `modifiers` child (never a named
    // field in tree-sitter-java's grammar — see `ModifierSource::ChildKind`'s
    // doc comment), first matching keyword wins, else "package"
    // (package-private, Java's default — JLS §6.6). `visibility_of` (name
    // only, no node) is unreachable for Java (every caller goes through
    // `node_visibility`); it returns `default_label`, matching
    // `JavaConventions::visibility_of`'s unconditional `"package"`.
    visibility: VisibilityRule::ModifierKeyword {
        modifier_source: ModifierSource::ChildKind(JAVA_MODIFIERS),
        candidates: &[
            ("public", "public"),
            ("private", "private"),
            ("protected", "protected"),
        ],
        default_label: "package",
    },
    // JavaConventions::receiver_type: unreachable for Java (methods scope by
    // enclosing type, not a receiver node; `method_node_kinds` is empty) —
    // `None` reproduces the unconditional empty-string return.
    receiver_pattern: None,
    // JavaConventions::def_qn: `{scope}::{name}#{seq}`.
    qn_scheme: QnScheme::SeqSuffixed,
    // JavaConventions::call_callee: `method_invocation` carries the callee in
    // its `name` field; `object_creation_expression` (`new Foo()`) carries it
    // in `type` instead — one wildcard-node-kind row with a fallback field,
    // kept verbatim (no separator splitting), only gated on non-empty (no
    // identifier-leading-char gate, unlike Go).
    callee_dispatch: &[CalleeDispatchRow {
        node_kind: None,
        field: JAVA_CALL_NAME_FIELD,
        fallback_field: Some(JAVA_CALL_TYPE_FIELD),
        transform: CalleeTransform::Verbatim,
        require_leading_ident: false,
        suffix: None,
    }],
    // JavaConventions::call_entry: `{caller}::call@{line}:{col}#{seq}`,
    // `Calls`, ref_to = the callee verbatim, `package` (NOT `public` — Java's
    // call-site visibility literal differs from Go's), `[callee_name]`.
    call_entry: CallEntryRule {
        qn_scheme: CallSiteQnScheme::LineColSeq,
        ref_kind: "Calls",
        ref_to: RefToRule::Verbatim,
        visibility: "package",
        properties: PropertySet::CalleeOnly,
    },
    // JavaConventions::imports_of: `import a.b.C;` / `import static
    // a.b.C.method;` — one statement is one import; strip the `import` and
    // `static` keywords (in that order, matching the original's two chained
    // `trim_start_matches` calls) and a trailing `;`, keep the dotted path
    // verbatim.
    import_rule: ImportRule::StatementStrip {
        strip_prefixes: &["import", "static"],
        trim_end: &[';'],
        delimiter_pair: None,
    },
};

static JAVA_DECLARATIVE_CONVENTIONS: DeclarativeConventions = DeclarativeConventions(&JAVA_RULES);

/// Production Java conventions (issue #220 phase 2): delegates every
/// `ConventionSpec`-expressible method to `JAVA_DECLARATIVE_CONVENTIONS`, and
/// hand-implements `class_inheritance` (the one method that does not yet fit
/// any `ConventionSpec` rule variant — see the module doc comment). An
/// honest, method-granularity escape hatch: six methods are data, one is
/// code, and which is which is visible at the call site, not hidden behind a
/// blanket "Java needs a hand-written impl" classification.
pub(super) struct JavaDeclarativeConventions;

impl LanguageConventions for JavaDeclarativeConventions {
    fn visibility_of(&self, name: &str) -> String {
        JAVA_DECLARATIVE_CONVENTIONS.visibility_of(name)
    }

    fn node_visibility(&self, source: &str, node: Node, name: &str) -> String {
        JAVA_DECLARATIVE_CONVENTIONS.node_visibility(source, node, name)
    }

    fn receiver_type(&self, receiver_text: &str) -> String {
        JAVA_DECLARATIVE_CONVENTIONS.receiver_type(receiver_text)
    }

    fn def_qn(&self, scope: &str, name: &str, seq: u64) -> String {
        JAVA_DECLARATIVE_CONVENTIONS.def_qn(scope, name, seq)
    }

    fn call_callee(&self, source: &str, call_node: Node) -> Option<String> {
        super::java_callee::callee(source, call_node)
            .or_else(|| JAVA_DECLARATIVE_CONVENTIONS.call_callee(source, call_node))
    }

    fn call_entry(
        &self,
        source: &str,
        call_node: Node,
        caller_qn: &str,
        callee: &str,
        seq: u64,
    ) -> CallEntry {
        JAVA_DECLARATIVE_CONVENTIONS.call_entry(source, call_node, caller_qn, callee, seq)
    }

    fn imports_of(
        &self,
        source: &str,
        spec: &LangSpec,
        import_stmt: Node,
        scope: &str,
    ) -> Vec<ImportEntry> {
        JAVA_DECLARATIVE_CONVENTIONS.imports_of(source, spec, import_stmt, scope)
    }

    fn class_inheritance(&self, source: &str, spec: &LangSpec, node: Node) -> ClassInheritance {
        java_class_inheritance(source, spec, node)
    }
}

static JAVA_DECLARATIVE_CONVENTIONS_WRAPPER: JavaDeclarativeConventions =
    JavaDeclarativeConventions;

/// The Java language spec row. All node-kind strings: tree-sitter-java 0.23.5
/// node-types.json (validated by the spec guard). Java populates the OO
/// structural fields (`interface_node_kinds`, `enum_node_kinds`,
/// `variant_node_kinds`, `variable_field_kinds`, `body_wrapper_kinds`) and
/// leaves the Go/Python-specific fields (receiver, type specs, decorators,
/// module-level value decls, `extends_field`) empty/`None` — Java's inheritance
/// is handled by the `class_inheritance` override, not `extends_field`.
pub(crate) static JAVA_SPEC: LangSpec = LangSpec {
    language: Language::Java,
    skip_node_kinds: &["package_declaration"],
    // The compact constructor of a record (JLS §8.10.4.2) and the element of an annotation (JLS §9.6.1) are called as the
    // others are.
    function_node_kinds: &[
        "method_declaration",
        "constructor_declaration",
        "compact_constructor_declaration",
        "annotation_type_element_declaration",
    ],
    method_node_kinds: &[],
    class_node_kinds: &["class_declaration", "record_declaration"],
    interface_node_kinds: &["interface_declaration", "annotation_type_declaration"],
    enum_node_kinds: &["enum_declaration"],
    variant_node_kinds: &["enum_constant"],
    member_constant_kinds: &[],
    decorated_def_kinds: &[],
    decorator_node_kind: None,
    base_node_kinds: &[],
    type_decl_node_kinds: &[],
    type_spec_node_kinds: &[],
    struct_type_kind: None,
    interface_type_kind: None,
    field_container_kinds: &[],
    field_node_kinds: &[],
    variable_field_kinds: &["field_declaration"],
    body_wrapper_kinds: &["enum_body_declarations"],
    class_body_kinds: &[],
    function_body_kinds: &[],
    value_decl_node_kinds: &[],
    value_spec_node_kinds: &[],
    value_name_kind: "identifier",
    variable_declarator_kind: Some("variable_declarator"),
    import_node_kinds: &["import_declaration"],
    import_spec_kinds: &[],
    // A constructor is called by `new`, by `this(..)` and `super(..)`, and by each enum constant (JLS §8.8, §8.9.1); a
    // method reference names a method that its receiver calls (JLS §15.13): see `java_callee` (ADR-0067).
    call_node_kinds: &[
        "method_invocation",
        "object_creation_expression",
        "explicit_constructor_invocation",
        "method_reference",
        "enum_constant",
    ],
    // Not adopted (issue #92): `new T()` is already an `object_creation_expression`
    // CallSite the resolver turns into a Uses edge.
    type_construction_kinds: &[],
    name_field: "name",
    body_field: Some("body"),
    type_field: "type",
    receiver_field: None,
    import_path_field: None,
    extends_field: None,
    value_name_field: None,
    value_type_field: None,
    return_type_field: None,
    construction_type_field: None,
    ts_language: || tree_sitter_java::LANGUAGE.into(),
    embedded: &[],
    // issue #220 phase 2: production runs the declarative-backed wrapper, not
    // the hand-written `JavaConventions` — see the module doc comment for the
    // rollback story.
    conventions: &JAVA_DECLARATIVE_CONVENTIONS_WRAPPER,
    c_family: None,
    cpp_family: None,
    objc_family: None,
    ts_family: None,
    ts_language_by_ext: None,
    rust_family: None,
};
