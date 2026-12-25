// resolver::calls::gates: the three receiver gates `resolve_single_call` consults
// before the by-name ambiguity policy (same-class receiver, Rust local binding,
// TypeScript/JavaScript and Python constructed local).
// Moved out of `calls.rs` to keep it under the size cap; behavior unchanged.

use super::reason::{self, Decline, Gated};
use super::*;

/// Objective-C self dispatch is either backed by the exact file-local
/// method QN or unresolved. Never fall back to another method by selector.
pub(super) fn objc_self_gate(ctx: &ResolveContext, site: &CallSite) -> Option<Gated> {
    use crate::graph_store::RECEIVER_HINT_VIA_OBJC_SELF;
    if ctx.provider.language() != "objc" || site.receiver_hint_via != RECEIVER_HINT_VIA_OBJC_SELF {
        return None;
    }
    let target = ctx.idx.by_qn.get(site.receiver_hint).filter(|target| {
        site.caller_label == "Method"
            && target.label == "Method"
            && extract_file_prefix_or_self(&target.qualified_name)
                == extract_file_prefix_or_self(site.caller_qn)
    });
    let outcome = target.map_or(PolicyResolution::NotFound, |t| {
        receiver::receiver_bound(t.clone())
    });
    Some((outcome, None))
}

/// Same-class receiver call on a Method caller — Rust `self.<m>` /
/// `Self::<m>` (issue #283), Python `self.<m>` and TypeScript `this.<m>`
/// (issue #290): resolved against the caller's enclosing type BEFORE
/// `resolve_single_call`'s by-name lookup, which would otherwise try (and
/// always fail) to find a symbol literally named "self.<m>" / "this.<m>" —
/// see receiver/mod.rs's module doc. Which languages take part is decided by
/// `LanguageProvider::self_value_prefix`/`self_type_prefix`, not here.
///
/// precondition: `site.callee`/`site.caller_qn`/`site.caller_label` come
/// from the same `CallSite` row `resolve_single_call` was called with.
/// postcondition: `None` when the gate does not apply (the language has no
/// same-class receiver spelling, the caller is not a Method, or the callee
/// isn't receiver-shaped) — the caller must fall through to the
/// pre-existing by-name path. `Some(_)` is a final answer for a
/// receiver-shaped callee and is NEVER a bare-name-lookup fallback:
/// `resolve_receiver_bound` returns `Some(NotFound)` / `Some(Ambiguous)`
/// rather than `None` for those outcomes (receiver/mod.rs postcondition) —
/// this is what preserves the zero-false-callers property this module's
/// tests defend.
pub(super) fn same_class_receiver_gate(ctx: &ResolveContext, site: &CallSite) -> Option<Gated> {
    let spelling = receiver::ReceiverSpelling::of(ctx.provider);
    if !spelling.binds_same_class_receiver() || site.caller_label != "Method" {
        return None;
    }
    let form = receiver::classify(site.callee, &spelling);
    if !matches!(
        form,
        receiver::ReceiverForm::SelfValue(_) | receiver::ReceiverForm::SelfType(_)
    ) {
        return None;
    }
    receiver::resolve_receiver_bound(ctx.idx, &form, receiver::impl_qn_of(site.caller_qn))
        .map(|resolution| (resolution, None))
}

