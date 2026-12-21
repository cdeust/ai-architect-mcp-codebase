// indexer::file_scope: the gate and the logical module path a Rust file gets
// from the `mod` declarations that lead to it (issue #366, part B).
//
// `#[cfg(unix)] #[path = "unix.rs"] mod imp;` and `#[cfg(windows)] #[path =
// "windows.rs"] mod imp;` put two files in the place of ONE module, `imp`: an
// item of one is the twin of the item of the same name in the other, though
// their ids share nothing but the name. The walk gives every file the module
// path its declarations spell (the crate root's path, then each `mod` name) and
// the conjunction of their `cfg` attributes, so the resolver can tell such twins
// apart from two unrelated items that happen to share a name.
//
// A file a `#[path]` places (directly, or under a module so placed) records its
// module path even with no gate: its location no longer spells it, and a call
// written with a path reads it there (issue #398).
//
// A file reached in more than one way keeps no module path and no gate: its
// items are not read as twins, and a call to them stays an ordinary ambiguity
// with no edge. The
// file's verdict under the default build is `inactive` when every path to it is
// compiled out (`FileFeatures::CompiledOut`), `active` when one path holds under
// the package's default features, `unknown` otherwise (a bare `unix`, a gate
// that did not parse). The declarations are read under the same default profile
// as the item gates (issue #420): `#[cfg(kani)] mod proofs;` is compiled out of a
// default build, so its file is `inactive` and so is every item in it. The gate is never folded into an item's own gate: an
// `unknown` file gate says nothing about the twins inside the file.
// source: The Rust Reference, "Modules" and "Conditional compilation".

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use super::cargo_targets::TargetMap;
use super::feature_gated::{FileFeatures, ModuleTree};
use super::rust_mod_decls::ModDecl;
use crate::graph_store::{FileCfg, CFG_ACTIVE, CFG_INACTIVE, CFG_UNKNOWN};
use crate::parser::cfg_expr::{BuildProfile, CfgPredicate, Truth};

/// Gate text for a conjunction one member of which did not parse.
const UNPARSED_GATE: &str = "?";

/// One way a crate root reaches a file.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Reach {
    module_path: String,
    gate: String,
    truth: u8,
    /// A `#[path]` or `cfg_attr(.., path = ..)` on the way in.
    placed: bool,
}

/// The facts of every indexed file under a gate or compiled out, by
/// root-relative forward-slash id. Empty when the Cargo map is not known.
pub(crate) fn analyse(
    root: &Path,
    map: &TargetMap,
    indexed: &BTreeSet<PathBuf>,
    features: &BTreeMap<PathBuf, FileFeatures>,
) -> BTreeMap<String, FileCfg> {
    let TargetMap::Known { crate_roots, .. } = map else {
        return BTreeMap::new();
    };
    let tree = ModuleTree::new(root, indexed, crate_roots);
    let mut reaches: BTreeMap<PathBuf, BTreeSet<Reach>> = BTreeMap::new();
    for crate_root in crate_roots {
        if !indexed.contains(&crate_root.entry) {
            continue;
        }
        let enabled = &crate_root.default_features;
        let start = Way {
            file: crate_root.entry.clone(),
            module_path: id_of(&crate_root.entry),
            gates: Some(Vec::new()),
            placed: false,
        };
        let mut pending = vec![start];
        let mut seen: BTreeSet<(PathBuf, String)> = BTreeSet::new();
        while let Some(way) = pending.pop() {
            if !seen.insert((way.file.clone(), way.module_path.clone())) {
                continue;
            }
            let mut reached = reach(&way.module_path, way.gates.as_deref(), enabled);
            reached.placed = way.placed;
            reaches.entry(way.file.clone()).or_default().insert(reached);
            pending.extend(
                tree.children(&way.file)
                    .into_iter()
                    .map(|(decl, target)| way.child(&decl, target)),
            );
        }
    }
    let mut out = BTreeMap::new();
    for (file, set) in reaches {
        let compiled_out = matches!(features.get(&file), Some(FileFeatures::CompiledOut));
        let placed = set.len() == 1 && set.iter().all(|r| r.placed);
        let facts = scope(&set, compiled_out);
        if placed || !facts.gate.is_empty() || facts.active == CFG_INACTIVE {
            out.insert(id_of(&file), facts);
        }
    }
    out
}

/// One way in, while the walk descends.
struct Way {
    file: PathBuf,
    module_path: String,
    /// `None` once a gate on the way did not parse.
    gates: Option<Vec<CfgPredicate>>,
    placed: bool,
}

