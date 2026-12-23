// clustering::impact_sites — the open call sites `get_impact` names (issue
// #445): an agent reading an incomplete `callers` list gets the file and line
// of every unresolved site that names the target, not only their count.

use std::collections::HashMap;

use crate::graph_store::callsite_reasons::reason_or_not_recorded;
use crate::graph_store::{cypher_str, strings, GraphStore, NODE_CALL_SITE};
use crate::language_provider::extract_file_prefix_or_self;

/// One open call site that names the target: where it is and how it is spelled
/// (issue #445). `file` is the prefix of the site's id, `line` is 1-based.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnresolvedSite {
    pub id: String,
    pub file: String,
    pub line: i64,
    pub callee_name: String,
    /// The recorded reason, or `not_recorded`.
    pub reason: String,
}

impl UnresolvedSite {
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": self.id,
            "file": self.file,
            "line": self.line,
            "callee_name": self.callee_name,
            "reason": self.reason,
        })
    }
}

/// The open sites that spell their callee in one way, so that whether they can be the target is decided once.
#[derive(Default)]
pub(super) struct SiteGroup {
    pub(super) reason: String,
    pub(super) callee_name: String,
    pub(super) language: String,
    pub(super) receiver_hint: String,
    /// `(id, line)` of each site.
    pub(super) sites: Vec<(String, i64)>,
}

/// The unresolved `CallSite` nodes that name the targets of one read, by bare name.
#[derive(Default)]
pub(super) struct OpenSites(HashMap<String, Vec<SiteGroup>>);

impl OpenSites {
    /// The sites whose callee is one of `bares` under the three call shapes the parsers emit (see
    /// [`names_a_callee`]). Read-only: a column that the graph predates is read as empty, never added, because
    /// `get_impact` runs on the shared read handle (issue #284).
    pub(super) fn load(store: &GraphStore, bares: Vec<String>) -> Self {
        if bares.is_empty() {
            return Self::default();
        }
        let column = |name: &str| {
            let has = store.node_column_exists(NODE_CALL_SITE, name);
            has.unwrap_or(false).then(|| format!("cs.{name}"))
        };
        let or_empty = |name: &str| column(name).unwrap_or_else(|| "''".to_string());
        let query = format!(
            "MATCH (cs:{NODE_CALL_SITE}) WHERE cs.is_resolved = false AND {CALLEE_BARE_NAME} IN $bares \
             RETURN {}, cs.callee_name, {}, {}, cs.id, cs.line",
            or_empty("unresolved_reason"),
            or_empty("language"),
            or_empty("receiver_hint"),
        );
        let found = store.query_prepared_params(&query, vec![("bares", strings(&bares))]);
        Self::grouped(found.map(|found| found.rows).unwrap_or_default())
    }

    fn grouped(rows: Vec<Vec<String>>) -> Self {
        let mut groups: HashMap<[String; 4], Vec<(String, i64)>> = HashMap::new();
        for row in rows {
            let Ok([reason, callee, language, hint, id, line]) = <[String; 6]>::try_from(row)
            else {
                continue;
            };
            let sites = groups.entry([reason, callee, language, hint]).or_default();
            sites.push((id, line.parse().unwrap_or(0)));
        }
        let mut by_name: HashMap<String, Vec<SiteGroup>> = HashMap::new();
        for ([reason, callee_name, language, receiver_hint], sites) in groups {
            let bare = crate::bridge::last_segment(&callee_name).to_string();
            by_name.entry(bare).or_default().push(SiteGroup {
                reason,
                callee_name,
                language,
                receiver_hint,
                sites,
            });
        }
        Self(by_name)
    }

    pub(super) fn naming(&self, bare: &str) -> &[SiteGroup] {
        self.0.get(bare).map_or(&[], Vec::as_slice)
    }
}

/// The last segment of a callee's spelling, in the engine: what follows the last `.` or `::`, as
/// `bridge::last_segment` reads it. A bare call (`response_of`), a receiver call (`s.response_of`) and a call
/// qualified by a type or path (`Type::response_of`) all end in it.
const CALLEE_BARE_NAME: &str = "regexp_replace(cs.callee_name, '(?s)^.*([.]|::)', '')";

/// The Cypher filter, on `cs`, of the unresolved sites that name `bare`: the rule of [`OpenSites::load`] for the
/// query `get_impact`'s `next_steps` hands out, so both select the same sites.
pub(super) fn names_a_callee(bare: &str) -> String {
    let bare = cypher_str(bare);
    format!("cs.is_resolved = false AND {CALLEE_BARE_NAME} = {bare}")
}

/// The sites of `groups` by file, line and id: one order on every call, so `get_impact` can page them.
pub(super) fn listed_sites(groups: &[&SiteGroup]) -> Vec<UnresolvedSite> {
    let of_group = |group: &SiteGroup| {
        let sites = group.sites.iter().map(|(id, line)| UnresolvedSite {
            file: extract_file_prefix_or_self(id),
            line: *line,
            callee_name: group.callee_name.clone(),
            reason: reason_or_not_recorded(&group.reason),
            id: id.clone(),
        });
        sites.collect::<Vec<_>>()
    };
    let mut sites: Vec<UnresolvedSite> = groups.iter().flat_map(|group| of_group(group)).collect();
    sites.sort_by(|a, b| (&a.file, a.line, &a.id).cmp(&(&b.file, b.line, &b.id)));
    sites
}
