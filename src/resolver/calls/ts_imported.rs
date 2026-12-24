//! An exact sibling module and AST-proven named export; no suffix fallback.

use super::reason::{Decline, Gated};
use super::ts_modules::{indexed_sibling, TsModules};
use super::*;
use crate::graph_store::RECEIVER_HINT_VIA_TS_DIRECT_IMPORT;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct TsMethods {
    targets: HashSet<String>,
    modules: TsModules,
}

impl TsMethods {
    pub(super) fn load(store: &GraphStore, idx: &SymbolIndex) -> Result<Self, String> {
        let Some(unavailable_paths) = store.ts_import_unavailable_paths()? else {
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
            modules: TsModules::load(store, idx, &unavailable_paths)?,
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
        let Some((stem, class)) = site.receiver_hint.split_once("::") else {
            return Some((PolicyResolution::NotFound, None));
        };
        let Some(file) = self.modules.sibling(caller_file, stem) else {
            let decline = indexed_sibling(ctx.idx, caller_file, stem)
                .then_some(Decline::Scope("ts_module_evaluation_unproved"));
            return Some((PolicyResolution::NotFound, decline));
        };
        Some((
            self.target(ctx, site, file, class)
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
        file: &str,
        class: &str,
    ) -> Option<&'a SymbolEntry> {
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