impl Way {
    /// The way into the file `target` that `decl` declares.
    fn child(&self, decl: &ModDecl, target: PathBuf) -> Way {
        let gates = match (&self.gates, &decl.cfg) {
            (Some(outer), Some(own)) => Some(outer.iter().chain(own).cloned().collect()),
            _ => None,
        };
        Way {
            file: target,
            module_path: format!("{}::{}", self.module_path, decl.name),
            gates,
            placed: self.placed || decl.path_attr.is_some() || !decl.alt_paths.is_empty(),
        }
    }
}

fn reach(module_path: &str, gates: Option<&[CfgPredicate]>, enabled: &BTreeSet<String>) -> Reach {
    let (gate, truth) = match gates {
        None => (UNPARSED_GATE.to_string(), Truth::Unknown),
        Some([]) => (String::new(), Truth::True),
        Some(all) => {
            let predicate = CfgPredicate::All(all.to_vec());
            let truth = predicate.eval_in(&BuildProfile::with_features(enabled.clone()));
            (predicate.canonical().compact(), truth)
        }
    };
    let truth = match truth {
        Truth::True => 2,
        Truth::Unknown => 1,
        Truth::False => 0,
    };
    Reach {
        module_path: module_path.to_string(),
        gate,
        truth,
        placed: false,
    }
}

/// The facts of a file from every way it is reached.
fn scope(reaches: &BTreeSet<Reach>, compiled_out: bool) -> FileCfg {
    let (module_path, gate) = match reaches.iter().collect::<Vec<_>>().as_slice() {
        [only] => (only.module_path.clone(), only.gate.clone()),
        _ => (String::new(), String::new()),
    };
    let best = reaches.iter().map(|r| r.truth).max().unwrap_or(1);
    let active = if compiled_out || best == 0 {
        CFG_INACTIVE
    } else if best == 2 {
        CFG_ACTIVE
    } else {
        CFG_UNKNOWN
    };
    FileCfg {
        module_path,
        gate,
        active: active.to_string(),
    }
}

fn id_of(path: &Path) -> String {
    super::path_identity::file_key(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn repo_compat_file_scope_keeps_unix_backslash_distinct_from_a_nested_key() {
        let literal = r"src\gate.rs";
        assert_eq!(id_of(Path::new(literal)), literal);
        assert_eq!(id_of(Path::new("src/gate.rs")), "src/gate.rs");
    }

    fn reached(module_path: &str, gate: &str, truth: u8) -> Reach {
        Reach {
            module_path: module_path.to_string(),
            gate: gate.to_string(),
            truth,
            placed: false,
        }
    }

    #[test]
    fn one_way_in_keeps_its_module_path_and_gate() {
        let set = BTreeSet::from([reached("src/lib.rs::imp", "unix", 1)]);
        let facts = scope(&set, false);
        assert_eq!(facts.module_path, "src/lib.rs::imp");
        assert_eq!(facts.gate, "unix");
        assert_eq!(facts.active, CFG_UNKNOWN);
    }

    #[test]
    fn two_ways_in_keep_neither_and_one_true_path_compiles_the_file() {
        let set = BTreeSet::from([
            reached("src/lib.rs::a", "unix", 1),
            reached("src/lib.rs::b", "", 2),
        ]);
        let facts = scope(&set, false);
        assert_eq!((facts.module_path.as_str(), facts.gate.as_str()), ("", ""));
        assert_eq!(facts.active, CFG_ACTIVE);
    }

    #[test]
    fn a_compiled_out_file_is_inactive_whatever_its_gate_says() {
        let set = BTreeSet::from([reached("src/lib.rs::imp", "feature=fast", 0)]);
        assert_eq!(scope(&set, true).active, CFG_INACTIVE);
    }

    #[test]
    fn the_gate_is_the_compact_conjunction_of_the_declarations() {
        let enabled = BTreeSet::new();
        let unix = CfgPredicate::Option {
            key: "unix".into(),
            value: None,
        };
        let fast = CfgPredicate::Feature("fast".into());
        let r = reach("m", Some(&[unix, fast]), &enabled);
        assert_eq!(
            r.truth, 0,
            "feature=fast is off, so the conjunction is false"
        );
        assert!(
            r.gate.contains("unix") && r.gate.contains("feature=fast"),
            "{}",
            r.gate
        );
        assert_eq!(reach("m", None, &enabled).gate, UNPARSED_GATE);
        assert_eq!(reach("m", Some(&[]), &enabled).gate, "");
    }
}
