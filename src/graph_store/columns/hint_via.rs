// graph_store::hint_via: the `CallSite.receiver_hint_via` values of a hint the
// parser read off a receiver that spells its own type (issue #355).

/// The value of a hint read off a receiver that is a tuple-struct constructor
/// or a struct literal, written in place or bound by a single `let` (Rust), or
/// a TypeScript/JavaScript local bound once to `new T(..)` or a Python local
/// bound once to `T(..)` (issue #444). The
/// resolver keeps only candidates defined in the caller's own file for such a
/// hint: the hint is the last path segment, and a namesake type elsewhere would
/// otherwise be a candidate.
/// source: parser::spec::rust_constructed_receiver, parser::spec::ts_receiver
/// and parser::spec::py_receiver write it, resolver::calls::gates reads it.
pub(crate) const RECEIVER_HINT_VIA_CONSTRUCTED: &str = "constructed";

/// The exact module and exported name of a directly bound Python constructor.
pub(crate) const RECEIVER_HINT_VIA_PY_DIRECT_IMPORT: &str = "py-direct-import";

/// The sibling stem and original named export of a constructor import.
pub(crate) const RECEIVER_HINT_VIA_TS_DIRECT_IMPORT: &str = "ts-direct-import";

/// The value of a hint read off `Type::assoc(..)` written in place, whose
/// declared return type is `Self` or the type itself: the weaker return-type
/// tier, with the same same-file restriction.
pub(crate) const RECEIVER_HINT_VIA_CONSTRUCTED_RETURN_TYPE: &str = "constructed-return-type";

/// The `receiver_hint_via` prefix of a hint whose return type is shown by a
/// `use` of a path of the same crate (`crate::`, `self::`, `super::`); the whole
/// path as written follows the colon (`return-type-local-import:crate::Set`). In
/// a test, bench, example or bin target, `crate` names that target and not the
/// library, so the resolver keeps only candidates of the target the file belongs
/// to (issue #357). A type defined in the module keeps `return-type`.
/// source: parser::spec::rust_return_type writes it, resolver::calls::gates reads it.
pub(crate) const RECEIVER_HINT_VIA_LOCAL_IMPORT_PREFIX: &str = "return-type-local-import:";

/// The `receiver_hint_via` prefix of a hint read off `let x = Type::assoc(..)`;
/// the name of `assoc` follows the colon (`assoc:new`). The written path names
/// the type `assoc` belongs to, not the type it returns, so the resolver keeps a
/// candidate only when `assoc` of that type returns `Self`, the type or the type
/// with generic arguments (issue #370).
/// source: parser::spec::rust_call_site writes it, resolver::calls::gates reads it.
pub(crate) const RECEIVER_HINT_VIA_ASSOC_PREFIX: &str = "assoc:";

/// The `receiver_hint_via` of a C++ member call written through `this`
/// (`this->f()`, `(*this).f()`): the receiver is the caller's own class, and
/// the hint stays empty (issue #406).
/// source: parser::spec::cpp_receiver writes it, resolver::calls::member_calls reads it.
pub(crate) const RECEIVER_HINT_VIA_CPP_THIS: &str = "cpp-this";

/// The `receiver_hint_via` of a C++ member call whose receiver is a parameter
/// or a local declared with an explicit type (`Bloom* p` then `p->f()`): the
/// hint is that type as written, without qualifiers, pointer, reference or
/// generic arguments.
/// source: parser::spec::cpp_receiver writes it, resolver::calls::member_calls reads it.
pub(crate) const RECEIVER_HINT_VIA_CPP_DECLARED: &str = "cpp-declared";

/// The `receiver_hint_via` of a C++ member call whose receiver has a declared
/// type (as `cpp-declared`) whose own first name a scope of the caller's body
/// declares before the receiver: a using-declaration, a `using X = T`, a
/// `typedef` or a local class (issue #412 point 3). The graph holds no node for
/// such a declaration, so the resolver reads the type by path suffix and looks
/// the name up in no enclosing scope of the caller.
/// source: parser::spec::cpp_declared writes it, resolver::calls::member_calls reads it.
pub(crate) const RECEIVER_HINT_VIA_CPP_DECLARED_LOCAL_NAME: &str = "cpp-declared-local-name";

/// The `receiver_hint_via` of a C++ call written with a qualifier (`a::b::f()`):
/// the hint is the qualifier. The callee name is always the last segment, so the
/// hint is the only trace of the qualifier the resolver has.
/// source: parser::spec::cpp_receiver writes it, resolver::calls::member_calls reads it.
pub(crate) const RECEIVER_HINT_VIA_CPP_QUALIFIER: &str = "cpp-qualifier";

/// A proven same-file TypeScript readonly field receiver.
pub(crate) const RECEIVER_HINT_VIA_TS_FIELD_CHAIN: &str = "ts-field-chain";

/// Objective-C `[self selector]`: the parser supplies an exact method QN
/// only when file-local owner and class/instance dispatch are proven.
pub(crate) const RECEIVER_HINT_VIA_OBJC_SELF: &str = "objc-self";

/// Java method qualifier proven as an unshadowed same-package type candidate.
pub(crate) const RECEIVER_HINT_VIA_JAVA_STATIC: &str = "java-static";

/// A proven same-file Python field receiver.
pub(crate) const RECEIVER_HINT_VIA_PY_FIELD_CHAIN: &str = "py-field-chain";
