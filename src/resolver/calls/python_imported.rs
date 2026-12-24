//! Indexed-source proof for a named Python constructor import. No suffix or
//! method-name fallback once the call has direct import evidence.

use super::reason::Gated;
use super::*;
use crate::graph_store::RECEIVER_HINT_VIA_PY_DIRECT_IMPORT;
use crate::indexer::python_import_coverage::binary_module_stem;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct PythonMethods {
    targets: HashSet<String>,
    unavailable_paths: HashSet<String>,
    inert_initializers: HashSet<String>,
}

impl PythonMethods {
    pub(super) fn load(store: &GraphStore, idx: &SymbolIndex) -> Result<Self, String> {
        let Some(mut unavailable_paths) = store.python_import_unavailable_paths()? else {
            return Ok(Self::default());
        };
        let query = "MATCH (m:Method) WHERE m.language = 'python' AND m.python_import_target = 'direct-v2' RETURN m.qualified_name";
        let targets = store
            .execute_query(query)?
            .rows
            .into_iter()
            .filter_map(|row| {
                let [qn]: [String; 1] = row.try_into().ok()?;
                Some(qn)
            })
            .collect();
        unavailable_paths.extend(
            idx.by_qn
                .values()
                .filter(|node| node.label == "File")
                .filter_map(|node| binary_module_stem(&node.qualified_name))
                .map(str::to_owned),
        );
        Ok(Self {
            targets,
            unavailable_paths,
            inert_initializers: store.inert_python_initializers()?,
        })
    }

    pub(super) fn resolve(
        &self,
        ctx: &ResolveContext<'_>,
        site: &CallSite<'_>,
        caller_file: &str,
    ) -> Option<Gated> {
        if ctx.provider.language() != "python"
            || site.receiver_hint_via != RECEIVER_HINT_VIA_PY_DIRECT_IMPORT
        {
            return None;
        }
        let target = self.target(ctx, site, caller_file);
        Some((
            target.map_or(PolicyResolution::NotFound, |t| {
                receiver::receiver_bound(t.clone())
            }),
            None,
        ))
    }

    fn target<'a>(
        &self,
        ctx: &'a ResolveContext<'_>,
        site: &CallSite<'_>,
        caller_file: &str,
    ) -> Option<&'a SymbolEntry> {
        let (module, class) = site.receiver_hint.strip_prefix("v3::")?.split_once("::")?;
        // A flat corpus cannot say which module an absolute import names:
        // built-in, frozen and earlier path entries can beat its .py file.
        // An explicit relative name qualifies the lookup within the caller's
        // indexed regular package, without assuming the runtime's sys.path.
        let sibling = module.strip_prefix('.')?;
        let parent = caller_file.rsplit_once('/').map_or("", |(dir, _)| dir);
        if !self.inert_package_chain(ctx.idx, parent) {
            return None;
        }
        let stem = if parent.is_empty() {
            sibling.to_owned()
        } else {
            format!("{parent}/{sibling}")
        };
        let file = format!("{stem}.py");
        let package = format!("{stem}/__init__.py");
        if ctx
            .idx
            .by_qn
            .get(&file)
            .is_none_or(|node| node.label != "File")
            || ctx.idx.by_qn.contains_key(&package)
            // A directory the walk could not inspect at this exact path
            // may hide __init__.py. An unrelated outage cannot.
            || self.unavailable_paths.contains(&stem)
            || self.unavailable_paths.contains(&package)
        {
            return None;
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

    /// Require every indexed package component on the way to the caller.
    /// The index root can itself be a package; if it is only a workspace
    /// directory, it does not contribute package initialization.
    fn inert_package_chain(&self, idx: &SymbolIndex, parent: &str) -> bool {
        let mut dir = parent;
        while !dir.is_empty() {
            if self.unavailable_paths.contains(dir)
                || !self
                    .inert_initializers
                    .contains(&format!("{dir}/__init__.py"))
            {
                return false;
            }
            dir = dir.rsplit_once('/').map_or("", |(ancestor, _)| ancestor);
        }
        if self.unavailable_paths.contains("__init__")
            || self.unavailable_paths.contains("__init__.py")
        {
            return false;
        }
        self.inert_initializers.contains("__init__.py")
            || (!parent.is_empty() && !idx.by_qn.contains_key("__init__.py"))
    }
}
