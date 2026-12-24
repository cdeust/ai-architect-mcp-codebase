//! The membership traversals of [`super::membership`] for many symbols at once.
//!
//! One symbol at a time, an answer over n symbols costs 2n queries, each a scan of the label. Here the engine
//! reads each membership table once, whatever n is. The rules are those of `community_of` and `process_names`:
//! an empty id or name identifies nothing (I1), the lowest community id decides (I3), and a table that an older
//! graph never created is a miss.

use super::{CommunityRow, GraphStore};
use lbug::{LogicalType, Value};
use std::collections::HashMap;

/// A list of strings, bound beside the query and never written into it.
pub(crate) fn strings(values: &[String]) -> Value {
    Value::List(
        LogicalType::String,
        values.iter().map(|s| Value::String(s.clone())).collect(),
    )
}

/// The community and the processes of each symbol of one label, by node id.
#[derive(Default)]
pub(crate) struct Memberships {
    communities: HashMap<String, Vec<CommunityRow>>,
    processes: HashMap<String, Vec<String>>,
}

impl Memberships {
    /// `ids` restricts the answer; `None` reads the whole label.
    pub(crate) fn load(
        store: &GraphStore,
        label: &str,
        ids: Option<&[String]>,
    ) -> Result<Self, String> {
        Self::load_by("n.id", store, label, ids)
    }

    /// The memberships of the symbols of these qualified names, by qualified name.
    pub(crate) fn of_qualified_names(
        store: &GraphStore,
        label: &str,
        names: &[String],
    ) -> Result<Self, String> {
        Self::load_by("n.qualified_name", store, label, Some(names))
    }

    fn load_by(
        key: &str,
        store: &GraphStore,
        label: &str,
        keys: Option<&[String]>,
    ) -> Result<Self, String> {
        if keys.is_some_and(<[String]>::is_empty) {
            return Ok(Self::default());
        }
        let only = keys.map_or(String::new(), |_| format!("AND {key} IN $keys"));
        let mut out = Self::default();
        let query = format!(
            "MATCH (n:{label})-[:MemberOf_{label}_Community]->(c:Community) \
             WHERE c.id <> '' {only} RETURN {key}, c.id, c.name, c.member_count ORDER BY c.id"
        );
        for row in rows(store, &query, keys)? {
            let [id, community, name, members] = row.as_slice() else {
                continue;
            };
            let row = CommunityRow {
                id: community.clone(),
                name: name.clone(),
                member_count: members.parse().unwrap_or(0),
            };
            out.communities.entry(id.clone()).or_default().push(row);
        }
        if matches!(label, "Function" | "Method") {
            let query = format!(
                "MATCH (n:{label})-[:ParticipatesIn_{label}_Process]->(p:Process) \
                 WHERE p.name <> '' {only} RETURN {key}, p.name ORDER BY p.name"
            );
            for row in rows(store, &query, keys)? {
                if let [id, process] = row.as_slice() {
                    let names = out.processes.entry(id.clone()).or_default();
                    names.push(process.clone());
                }
            }
        }
        Ok(out)
    }

    pub(crate) fn community(&self, id: &str) -> Option<String> {
        self.communities(id).next()
    }

    /// Every community of the node, the deciding one first.
    pub(crate) fn communities(&self, id: &str) -> impl Iterator<Item = String> + '_ {
        let held = self.communities.get(id).into_iter().flatten();
        held.map(|c| c.id.clone())
    }

    pub(crate) fn processes(&self, id: &str) -> Vec<String> {
        self.processes.get(id).cloned().unwrap_or_default()
    }
}

fn rows(
    store: &GraphStore,
    query: &str,
    keys: Option<&[String]>,
) -> Result<Vec<Vec<String>>, String> {
    let params = keys.map(|keys| ("keys", strings(keys)));
    store.held_rows(query, params.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::super::{community_of, process_names, SymbolMatch};
    use super::*;

    /// The batch and the single traversal answer the same for every symbol, on a graph with an empty
    /// community id, two communities for one symbol, and a symbol without any.
    #[test]
    fn a_batch_answers_what_the_single_traversals_answer() {
        let dir = tempfile::tempdir().unwrap();
        let store = GraphStore::open_or_create(&dir.path().join("db")).unwrap();
        store.create_schema().unwrap();
        for f in ["a", "b", "c", "d"] {
            store
                .execute_query(&format!(
                    "CREATE (:Function {{id: '{f}', name: '{f}', qualified_name: '{f}'}})"
                ))
                .unwrap();
        }
        for c in ["", "c1", "c2"] {
            store
                .execute_query(&format!(
                    "CREATE (:Community {{id: '{c}', name: '{c}', member_count: 2}})"
                ))
                .unwrap();
        }
        store
            .execute_query("CREATE (:Process {id: 'p', name: 'p'})")
            .unwrap();
        for (f, c) in [("a", ""), ("a", "c2"), ("a", "c1"), ("b", ""), ("c", "c2")] {
            store
                .insert_edge("MemberOf_Function_Community", f, c, &[])
                .unwrap();
        }
        store
            .insert_edge("ParticipatesIn_Function_Process", "a", "p", &[])
            .unwrap();
        let ids: Vec<String> = ["a", "b", "c", "d", "absent"].map(String::from).into();
        for loaded in [Some(ids.as_slice()), None] {
            let batch = Memberships::load(&store, "Function", loaded).unwrap();
            for id in &ids {
                let single =
                    community_of(&store, "Function", SymbolMatch::IdOrQualifiedName(id)).unwrap();
                assert_eq!(batch.community(id), single.map(|c| c.id), "{id}");
                let single = process_names(&store, "Function", SymbolMatch::IdOrQualifiedName(id));
                assert_eq!(Ok(batch.processes(id)), single, "{id}");
            }
        }
    }
}
