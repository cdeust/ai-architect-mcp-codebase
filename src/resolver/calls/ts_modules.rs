//! Evaluated-module proof for the narrow TypeScript imported receiver (#623).
//!
//! A module is proven only after every resolved sibling it evaluates is proven.
//! Missing facts, ambiguous paths and cycles have no proof. Read facts once and
//! discharge each dependency once in the reverse graph, never per call site.

use super::SymbolIndex;
use crate::graph_store::GraphStore;
use std::collections::{HashMap, HashSet};

type Siblings = HashMap<String, String>;

#[derive(Default)]
pub(super) struct TsModules {
    proved: HashMap<String, Siblings>,
}

impl TsModules {
    pub(super) fn load(
        store: &GraphStore,
        idx: &SymbolIndex,
        unavailable: &HashSet<String>,
    ) -> Result<Self, String> {
        let facts: HashMap<String, Vec<String>> = store
            .execute_query(
                "MATCH (f:File) WHERE f.ts_module_imports <> '' RETURN f.path, f.ts_module_imports",
            )?
            .rows
            .into_iter()
            .filter_map(|row| {
                let [path, imports]: [String; 2] = row.try_into().ok()?;
                Some((path, serde_json::from_str(&imports).ok()?))
            })
            .collect();
        let mut config_by_dir = HashMap::new();
        let proved = close(facts, |file, stem| {
            exact_sibling(idx, unavailable, &mut config_by_dir, file, stem)
        });
        Ok(Self { proved })
    }

    pub(super) fn sibling(&self, caller: &str, stem: &str) -> Option<&str> {
        self.proved.get(caller)?.get(stem).map(String::as_str)
    }
}

fn close(
    facts: HashMap<String, Vec<String>>,
    mut resolve: impl FnMut(&str, &str) -> Option<String>,
) -> HashMap<String, Siblings> {
    let mut pending = HashMap::<String, (usize, Siblings)>::new();
    let mut reverse = HashMap::<String, Vec<String>>::new();
    let mut ready = Vec::new();
    for (file, stems) in facts {
        let siblings = stems
            .into_iter()
            .map(|stem| Some((stem.clone(), resolve(&file, &stem)?)))
            .collect::<Option<Siblings>>();
        let Some(siblings) = siblings else {
            continue;
        };
        // One obligation per distinct dependency, even if a future resolver
        // recognizes two equivalent spellings for a module.
        let dependencies: HashSet<_> = siblings.values().collect();
        for dependency in &dependencies {
            reverse
                .entry((*dependency).clone())
                .or_default()
                .push(file.clone());
        }
        let count = dependencies.len();
        if count == 0 {
            ready.push(file.clone());
        }
        pending.insert(file, (count, siblings));
    }
    let mut proved = HashMap::new();
    while let Some(file) = ready.pop() {
        let Some((_, siblings)) = pending.remove(&file) else {
            continue;
        };
        for importer in reverse.remove(&file).into_iter().flatten() {
            if let Some((left, _)) = pending.get_mut(&importer) {
                *left -= 1;
                if *left == 0 {
                    ready.push(importer);
                }
            }
        }
        proved.insert(file, siblings);
    }
    proved
}

fn exact_sibling(
    idx: &SymbolIndex,
    unavailable: &HashSet<String>,
    config_by_dir: &mut HashMap<String, bool>,
    importer: &str,
    stem: &str,
) -> Option<String> {
    let dir = importer.rsplit_once('/').map_or("", |(dir, _)| dir);
    let prefix = join(dir, stem);
    let file = format!("{prefix}.ts");
    (idx.by_qn
        .get(&file)
        .is_some_and(|node| node.label == "File")
        && !unavailable.contains(&file)
        && !competing_path(idx, unavailable, &prefix)
        && no_custom_resolution(config_by_dir, dir, |config| {
            idx.by_qn.contains_key(config) || unavailable.contains(config)
        }))
    .then_some(file)
}