/// Rust `<local>.<m>` on ANY caller (not gated to `Method`, unlike the
/// `self`/`Self` gate above — a free function's local variable qualifies
/// exactly as well as a method's): resolved against the parser-attached
/// `CallSite.receiver_hint` BEFORE `resolve_single_call`'s by-name lookup,
/// which would otherwise try (and always fail) to find a symbol literally
/// named "<local>.<m>" — see receiver.rs's module doc and issue #283 palier
/// 3 (lot 6).
///
/// precondition: `site.callee`/`site.receiver_hint` come from the same
/// `CallSite` row `resolve_single_call` was called with; `file_id` is the
/// caller's own file id.
/// postcondition: `None` when the gate does not apply (non-Rust caller,
/// callee isn't `<ident>.<m>`-shaped, or `receiver_hint` is empty — no hint
/// attached, meaning the parser found no once-bound-and-typed local) — the
/// caller must fall through to the pre-existing by-name path. `Some(_)` is a
/// final answer for a hinted local receiver and is NEVER a bare-name-lookup
/// fallback, mirroring `same_class_receiver_gate`'s zero-false-callers discipline.
/// A declined call carries why (issue #393), so its site can name the rule.
pub(super) fn rust_local_receiver_gate(
    ctx: &ResolveContext,
    site: &CallSite,
    file_id: &str,
) -> Option<Gated> {
    if ctx.provider.language() != "rust" || site.receiver_hint.is_empty() {
        return None;
    }
    let constructed = site.receiver_hint_via == crate::graph_store::RECEIVER_HINT_VIA_CONSTRUCTED
        || site.receiver_hint_via == crate::graph_store::RECEIVER_HINT_VIA_CONSTRUCTED_RETURN_TYPE;
    let m = hinted_method(ctx, site, constructed)?;
    if let Some(gated) = written_path_gate(ctx, site, &m) {
        return Some(gated);
    }
    let assoc = site
        .receiver_hint_via
        .strip_prefix(crate::graph_store::RECEIVER_HINT_VIA_ASSOC_PREFIX);
    if let Some(assoc) = assoc {
        // `let x = Type::assoc(..)`: `Type` is where `assoc` lives, not what it
        // returns (issue #370). Only an owner whose `assoc` builds it counts.
        let resolution = receiver::resolve_local_receiver_where(
            ctx.idx,
            site.receiver_hint,
            &m,
            file_id,
            |candidate| ctx.assoc.builds_owner(candidate, assoc),
        );
        return Some((resolution, None));
    }
    let imported_from = site
        .receiver_hint_via
        .strip_prefix(crate::graph_store::RECEIVER_HINT_VIA_IMPORT_PREFIX);
    if let Some(declined) = foreign_import_decline(ctx, imported_from) {
        return Some(declined);
    }
    resolve_by_hint(ctx, site, &m, file_id, imported_from, constructed)
}

/// `<local>.<m>` whose receiver the parser typed by a construction the
/// enclosing function proves (issue #444): TypeScript/JavaScript `new T(..)`
/// (`parser::spec::ts_receiver`) and Python `T(..)` (`parser::spec::py_receiver`).
/// Bound to `T::<m>` when the caller's own file defines the class `T` with a
/// method `m`. The class is read in the caller's file only: an imported `T`
/// is not traced through the import here. The cases where `T(..).m` is not
/// `T`'s own `m` never reach this gate, because the parser emits no hint for
/// them: a TypeScript `static m` (`ts_receiver::facts::FileFacts::instance_method_of`);
/// for Python, every refusal of `py_receiver::FileFacts::method_owner` (see
/// the module header of `py_receiver`). For a Python `m` that `T` inherits,
/// the hint is not `T` but the one class of `T`'s chain that binds `m`, so
/// this gate binds that class's `m`.
///
/// postcondition: `None` when the gate does not apply (another language, no
/// `constructed` hint, callee not `<ident>.<m>`-shaped) AND when the file holds no
/// class `T` owning `m` — the call then falls through to the by-name path it
/// took before this gate existed. Otherwise its answer, `Ambiguous` included,
/// is final: one method of `T` binds; several (two classes named `T` in one
/// file, e.g. in two namespaces) stay ambiguous without the by-name path.
pub(super) fn constructed_local_receiver_gate(
    ctx: &ResolveContext,
    site: &CallSite,
    file_id: &str,
) -> Option<Gated> {
    if ctx.provider.language() == "python"
        && site.receiver_hint_via == crate::graph_store::RECEIVER_HINT_VIA_PY_FIELD_CHAIN
    {
        let segments: Vec<_> = site.callee.split('.').collect();
        let [base, field, method] = segments.as_slice() else {
            return Some((PolicyResolution::NotFound, None));
        };
        if ![base, field, method]
            .into_iter()
            .all(|s| receiver::is_plain_ident(s))
        {
            return Some((PolicyResolution::NotFound, None));
        }
        return Some((
            receiver::resolve_local_receiver_in_file(ctx.idx, site.receiver_hint, method, file_id),
            None,
        ));
    }
    if !matches!(ctx.provider.language(), "typescript" | "python")
        || site.receiver_hint.is_empty()
        || site.receiver_hint_via != crate::graph_store::RECEIVER_HINT_VIA_CONSTRUCTED
    {
        return ts_field_chain_gate(ctx, site, file_id);
    }
    let receiver::ReceiverForm::Local { m, .. } =
        receiver::classify(site.callee, &receiver::ReceiverSpelling::of(ctx.provider))
    else {
        return None;
    };
    match receiver::resolve_local_receiver_in_file(ctx.idx, site.receiver_hint, &m, file_id) {
        PolicyResolution::NotFound => None,
        resolution => Some((resolution, None)),
    }
}

