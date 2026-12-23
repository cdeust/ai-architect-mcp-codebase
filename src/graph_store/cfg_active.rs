// graph_store::cfg_active: whether the default build compiles a twin item, and
// how the read tools see the twins of one item (issue #353, part B).
//
// A twin is a node whose id carries a `#cfg(<gate>)` suffix (see `cfg_twins`).
// The indexer decides, once per index pass, whether the package's default
// features compile it and writes `active`, `inactive` or `unknown` into the
// `cfg_active` column; the resolver reads it to pick the compiled twin of a call
// (`resolver::cfg_select`), and `get_impact`, `get_symbol` and `index_status`
// show it. `''` means "not decided": a node that is not a twin, and any graph
// written before the column existed. Every reader treats a missing column and
// `''` as `unknown`, never as `active`.
//
// The value belongs to the DEFAULT build profile only: the features `cargo
// metadata` reports, and the options no plain build sets (`kani`, `miri`, `doc`,
// `doctest` are false, issue #391). It says nothing about `test` or a target
// (`unix`, `target_os`); those stay `unknown` because the source alone does not
// decide them. `indexer::cfg_active` documents where a second profile would plug
// in.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::cfg_twins::{closing_paren, strip_cfg_gates, TWIN_MARK};
use super::{cypher_str, GraphStore, BULK_BATCH_SIZE, CFG_GATE_LABELS};
use lbug::{LogicalType, Value};

/// `resolution_method` of an edge chosen among `#[cfg]` twins by the build
/// profile or the caller's gate: the label of
/// `ambiguity_policy::Evidence::CfgSelected` (a test there pins the text).
pub const RESOLUTION_CFG_SELECTED: &str = "cfg-selected";

/// The default profile compiles the item.
pub const CFG_ACTIVE: &str = "active";
/// The default profile compiles the item out.
pub const CFG_INACTIVE: &str = "inactive";
/// The source and the default profile do not decide it.
pub const CFG_UNKNOWN: &str = "unknown";

const ACTIVE_COLUMN_TYPE: &str = "STRING DEFAULT ''";

mod file_scope;
pub use file_scope::FileCfg;

/// The compact gates written in `qn`, one per `#cfg(..)` suffix, in path order:
/// `src/lib.rs::m#cfg(unix)::f#cfg(kani)` gives `["unix", "kani"]`. Their
/// conjunction is the condition under which the item exists.
pub(crate) fn cfg_gates_in(qn: &str) -> Vec<&str> {
    let mut gates = Vec::new();
    let mut rest = qn;
    while let Some(start) = rest.find(TWIN_MARK) {
        let after = &rest[start + TWIN_MARK.len()..];
        let Some(close) = closing_paren(after) else {
            break;
        };
        gates.push(&after[..close]);
        rest = &after[close + 1..];
    }
    gates
}

/// One twin node as the read tools show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TwinRow {
    pub id: String,
    pub label: String,
    /// The compact gate under which the item exists: its own `cfg_gate`, or,
    /// for a member of a twin container, the conjunction of the gates in its id.
    pub cfg_gate: String,
    /// `active`, `inactive` or `unknown`; never empty.
    pub cfg_active: String,
}

impl TwinRow {
    /// The shape every read tool shows a twin in.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": self.id,
            "cfg_gate": self.cfg_gate,
            "cfg_active": self.cfg_active,
        })
    }
}

/// What `index_status` reports about the twins of a graph.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CfgTwinSummary {
    /// Names that more than one node holds once the suffixes are stripped.
    pub sets: u64,
    pub members: u64,
    pub active: u64,
    pub inactive: u64,
    pub unknown: u64,
    /// Open `CallSite`s left so on purpose: every candidate is a twin and the
    /// default profile does not pick one.
    pub unresolved_sites: u64,
    /// Twin nodes the default profile compiles out, capped, in id order.
    pub inactive_examples: Vec<TwinRow>,
}

/// How many inactive twins `cfg_twin_summary` lists; the count is exact.
pub const CFG_TWIN_EXAMPLE_CAP: usize = 25;