fn competing_path(idx: &SymbolIndex, unavailable: &HashSet<String>, prefix: &str) -> bool {
    // Includes a pruned directory which could hide an index or package.json.
    unavailable.contains(prefix)
        || [
            ".d.ts",
            ".d.mts",
            ".d.cts",
            ".tsx",
            ".mts",
            ".cts",
            ".js",
            ".jsx",
            ".mjs",
            ".cjs",
            ".json",
            ".node",
            "/index.ts",
            "/index.tsx",
            "/index.d.ts",
            "/index.js",
            "/index.json",
            "/index.node",
            "/package.json",
        ]
        .iter()
        .any(|suffix| {
            let alternative = format!("{prefix}{suffix}");
            idx.by_qn.contains_key(&alternative) || unavailable.contains(&alternative)
        })
}

/// Each directory's config and inherited answer are computed at most once
/// per pass, including negative answers and shared ancestors.
fn no_custom_resolution(
    cache: &mut HashMap<String, bool>,
    mut dir: &str,
    mut has_config: impl FnMut(&str) -> bool,
) -> bool {
    let mut uncached = Vec::new();
    let allowed = loop {
        if let Some(&known) = cache.get(dir) {
            break known;
        }
        uncached.push(dir);
        if has_config(&join(dir, "tsconfig.json")) {
            break false;
        }
        if dir.is_empty() {
            break true;
        }
        dir = dir.rsplit_once('/').map_or("", |(parent, _)| parent);
    };
    cache.extend(
        uncached
            .into_iter()
            .map(|directory| (directory.to_owned(), allowed)),
    );
    allowed
}

pub(super) fn indexed_sibling(idx: &SymbolIndex, importer: &str, stem: &str) -> bool {
    let dir = importer.rsplit_once('/').map_or("", |(dir, _)| dir);
    let path = format!("{}.ts", join(dir, stem));
    idx.by_qn
        .get(&path)
        .is_some_and(|node| node.label == "File")
}

fn join(dir: &str, basename: &str) -> String {
    if dir.is_empty() {
        basename.to_owned()
    } else {
        format!("{dir}/{basename}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn tsconfig_walk_queries_each_directory_once_across_imports() {
        let mut cache = HashMap::new();
        let mut lookups = Vec::new();
        for (dir, allowed) in [
            ("app/lib/a", true),
            ("app/lib/b", true),
            ("app/service", false),
            ("app/service/domain", false),
            ("app/lib/a/one", true),
            ("app/lib/a/one", true),
            ("app/service/domain", false),
        ] {
            assert_eq!(
                no_custom_resolution(&mut cache, dir, |path| {
                    lookups.push(path.to_owned());
                    path == "app/service/tsconfig.json"
                }),
                allowed,
                "{dir}"
            );
        }
        let unique: HashSet<_> = lookups.iter().collect();
        assert_eq!(lookups.len(), 8);
        assert_eq!(unique.len(), 8, "one lookup per reached directory");
    }

    #[test]
    fn only_a_closed_acyclic_inert_module_slice_is_proved() {
        let facts = [
            ("caller.ts", vec!["good", "other"]),
            ("good.ts", vec!["other"]),
            ("other.ts", vec![]),
            ("unknown.ts", vec!["opaque"]),
            ("cycle_a.ts", vec!["cycle_b"]),
            ("cycle_b.ts", vec!["cycle_a"]),
            ("cycle_importer.ts", vec!["cycle_a"]),
            ("has_unresolved_import.ts", vec!["bad_resolution"]),
        ]
        .map(|(file, deps)| {
            (
                file.to_owned(),
                deps.into_iter().map(str::to_owned).collect(),
            )
        });
        let lookups = Cell::new(0);
        let proved = close(facts.into(), |_, stem| {
            lookups.set(lookups.get() + 1);
            (stem != "bad_resolution").then(|| format!("{stem}.ts"))
        });
        assert_eq!(lookups.get(), 8, "one lookup per declared dependency");
        assert_eq!(proved.len(), 3);
        assert_eq!(proved["caller.ts"]["good"], "good.ts");
        assert_eq!(proved["caller.ts"]["other"], "other.ts");
    }
}