/// A return type named only by a `use` of a crate the latest index pass did not
/// record as a library of this repository declines (issues #348, #349, #358): a
/// foreign crate's type of that name would match a namesake. Without recorded
/// facts no crate is known to be foreign.
fn foreign_import_decline(ctx: &ResolveContext, imported_from: Option<&str>) -> Option<Gated> {
    if imported_from.is_none_or(|root| ctx.evidence.crate_names.contains(root)) {
        return None;
    }
    let decline = if ctx.evidence.known {
        Decline::ForeignReturnType
    } else {
        Decline::Scope(reason::SCOPE_UNKNOWN_CARGO_FACTS)
    };
    Some((PolicyResolution::NotFound, Some(decline)))
}

/// The method a hinted Rust receiver call names, when the receiver is one the
/// hint can speak for. `Tier(1).join`, `make(1).join`: the receiver is an
/// expression, so the spelling analysis finds no plain identifier before the
/// dot. A constructor (issue #355) or a call of a local closure whose result the
/// parser types (issue #390) carries a hint; a receiver that only spans lines
/// (`s\n.push`) is no call and is not admitted here.
fn hinted_method(ctx: &ResolveContext, site: &CallSite, constructed: bool) -> Option<String> {
    let form = receiver::classify(site.callee, &receiver::ReceiverSpelling::of(ctx.provider));
    match form {
        receiver::ReceiverForm::Local { m, .. } => Some(m),
        receiver::ReceiverForm::None if constructed || receiver::ends_in_call(site.callee) => {
            receiver::in_place_method(site.callee)
        }
        _ => None,
    }
}

/// The lookup of a hinted receiver's type once no path, `assoc:` or foreign
/// import rule has answered: alias decline, crate scope, same-file preference for
/// a constructed receiver, and the return-type relabel.
fn resolve_by_hint(
    ctx: &ResolveContext,
    site: &CallSite,
    m: &str,
    file_id: &str,
    imported_from: Option<&str>,
    constructed: bool,
) -> Option<Gated> {
    let local_path = site
        .receiver_hint_via
        .strip_prefix(crate::graph_store::RECEIVER_HINT_VIA_LOCAL_IMPORT_PREFIX);
    let via_return_type = imported_from.is_some()
        || local_path.is_some()
        || site.receiver_hint_via == crate::graph_store::RECEIVER_HINT_VIA_RETURN_TYPE
        || site.receiver_hint_via == crate::graph_store::RECEIVER_HINT_VIA_CONSTRUCTED_RETURN_TYPE;
    if via_return_type && receiver::names_a_type_alias(ctx.idx, site.receiver_hint) {
        // A return type that is an alias names another type; the lookup by
        // last segment would match a namesake (issues #348 and #349).
        let decline = Decline::Scope(reason::SCOPE_TYPE_ALIAS_RETURN);
        return Some((PolicyResolution::NotFound, Some(decline)));
    }
    let (resolution, restricted) = scoped_lookup(ctx, site, m, file_id, local_path, constructed);
    let declined = restricted && !constructed && resolution == PolicyResolution::NotFound;
    let decline = declined.then_some(Decline::Scope(reason::SCOPE_CRATE));
    let resolution = if via_return_type {
        receiver::relabel_as_return_type(resolution)
    } else {
        resolution
    };
    Some((resolution, decline))
}

