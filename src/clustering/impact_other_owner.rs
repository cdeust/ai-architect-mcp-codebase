// clustering::impact_other_owner — which open call sites that share the target's
// bare name cannot be the target (issue #392).
//
// `get_impact` counts the unresolved `CallSite` nodes naming the target by its
// bare identifier. For a common name (`new`, `from`) that count took in
// `io::BufWriter::new` and `Vec::new` for `TaskSet::new`. A call of a method
// reaches it only through its owner, so a site whose spelling names ANOTHER owner
// cannot be the target; the count drops it and reports how many it dropped. A
// site whose owner is unknown stays: the count is a lower bound and never loses
// a site that could still be the target.
//
// Scope: a Rust target that is a method of a struct or enum the repository
// defines. Every other target keeps every site, because there the spelling does
// not decide the owner: a C++ or Java receiver of another type may inherit the
// method, and a C or C++ callee is recorded as its last segment only, so it
// carries no qualifier to compare.
//
// source: The Rust Reference, "Method-call expressions" (the receiver type, then
// the types it dereferences to, decide the method) and "Path expressions" (a
// `Type::item` path names an item of that type or a trait it implements).

use std::collections::HashSet;

use super::impact_facts::name_set;
use super::impact_sites::SiteGroup;
use crate::call_evidence::callee_names_type;
use crate::graph_store::callsite_reasons::REASON_EXTERNAL_CALLEE;
use crate::graph_store::{
    GraphStore, NODE_DIRECTORY, NODE_ENUM, NODE_FILE, NODE_METHOD, NODE_MODULE, NODE_STRUCT,
};
use crate::parser::generic_args::strip_generics;

/// The `language` of a Rust call site and method.
const RUST: &str = "rust";

/// Types of the standard library that hold no way to reach a type of the
/// repository by method call: the primitives and the collections, none of which
/// dereferences to a user type (`Vec<T>` to `[T]`, `String` to `str`). A smart
/// pointer (`Box`, `Rc`, `Arc`, `Cow`, guards) is absent on purpose: it
/// dereferences to the type it wraps, and a hint has its generics stripped.
/// source: doc.rust-lang.org/std, the `Deref` implementors; The Rust Reference,
/// "Primitive Types".
const CLOSED_STD_TYPES: [&str; 27] = [
    "bool",
    "char",
    "str",
    "u8",
    "u16",
    "u32",
    "u64",
    "u128",
    "usize",
    "i8",
    "i16",
    "i32",
    "i64",
    "i128",
    "isize",
    "f32",
    "f64",
    "String",
    "Vec",
    "VecDeque",
    "HashMap",
    "HashSet",
    "BTreeMap",
    "BTreeSet",
    "BinaryHeap",
    "Option",
    "Result",
];

/// The types of the repository, as the spelling of a call site names them.
pub(super) struct RepoTypes {
    /// The structs and enums, by name and by qualified name.
    names: HashSet<String>,
    qualified_names: HashSet<String>,
    /// The names that a path can give to a module: of a `mod`, a file or a folder.
    modules: HashSet<String>,
    /// The names a `type` alias or a `use .. as name` binds to another type; `None` when an older graph does not say,
    /// and then every name may be one (the site stays).
    aliases: Option<HashSet<String>>,
    /// The types some impl of a `Deref` trait is written for; `None` when an older graph does not say, and then
    /// every type may dereference (the site stays).
    deref_receivers: Option<HashSet<String>>,
}

impl RepoTypes {
    pub(super) fn load(store: &GraphStore) -> Result<Self, String> {
        let of_types = |column| -> Result<HashSet<String>, String> {
            let mut names = HashSet::new();
            for label in [NODE_STRUCT, NODE_ENUM] {
                names.extend(name_set(store, (label, column), "")?.into_iter().flatten());
            }
            Ok(names)
        };
        let alias = name_set(store, ("TypeAlias", "name"), "")?;
        let import = name_set(store, ("Import", "alias"), "")?;
        let has_traits = store.node_column_exists(NODE_METHOD, "trait_name")?;
        let deref = "WHERE n.trait_name CONTAINS 'Deref'";
        Ok(RepoTypes {
            names: of_types("name")?,
            qualified_names: of_types("qualified_name")?,
            modules: module_names(store)?,
            aliases: alias
                .zip(import)
                .map(|(a, b)| a.into_iter().chain(b).collect()),
            deref_receivers: match has_traits {
                true => name_set(store, (NODE_METHOD, "receiver_type"), deref)?,
                false => None,
            },
        })
    }

    /// True when `name` can only be a type: of the repository, or closed in the standard library. A type and a module can
    /// have one name in two modules, and then the path alone does not say which is meant.
    pub(super) fn is_a_type(&self, name: &str) -> bool {
        let is_open = self.is_aliased(name) || self.modules.contains(name);
        !is_open && (self.names.contains(name) || CLOSED_STD_TYPES.contains(&name))
    }

    fn is_aliased(&self, name: &str) -> bool {
        self.aliases.as_ref().is_none_or(|a| a.contains(name))
    }

