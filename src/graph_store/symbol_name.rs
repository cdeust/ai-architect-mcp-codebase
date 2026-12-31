// graph_store::symbol_name: the bare name a symbol id or a callee carries.

/// The trailing identifier of a possibly-qualified name: the segment after the
/// last `::`, then after the last `.`. So `mod.rs::Type::method` → `method`,
/// `self.bar` → `bar`, `foo` → `foo`. Mirrors how `resolver::resolve_calls`
/// treats callee names (`callee.contains("::")`).
pub fn last_segment(s: &str) -> &str {
    let after_colon = s.rsplit("::").next().unwrap_or(s);
    after_colon.rsplit('.').next().unwrap_or(after_colon)
}

/// The last segment of a symbol id or a callee name (`model.go::Count`,
/// `pkg.Count`, `a::b::Count`), without a `#n` disambiguator: what a call site
/// that names a type and the type's node have in common (Codex review of #523).
pub(crate) fn symbol_name(id: &str) -> &str {
    let tail = last_segment(id);
    tail.split('#').next().unwrap_or(tail)
}

#[cfg(test)]
mod tests {
    use super::symbol_name;

    #[test]
    fn an_id_and_a_callee_that_name_one_type_give_one_name() {
        assert_eq!(symbol_name("model.go::Count"), "Count");
        assert_eq!(symbol_name("pkg.Count"), "Count");
        assert_eq!(symbol_name("a.rs::m::Count#2"), "Count");
        assert_eq!(symbol_name("Count"), "Count");
    }
}