fn normalize(active: &str) -> String {
    match active {
        CFG_ACTIVE | CFG_INACTIVE => active.to_string(),
        _ => CFG_UNKNOWN.to_string(),
    }
}

fn display_gate(own: &str, id: &str) -> String {
    if !own.is_empty() {
        return own.to_string();
    }
    match cfg_gates_in(id).as_slice() {
        [] => String::new(),
        [one] => (*one).to_string(),
        many => format!("all({})", many.join(",")),
    }
}

impl GraphStore {
    /// `(label, id)` of every node whose id carries a twin suffix. A label the
    /// graph does not have is skipped.
    pub fn cfg_twin_ids(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for label in CFG_GATE_LABELS {
            let cypher = format!(
                "MATCH (n:{label}) WHERE n.id CONTAINS {} RETURN n.id",
                cypher_str(TWIN_MARK)
            );
            if let Ok(rows) = self.execute_query(&cypher) {
                out.extend(
                    rows.rows
                        .into_iter()
                        .map(|r| (label.to_string(), r[0].clone())),
                );
            }
        }
        out
    }

    /// Adds `cfg_active` to every twin label that lacks it. A graph written by
    /// the first part of #353 has `cfg_gate` and the marker, so it passes
    /// `require_cfg_gate_metadata`, but its tables have no `cfg_active`, and the
    /// nodes an index pass re-inserts carry that property: the column must exist
    /// BEFORE the nodes are persisted. Ids do not change (only a column is added),
    /// so `CANONICAL_FORM_VERSION` stays. Called right after the guard by the
    /// incremental refresh and the bootstrap fill, the two paths that write nodes
    /// into an existing graph (a full index removes the old directory first).
    pub fn ensure_cfg_active_columns(&self) -> Result<(), String> {
        for label in CFG_GATE_LABELS {
            self.ensure_node_column(label, "cfg_active", ACTIVE_COLUMN_TYPE)?;
        }
        // The file-level facts of issue #366 (part B), for the same reason.
        self.ensure_file_cfg_columns()
    }