    /// True when some impl of a `Deref` trait is written for a type called `name`.
    fn derefs(&self, name: &str) -> bool {
        let of_type = format!("::{name}");
        let receivers = self.deref_receivers.as_ref();
        receivers.is_none_or(|all| all.iter().any(|r| r.contains(&of_type)))
    }
}

/// The decision "could this site be the target?" for one target.
pub(super) struct OtherOwnerFilter<'a> {
    types: &'a RepoTypes,
    owner: String,
    trait_name: Option<String>,
}

impl<'a> OtherOwnerFilter<'a> {
    /// The filter for a Rust method written for `receiver_type`, or `None` when the spelling of a site cannot
    /// decide its owner: the type is not a struct or enum of the repository (a trait declaration, a blanket
    /// `impl<T> Tr for T`, an impl for `&Foo` or `Box<Foo>`, a primitive).
    pub(super) fn new(types: &'a RepoTypes, receiver_type: &str, trait_name: &str) -> Option<Self> {
        let owner_qn = strip_generics(receiver_type.trim());
        let owner = last_segment(owner_qn);
        if owner.is_empty() || !types.qualified_names.contains(owner_qn) {
            return None;
        }
        let trait_name = last_segment(strip_generics(trait_name.trim()));
        Some(Self {
            types,
            owner: owner.to_string(),
            trait_name: Some(trait_name.to_string()).filter(|t| !t.is_empty()),
        })
    }

    /// True when `site` provably names another owner than the target's.
    ///
    /// precondition: the site's bare callee name equals the target's.
    /// postcondition: `false` whenever the site could still reach the target: an
    /// unknown receiver, a qualifier that is `Self`, the owner, an alias or a
    /// trait of the target, a receiver that may dereference to the owner.
    pub(super) fn excludes(&self, site: &SiteGroup) -> bool {
        if site.language != RUST {
            return false;
        }
        if site.named.contains('.') {
            return self.receiver_is_another_type(&site.receiver_hint);
        }
        match callee_names_type(&site.named) {
            Some(qualifier) => self.path_is_another_owner(qualifier, &site.reason),
            None => false,
        }
    }

    /// `Q::name`: the qualifier `Q` names another owner. A type of the repository
    /// other than the owner cannot reach the target. A qualifier the resolver
    /// proved outside the repository (`external_callee`) cannot reach an inherent
    /// method either; for a method of a trait impl it is kept unless it is a
    /// closed std type, because `Default::default()` and `fmt::Display::fmt(..)`
    /// name the trait and do reach the impl.
    fn path_is_another_owner(&self, qualifier: &str, reason: &str) -> bool {
        if self.is_self_or_owner(qualifier) || self.types.is_aliased(qualifier) {
            return false;
        }
        if self.types.names.contains(qualifier) {
            return true;
        }
        if reason != REASON_EXTERNAL_CALLEE {
            return false;
        }
        match &self.trait_name {
            None => true,
            Some(_) => CLOSED_STD_TYPES.contains(&qualifier),
        }
    }

    /// `x.name` with `x` of the written type `hint`: another owner unless the
    /// hint is empty, unreadable, the owner, an alias, or a type that may
    /// dereference to the owner.
    fn receiver_is_another_type(&self, hint: &str) -> bool {
        let Some(name) = hint_type_name(hint) else {
            return false;
        };
        if self.is_self_or_owner(name) || self.types.is_aliased(name) {
            return false;
        }
        if self.types.names.contains(name) {
            return !self.types.derefs(name);
        }
        CLOSED_STD_TYPES.contains(&name)
    }

    fn is_self_or_owner(&self, name: &str) -> bool {
        matches!(name, "Self" | "self") || name == self.owner
    }
}

/// Every name that a path of Rust can give to a module of the repository. A crate spells `_` for the `-` of its folder.
fn module_names(store: &GraphStore) -> Result<HashSet<String>, String> {
    let mut names = HashSet::new();
    for label in [NODE_MODULE, NODE_FILE, NODE_DIRECTORY] {
        let found = name_set(store, (label, "name"), "")?.into_iter().flatten();
        names.extend(found.map(|name| name.trim_end_matches(".rs").replace('-', "_")));
    }
    Ok(names)
}

/// The type a receiver hint names, or `None` for a hint that is not a plain
/// (possibly qualified, borrowed, generic) type name: `&mut b::Set<T>` gives
/// `Set`; `dyn Tr`, `[u8; 4]`, `(A, B)` and `` give `None`.
fn hint_type_name(hint: &str) -> Option<&str> {
    let mut rest = hint.trim();
    loop {
        let trimmed = rest
            .strip_prefix('&')
            .or_else(|| rest.strip_prefix("mut "))
            .map(str::trim_start);
        match trimmed {
            Some(next) => rest = next,
            None => break,
        }
    }
    let plain = strip_generics(rest);
    let plain_path = !plain.is_empty()
        && plain
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ':');
    plain_path
        .then(|| last_segment(plain))
        .filter(|s| !s.is_empty())
}

fn last_segment(s: &str) -> &str {
    s.rsplit("::").next().unwrap_or(s)
}

#[cfg(test)]
#[path = "impact_other_owner_tests.rs"]
mod tests;
