//! An exact sibling module and AST-proven named export; no suffix fallback.

use super::reason::Gated;
use super::*;
use crate::graph_store::RECEIVER_HINT_VIA_TS_DIRECT_IMPORT;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct TsMethods {
    targets: HashSet<String>,
    unavailable_paths: HashSet<String>,
}

impl TsMethods {
    pub(super) fn load(store: &GraphStore) -> Result<Self, String> {
        let Some(unavailable_paths) = store.ts_import_unavailable_paths() else {
            return Ok(Self::default());
        };
        let query = "MATCH (m:Method) WHERE m.language = 'typescript' AND m.ts_import_target = 'direct' RETURN m.qualified_name";
        let targets = store
            .execute_query(query)?
            .rows
            .into_iter()
            .filter_map(|row| {
                let [qn]: [String; 1] = row.try_into().ok()?;
                Some(qn)
            })
            .collect();
        Ok(Self {
            targets,
            unavailable_paths,
        })
    }

    pub(super) fn resolve(
        &self,
        ctx: &ResolveContext<'_>,
        site: &CallSite<'_>,
        caller_file: &str,
    ) -> Option<Gated> {
        if ctx.provider.language() != "typescript"
            || site.receiver_hint_via != RECEIVER_HINT_VIA_TS_DIRECT_IMPORT
        {
            return None;
        }
        Some((
            self.target(ctx, site, caller_file)
                .map_or(PolicyResolution::NotFound, |t| {
                    receiver::receiver_bound(t.clone())
                }),
            None,
        ))
    }

    fn target<'a>(
        &self,
        ctx: &'a ResolveContext<'_>,
        site: &CallSite<'_>,
        caller: &str,
    ) -> Option<&'a SymbolEntry> {
        let (stem, class) = site.receiver_hint.split_once("::")?;
        let dir = caller.rsplit_once('/').map_or("", |(dir, _)| dir);
        let prefix = if dir.is_empty() {
            stem.to_owned()
        } else {
            format!("{dir}/{stem}")
        };
        let file = format!("{prefix}.ts");
        if ctx
            .idx
            .by_qn
            .get(&file)
            .is_none_or(|node| node.label != "File")
            // A pruned directory can hide a package.json or index alternative.
            || self.unavailable_paths.contains(&prefix)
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
                ctx.idx.by_qn.contains_key(&alternative) || self.unavailable_paths.contains(&alternative)
            })
        {
            return None;
        }
        // Do not guess moduleSuffixes or a custom resolution mode.
        let mut ancestor = Some(dir);
        while let Some(folder) = ancestor {
            let config = if folder.is_empty() {
                "tsconfig.json".to_owned()
            } else {
                format!("{folder}/tsconfig.json")
            };
            if ctx.idx.by_qn.contains_key(&config) || self.unavailable_paths.contains(&config) {
                return None;
            }
            ancestor = if folder.is_empty() {
                None
            } else {
                Some(folder.rsplit_once('/').map_or("", |(p, _)| p))
            };
        }
        let receiver::ReceiverForm::Local { m, .. } =
            receiver::classify(site.callee, &receiver::ReceiverSpelling::of(ctx.provider))
        else {
            return None;
        };
        let qn = format!("{file}::{class}::{m}");
        self.targets.contains(&qn).then_some(())?;
        ctx.idx
            .by_qn
            .get(&qn)
            .filter(|target| target.label == "Method")
    }
}
