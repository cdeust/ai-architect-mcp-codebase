// Treat a Java qualifier as evidence only with one same-package owner and a
// proven local static declaration. Never select by unqualified method name.
use super::reason::Gated;
use super::*;
use crate::graph_store::RECEIVER_HINT_VIA_JAVA_STATIC;

#[derive(Default)]
pub(super) struct JavaStatics {
    owners: HashMap<String, Vec<String>>,
    methods: HashMap<String, HashMap<String, Vec<Method>>>,
}

struct Method {
    qn: String,
    eligible: bool,
}

impl JavaStatics {
    pub(super) fn load(store: &GraphStore) -> Result<Self, String> {
        let mut facts = Self::default();
        if !store.has_complete_java_facts()? {
            return Ok(facts);
        }
        for label in ["Struct", "Trait", "Enum"] {
            let query = format!(
                "MATCH (n:{label}) WHERE n.language = 'java' AND n.java_owner <> '' \
                 RETURN n.java_owner, n.qualified_name"
            );
            for row in store.execute_query(&query)?.rows {
                let [key, owner] = row.as_slice() else {
                    return Ok(Self::default());
                };
                if key == "?" {
                    return Ok(Self::default());
                }
                facts
                    .owners
                    .entry(key.clone())
                    .or_default()
                    .push(owner.clone());
            }
        }
        if facts.owners.is_empty() {
            return Ok(facts);
        }
        let query = "MATCH (n:Method) WHERE n.language = 'java' AND n.receiver_type <> '' \
                     RETURN n.receiver_type, n.name, n.qualified_name, n.java_static, n.visibility";
        for row in store.execute_query(query)?.rows {
            let [owner, name, qn, proof, visibility] = row.as_slice() else {
                continue;
            };
            facts
                .methods
                .entry(owner.clone())
                .or_default()
                .entry(name.clone())
                .or_default()
                .push(Method {
                    qn: qn.clone(),
                    eligible: proof == "zero-arg"
                        && matches!(visibility.as_str(), "public" | "package"),
                });
        }
        Ok(facts)
    }

    pub(super) fn resolve(
        &self,
        ctx: &ResolveContext<'_>,
        site: &CallSite<'_>,
        caller_file: &str,
    ) -> Option<Gated> {
        if ctx.provider.language() != "java"
            || site.receiver_hint_via != RECEIVER_HINT_VIA_JAVA_STATIC
        {
            return None;
        }
        let target = self
            .target(site.receiver_hint, site.callee, caller_file)
            .and_then(|qn| ctx.idx.by_qn.get(qn))
            .filter(|target| target.label == "Method" && site.caller_label == "Method");
        Some((
            target.map_or(PolicyResolution::NotFound, |t| {
                receiver::receiver_bound(t.clone())
            }),
            None,
        ))
    }

    fn target(&self, key: &str, name: &str, caller_file: &str) -> Option<&str> {
        let [owner] = self.owners.get(key)?.as_slice() else {
            return None;
        };
        let owner_file = extract_file_prefix_or_self(owner);
        if !same_source_directory(caller_file, &owner_file) {
            return None;
        }
        // Count before filtering for static: an overload or a bodyless
        // declaration is not evidence that the remaining candidate wins.
        let [method] = self.methods.get(owner)?.get(name)?.as_slice() else {
            return None;
        };
        method.eligible.then_some(method.qn.as_str())
    }
}

// A same-named package in another module or source set is not interchangeable.
fn same_source_directory(caller: &str, owner: &str) -> bool {
    fn directory(file: &str) -> String {
        file.rsplit_once(['/', '\\'])
            .map_or("", |(dir, _)| dir)
            .replace('\\', "/")
    }
    directory(caller) == directory(owner)
}