/// The candidates of the hinted type: this file's for a constructed receiver, the
/// target crate's when a `use crate::X` restricts them (issue #357), else the
/// bound lookup. The flag tells whether a crate restriction applied.
fn scoped_lookup(
    ctx: &ResolveContext,
    site: &CallSite,
    m: &str,
    file_id: &str,
    local_path: Option<&str>,
    constructed: bool,
) -> (PolicyResolution<SymbolEntry>, bool) {
    let scope = local_path.map(|path| {
        super::crate_scope::CrateScope::of(ctx.evidence, ctx.file_imports, file_id, path)
    });
    let restricted = scope
        .as_ref()
        .is_some_and(super::crate_scope::CrateScope::restricts);
    let resolution = match scope.filter(super::crate_scope::CrateScope::restricts) {
        _ if constructed => {
            receiver::resolve_local_receiver_in_file(ctx.idx, site.receiver_hint, m, file_id)
        }
        // `use crate::X` in a test, bench, example or bin target: only the
        // candidates of the target `crate` names there (issue #357).
        Some(scope) => receiver::resolve_local_receiver_where(
            ctx.idx,
            site.receiver_hint,
            m,
            file_id,
            |candidate| {
                scope.admits(
                    ctx.evidence,
                    &extract_file_prefix_or_self(&candidate.qualified_name),
                )
            },
        ),
        None => receiver::resolve_local_receiver_bound(ctx.idx, site.receiver_hint, m, file_id),
    };
    (resolution, restricted)
}

/// How a hint that names its owner by a path is read (issues #368, #373, #380).
struct PathRule<'e> {
    /// The hint the candidates are looked up with: its last segment is the
    /// type name.
    hint: String,
    /// `None`: the path cannot be read, so the call declines.
    path: Option<receiver::WrittenPath<'e>>,
    /// The call goes back to the lookup by name when no owner matches: a
    /// cargo-less tree whose `use` starts with a name that may be this crate.
    fallback: bool,
    /// The hint was read off a return type: the weaker evidence applies.
    return_type: bool,
}

/// The receiver call resolved against the owner a path names, when the hint
/// comes with one: written in the binding (`b::Set::new()`, #368), shown by a
/// `use crate::..` for a return type (#373), or bound by a `use` (explicit or
/// glob) of the caller's module, in the order `receiver::bind` gives (#380). `None` when no path applies (the caller then keeps
/// the lookup by name). No same-file preference applies to a path.
fn written_path_gate(ctx: &ResolveContext, site: &CallSite, m: &str) -> Option<Gated> {
    let facts = receiver::PathFacts {
        idx: ctx.idx,
        evidence: ctx.evidence,
        imports: ctx.imports,
    };
    let rule = path_rule(ctx, &facts, site, m)?;
    let assoc = site
        .receiver_hint_via
        .strip_prefix(crate::graph_store::RECEIVER_HINT_VIA_ASSOC_PREFIX);
    let decline = rule
        .path
        .is_none()
        .then_some(Decline::Scope(reason::SCOPE_WRITTEN_PATH));
    let resolution = match &rule.path {
        None => PolicyResolution::NotFound,
        Some(path) => receiver::resolve_local_receiver_strict(ctx.idx, &rule.hint, m, |c| {
            path.admits(c) && assoc.is_none_or(|a| ctx.assoc.builds_owner(c, a))
        }),
    };
    if rule.fallback && resolution == PolicyResolution::NotFound {
        return None;
    }
    let resolution = if rule.return_type {
        receiver::relabel_as_return_type(resolution)
    } else {
        resolution
    };
    Some((resolution, decline))
}

/// A `PathRule` that never falls back to the lookup by name on its own.
fn rule_of<'e>(
    hint: &str,
    path: Option<receiver::WrittenPath<'e>>,
    return_type: bool,
) -> PathRule<'e> {
    PathRule {
        hint: hint.to_string(),
        path,
        fallback: false,
        return_type,
    }
}