    /// Writes `cfg_active` for every `(label, id, value)`. The column is added
    /// first on a graph written before it existed. Values are this module's
    /// three constants, never caller input.
    pub fn write_cfg_active(
        &self,
        assignments: &[(String, String, &'static str)],
    ) -> Result<(), String> {
        let mut grouped: BTreeMap<(&str, &str), Vec<&str>> = BTreeMap::new();
        for (label, id, value) in assignments {
            grouped.entry((label, value)).or_default().push(id);
        }
        for ((label, value), ids) in grouped {
            self.ensure_node_column(label, "cfg_active", ACTIVE_COLUMN_TYPE)?;
            let cypher = format!(
                "UNWIND $rows AS rid MATCH (n:{label} {{id: rid}}) SET n.cfg_active = {}",
                cypher_str(value)
            );
            for chunk in ids.chunks(BULK_BATCH_SIZE) {
                let values = chunk
                    .iter()
                    .map(|id| Value::String((*id).to_string()))
                    .collect();
                self.run_prepared(&cypher, Value::List(LogicalType::String, values))?;
            }
        }
        Ok(())
    }

    /// Undoes what an earlier resolve chose among twins: every `cfg-selected`
    /// call row goes, and the per-site rows' call sites are opened again, so the
    /// pass that follows decides them under the current build profile. The
    /// choice depends on `cfg_active` and on the gates in the ids, and an edit
    /// of `Cargo.toml` changes the first without changing any file, so a row an
    /// earlier run wrote can name a twin the build no longer compiles.
    /// Same precedent as `reset_macro_expansion`.
    pub(crate) fn reset_cfg_selected(&self) -> Result<(), String> {
        self.reset_call_rows(RESOLUTION_CFG_SELECTED)
    }

    /// Deletes every `Calls_*` row whose `resolution_method` is `method`, and
    /// opens again the call sites that had a per-site row of that method, so the
    /// resolve that follows decides them from the current facts. Rows of every
    /// other method are untouched.
    pub fn reset_call_rows(&self, method: &str) -> Result<(), String> {
        for &(rel, from, _) in super::schema::REL_TABLES {
            if !rel.starts_with("Calls_") {
                continue;
            }
            if from == super::schema::NODE_CALL_SITE {
                self.ensure_node_column("CallSite", "is_resolved", "BOOLEAN DEFAULT false")?;
                self.run(&format!(
                    "MATCH (cs:CallSite)-[r:{rel}]->() WHERE r.resolution_method = {} \
                     SET cs.is_resolved = false",
                    cypher_str(method)
                ))?;
            }
            self.run(&format!(
                "MATCH ()-[r:{rel}]->() WHERE r.resolution_method = {} DELETE r",
                cypher_str(method)
            ))?;
        }
        Ok(())
    }

    /// Deletes the language-server rows (`lsp-definition`) from `from` to a
    /// `#[cfg]` twin for which `drop(from, target)` holds, and opens again the
    /// call sites that lose a per-site row, with the reason `cfg_twins` (issue
    /// #366). A row to a twin the current build compiles out was written by an
    /// earlier run, before an edit of `Cargo.toml` or a server with another cfg
    /// set; the resolve that follows decides those sites again. A twin is a
    /// node whose id carries `#cfg(`, or any node of one of `twin_files`: the
    /// files a `mod` declaration gates or the build compiles out (part B),
    /// whose item ids carry no gate. Rows of every other method, and rows to
    /// any other node, are untouched. Returns the number of rows deleted.
    pub fn reset_lsp_twin_rows(
        &self,
        twin_files: &[String],
        drop: impl Fn(&str, &str) -> bool,
    ) -> Result<usize, String> {
        let mut deleted = 0;
        let mut reopened: Vec<String> = Vec::new();
        let prefixes: Vec<Value> = twin_files
            .iter()
            .map(|f| Value::String(format!("{f}::")))
            .collect();
        for &(rel, from, to) in super::schema::REL_TABLES {
            if !rel.starts_with("Calls_") {
                continue;
            }
            let candidates = self.lsp_twin_candidates((rel, from, to), &prefixes)?;
            for (caller, target) in candidates.iter().filter(|(a, b)| drop(a, b)) {
                self.run(&format!(
                    "MATCH (a:{from} {{id: {}}})-[r:{rel}]->(b:{to} {{id: {}}}) \
                     WHERE r.resolution_method = 'lsp-definition' DELETE r",
                    cypher_str(caller),
                    cypher_str(target)
                ))?;
                deleted += 1;
                if from == super::schema::NODE_CALL_SITE {
                    reopened.push(caller.clone());
                }
            }
        }
        if !reopened.is_empty() {
            self.ensure_node_column("CallSite", "is_resolved", "BOOLEAN DEFAULT false")?;
            for id in &reopened {
                self.run(&format!(
                    "MATCH (cs:CallSite {{id: {}}}) SET cs.is_resolved = false",
                    cypher_str(id)
                ))?;
            }
            let ids: Vec<&str> = reopened.iter().map(String::as_str).collect();
            self.set_callsite_unresolved_reason(&ids, super::CALLSITE_UNRESOLVED_REASON_CFG_TWINS)?;
        }
        Ok(deleted)
    }

    /// `(from id, to id)` of every `lsp-definition` row of `rel` into a node
    /// whose id carries `#cfg(` or starts with one of `prefixes` (`<file>::`).
    /// `resolve_graph` creates every missing relationship table before this
    /// runs, so a failed read is a real error: a stale row to a compiled-out
    /// twin must not survive it silently.
    fn lsp_twin_candidates(
        &self,
        (rel, from, to): (&str, &str, &str),
        prefixes: &[Value],
    ) -> Result<BTreeSet<(String, String)>, String> {
        let pair = |r: Vec<String>| (r[0].clone(), r[1].clone());
        let gated = format!(
            "MATCH (a:{from})-[r:{rel}]->(b:{to}) WHERE r.resolution_method = 'lsp-definition' \
             AND b.id CONTAINS {} RETURN a.id, b.id",
            cypher_str(TWIN_MARK)
        );
        let mut out: BTreeSet<_> = self
            .execute_query(&gated)?
            .rows
            .into_iter()
            .map(pair)
            .collect();
        if prefixes.is_empty() {
            return Ok(out);
        }
        let in_files = format!(
            "UNWIND $files AS prefix MATCH (a:{from})-[r:{rel}]->(b:{to}) \
             WHERE r.resolution_method = 'lsp-definition' AND b.id STARTS WITH prefix \
             RETURN a.id, b.id"
        );
        let files = Value::List(LogicalType::String, prefixes.to_vec());
        let rows = self.query_prepared_params(&in_files, vec![("files", files)])?;
        out.extend(rows.rows.into_iter().map(pair));
        Ok(out)
    }

    /// The ids of the functions and methods under a `#[cfg]` whose id carries no
    /// twin suffix (issue #419): the parser records their gate in `cfg_gate`
    /// though the id does not spell it. Read-only: a label without the column
    /// contributes none.
    pub fn gated_callable_ids(&self) -> std::collections::HashSet<String> {
        let mut out = std::collections::HashSet::new();
        for label in ["Function", "Method"] {
            if !self.node_column_exists(label, "cfg_gate").unwrap_or(false) {
                continue;
            }
            let cypher = format!(
                "MATCH (n:{label}) WHERE n.cfg_gate <> '' AND NOT n.id CONTAINS {} RETURN n.id",
                cypher_str(TWIN_MARK)
            );
            if let Ok(rows) = self.execute_query(&cypher) {
                out.extend(rows.rows.into_iter().map(|r| r[0].clone()));
            }
        }
        out
    }

    /// `id -> cfg_active` of every twin node, normalized. Read-only: a label
    /// without the column contributes `unknown` for its twins.
    pub fn cfg_active_by_id(&self) -> HashMap<String, String> {
        let mut out = HashMap::new();
        for label in CFG_GATE_LABELS {
            let has_column = self
                .node_column_exists(label, "cfg_active")
                .unwrap_or(false);
            let column = if has_column { "n.cfg_active" } else { "''" };
            let cypher = format!(
                "MATCH (n:{label}) WHERE n.id CONTAINS {} RETURN n.id, {column}",
                cypher_str(TWIN_MARK)
            );
            if let Ok(rows) = self.execute_query(&cypher) {
                for row in rows.rows {
                    out.insert(row[0].clone(), normalize(&row[1]));
                }
            }
        }
        out
    }

    /// The twins of the item named `plain` (a qualified name without suffixes):
    /// every node whose id gives `plain` once the suffixes are stripped, by id.
    /// Empty when the item has no twin. Read-only.
    pub fn cfg_twin_rows(&self, plain: &str) -> Vec<TwinRow> {
        let plains = [plain.to_string()].into();
        self.cfg_twin_sets(&plains)
            .remove(plain)
            .unwrap_or_default()
    }

    /// [`Self::cfg_twin_rows`] of every item of `plains`, in one read of each label. An item without a twin has no
    /// entry.
    pub fn cfg_twin_sets(&self, plains: &BTreeSet<String>) -> HashMap<String, Vec<TwinRow>> {
        let leaf = |plain: &String| plain.rsplit("::").next().unwrap_or(plain).to_string();
        let leaves: Vec<String> = plains.iter().map(leaf).collect();
        let mut out: HashMap<String, Vec<TwinRow>> = HashMap::new();
        for label in CFG_GATE_LABELS {
            let has_active = self
                .node_column_exists(label, "cfg_active")
                .unwrap_or(false);
            let active = if has_active { "n.cfg_active" } else { "''" };
            let cypher = format!(
                "MATCH (n:{label}) WHERE n.id CONTAINS {} AND n.name IN $leaves \
                 RETURN n.id, n.cfg_gate, {active} ORDER BY n.id",
                cypher_str(TWIN_MARK)
            );
            let params = vec![("leaves", super::strings(&leaves))];
            let Ok(rows) = self.query_prepared_params(&cypher, params) else {
                continue;
            };
            for row in rows.rows {
                let plain = strip_cfg_gates(&row[0]);
                if plains.contains(&plain) {
                    out.entry(plain).or_default().push(TwinRow {
                        cfg_gate: display_gate(&row[1], &row[0]),
                        cfg_active: normalize(&row[2]),
                        id: row[0].clone(),
                        label: label.to_string(),
                    });
                }
            }
        }
        for twins in out.values_mut() {
            twins.sort_by(|a, b| a.id.cmp(&b.id));
        }
        out
    }

    /// Counts for `index_status`. Read-only.
    pub fn cfg_twin_summary(&self) -> CfgTwinSummary {
        let active = self.cfg_active_by_id();
        let mut summary = CfgTwinSummary {
            members: active.len() as u64,
            ..CfgTwinSummary::default()
        };
        let mut by_plain: HashMap<String, u64> = HashMap::new();
        for id in active.keys() {
            *by_plain.entry(strip_cfg_gates(id)).or_default() += 1;
        }
        summary.sets = by_plain.values().filter(|n| **n >= 2).count() as u64;
        let mut inactive_ids: Vec<&String> = Vec::new();
        for (id, value) in &active {
            match value.as_str() {
                CFG_ACTIVE => summary.active += 1,
                CFG_INACTIVE => {
                    summary.inactive += 1;
                    inactive_ids.push(id);
                }
                _ => summary.unknown += 1,
            }
        }
        inactive_ids.sort();
        summary.inactive_examples = inactive_ids
            .into_iter()
            .take(CFG_TWIN_EXAMPLE_CAP)
            .map(|id| TwinRow {
                id: id.clone(),
                label: String::new(),
                cfg_gate: display_gate("", id),
                cfg_active: CFG_INACTIVE.to_string(),
            })
            .collect();
        summary.unresolved_sites = self.count_cfg_twin_sites();
        summary
    }

    fn count_cfg_twin_sites(&self) -> u64 {
        if !self
            .node_column_exists("CallSite", "unresolved_reason")
            .unwrap_or(false)
        {
            return 0;
        }
        let cypher = format!(
            "MATCH (c:CallSite) WHERE c.is_resolved = false AND c.unresolved_reason = {} \
             RETURN count(c)",
            cypher_str(super::CALLSITE_UNRESOLVED_REASON_CFG_TWINS)
        );
        self.execute_query(&cypher)
            .ok()
            .and_then(|q| q.rows.first().and_then(|r| r.first()?.parse().ok()))
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gates_of_an_id_are_read_in_path_order() {
        assert_eq!(
            cfg_gates_in("src/lib.rs::m#cfg(unix)::f#cfg(all(a,b))"),
            ["unix", "all(a,b)"]
        );
        assert!(cfg_gates_in("src/lib.rs::f").is_empty());
        assert!(cfg_gates_in("src/lib.rs::f#cfg(unclosed").is_empty());
    }

    #[test]
    fn a_container_member_shows_the_gates_of_its_path_as_one_conjunction() {
        assert_eq!(display_gate("", "src/lib.rs::m#cfg(unix)::f"), "unix");
        assert_eq!(
            display_gate("", "src/lib.rs::m#cfg(unix)::S#cfg(kani)::f"),
            "all(unix,kani)"
        );
        assert_eq!(
            display_gate("not(unix)", "src/lib.rs::f#cfg(not(unix))"),
            "not(unix)"
        );
    }

    #[test]
    fn only_the_two_decided_values_survive_normalization() {
        assert_eq!(normalize("active"), "active");
        assert_eq!(normalize("inactive"), "inactive");
        assert_eq!(normalize(""), "unknown");
        assert_eq!(normalize("maybe"), "unknown");
    }
}