/// The path rule of `site`'s hint, as described on `written_path_gate`.
fn path_rule<'e>(
    ctx: &ResolveContext,
    facts: &receiver::PathFacts<'e>,
    site: &CallSite,
    m: &str,
) -> Option<PathRule<'e>> {
    use crate::graph_store::{
        RECEIVER_HINT_VIA_ASSOC_PREFIX as ASSOC, RECEIVER_HINT_VIA_CONSTRUCTED as CONSTRUCTED,
        RECEIVER_HINT_VIA_CONSTRUCTED_RETURN_TYPE as CONSTRUCTED_RETURN_TYPE,
        RECEIVER_HINT_VIA_LOCAL_IMPORT_PREFIX as LOCAL_IMPORT,
    };
    let (hint, via) = (site.receiver_hint, site.receiver_hint_via);
    let read_off_binding = via.is_empty() || via.starts_with(ASSOC);
    if hint.contains("::") {
        let path = receiver::WrittenPath::of(facts, site.caller_qn, hint);
        return read_off_binding.then(|| rule_of(hint, path, false));
    }
    if let Some(local) = via.strip_prefix(LOCAL_IMPORT) {
        return local_import_rule(ctx, facts, site, local);
    }
    if !(read_off_binding || via == CONSTRUCTED || via == CONSTRUCTED_RETURN_TYPE) {
        // A return type is named in the module of its function, not the caller's.
        return None;
    }
    bound_rule(ctx, facts, site, m)
}

/// The rule of a return type shown by a `use crate::X` (#373): `None` for a
/// path outside the library, or for a test, bench, example or bin target,
/// which keeps its `CrateScope` (#357).
fn local_import_rule<'e>(
    ctx: &ResolveContext,
    facts: &receiver::PathFacts<'e>,
    site: &CallSite,
    local: &str,
) -> Option<PathRule<'e>> {
    let file_id = extract_file_prefix_or_self(site.caller_qn);
    let scope = super::crate_scope::CrateScope::of(ctx.evidence, ctx.file_imports, &file_id, local);
    if !local.starts_with("crate::") || scope.restricts() {
        return None;
    }
    Some(rule_of(
        local,
        receiver::WrittenPath::of(facts, site.caller_qn, local),
        true,
    ))
}

/// The rule of a bare type name bound by a `use` (explicit or glob) of the
/// caller's module, in the order `receiver::bind` gives (#380).
fn bound_rule<'e>(
    ctx: &ResolveContext,
    facts: &receiver::PathFacts<'e>,
    site: &CallSite,
    m: &str,
) -> Option<PathRule<'e>> {
    use crate::graph_store::{
        RECEIVER_HINT_VIA_ASSOC_PREFIX as ASSOC,
        RECEIVER_HINT_VIA_CONSTRUCTED_RETURN_TYPE as CONSTRUCTED_RETURN_TYPE,
    };
    let (hint, via) = (site.receiver_hint, site.receiver_hint_via);
    let assoc = via.strip_prefix(ASSOC);
    let admits_any = |hint: &str, path: &receiver::WrittenPath| {
        receiver::resolve_local_receiver_strict(ctx.idx, hint, m, |c| {
            path.admits(c) && assoc.is_none_or(|a| ctx.assoc.builds_owner(c, a))
        }) != PolicyResolution::NotFound
    };
    let name = receiver::strip_generics(hint);
    match receiver::bind(
        facts,
        site.caller_qn,
        name,
        &admits_any,
        receiver::Defines::Types,
    ) {
        receiver::Binding::ByName => None,
        receiver::Binding::Decline => Some(rule_of(hint, None, false)),
        receiver::Binding::Path {
            hint: path_hint,
            path,
            fallback,
        } => Some(PathRule {
            fallback,
            ..rule_of(&path_hint, Some(path), via == CONSTRUCTED_RETURN_TYPE)
        }),
    }
}

fn ts_field_chain_gate(ctx: &ResolveContext, site: &CallSite, file_id: &str) -> Option<Gated> {
    if ctx.provider.language() == "typescript"
        && site.receiver_hint_via == crate::graph_store::RECEIVER_HINT_VIA_TS_FIELD_CHAIN
    {
        let mut segments = site.callee.split('.');
        let (Some(base), Some(field), Some(method), None) = (
            segments.next(),
            segments.next(),
            segments.next(),
            segments.next(),
        ) else {
            return Some((PolicyResolution::NotFound, None));
        };
        if ![base, field, method]
            .into_iter()
            .all(receiver::is_plain_ident)
        {
            return Some((PolicyResolution::NotFound, None));
        }
        return Some((
            receiver::resolve_local_receiver_in_file(ctx.idx, site.receiver_hint, method, file_id),
            None,
        ));
    }
    None
}
