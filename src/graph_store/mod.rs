// graph_store — LadybugDB port for the code-intelligence graph.
//
// This module wraps `lbug::Database` + `lbug::Connection` behind a clean
// interface. The rest of the codebase depends only on `GraphStore` methods,
// never on `lbug` directly. If we ever swap the backing store, only this
// file changes.

use lbug::{Connection, Database, LogicalType, PreparedStatement, SystemConfig, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;

pub mod body_kind;
pub mod callsite_reasons;
mod cfg_active;
mod cfg_twins;
pub(crate) mod code_context;
mod columns;
mod config;
mod counts;
mod ddl;
mod handles;
mod http_contract;
pub mod import_roots;
pub(crate) mod java_facts;
mod macro_reset;
pub(crate) use columns::{callee_shape::*, hint_via::*};
pub(crate) use columns::{RECEIVER_HINT_VIA_IMPORT_PREFIX, RECEIVER_HINT_VIA_RETURN_TYPE};
pub(crate) use macro_reset::{is_rust_macro_site, rust_macro_site_predicate};
mod symbol_name;
pub(crate) use symbol_name::symbol_name;
mod membership;
mod python_import_facts;
mod recovery;
mod result_rows;
mod ts_import_facts;
use result_rows::{count_result, drain_result, drain_result_capped, MAX_DRAINED_ROWS};
mod schema;
pub mod seal;
mod serialize;
mod writes;
pub(crate) use cfg_active::cfg_gates_in;
pub use cfg_active::{
    FileCfg, TwinRow, CFG_ACTIVE, CFG_INACTIVE, CFG_UNKNOWN, RESOLUTION_CFG_SELECTED,
};
#[cfg(test)]
pub(crate) use cfg_twins::CANONICAL_FORM_VERSION;
pub(crate) use cfg_twins::{has_cfg_gate, strip_cfg_gates};
pub use cfg_twins::{CALLSITE_UNRESOLVED_REASON_CFG_TWINS, CFG_GATE_LABELS};
pub use columns::label_declares_column;
use columns::*;
pub use config::*;
pub use counts::GraphCounts;
use ddl::*;
pub use handles::{register_release_hook, release_open_handles};
pub use membership::{community_ids, community_of, process_names, CommunityRow, SymbolMatch};
// Only `tests.rs` reaches these via `use super::*` (production code calls
// `Self::recover_from_stale_sidecars`/`is_stale_sidecar_db_id_error` through
// their full paths) — gated to match, so a non-test build has no unused-import warning.
#[cfg(test)]
use recovery::*;
pub use schema::*;

// ---------------------------------------------------------------------------
// Shared edge types — a bulk-insertable graph edge is (from_id, to_id,
// properties). Named here (the module that owns `bulk_insert_edges`) so
// every caller across the crate shares one definition instead of repeating
// the nested-tuple shape (clippy::type_complexity, coding-standards.md §3.1).
// ---------------------------------------------------------------------------

/// A single edge's key-value property list, e.g. `[("weight", "0.4")]`.
pub type EdgeProps = Vec<(String, String)>;

/// One bulk-insertable edge: `(from_id, to_id, properties)`.
pub type PropEdge = (String, String, EdgeProps);

/// A batch of edges of the same relationship table, ready for
/// `GraphStore::bulk_insert_edges`.
pub type PropEdgeList = Vec<PropEdge>;

// ---------------------------------------------------------------------------
// Cypher string escaping — security-critical.
//
// Escaping is the FALLBACK, not the primary defence. The Rust crate does expose
// parameter binding — `Connection::prepare` + `execute(stmt, params)`, reached
// here through `run_prepared_params` (writes) and `query_prepared_params`
// (reads) — and a bound value never enters the query text, so no escaping rule
// stands between it and the parser. Prefer binding for any caller-influenced
// value on a hot lookup path.
//
// This comment used to assert that "lbug 0.15 exposes no parameterized-query
// API in the Rust crate". That was false by the time it was read:
// `insert_file_content` has been binding `$id`/`$content` through that very API.
// A wrong claim about what the engine offers is how a whole codebase settles
// for the weaker defence.
//
// Interpolation with `cypher_str` remains correct and remains necessary where
// the value is a SCHEMA identifier — a label or a relationship-table name
// cannot be a parameter in Cypher — and for the bulk UNWIND builders. An
// unescaped single quote (or backslash-escape of one) closes the literal and
// allows arbitrary Cypher injection (including `DETACH DELETE`).
//
// Rules (order matters):
//   1. `\\` → `\\\\` (escape backslashes FIRST to avoid double-processing),
//   2. `'`  → `\\'`  (escape quotes after),
//   3. wrap result in single quotes.
//
// source: Neo4j Cypher Manual §"Literals" — string literals use `'` delimiters,
// backslash is the escape character. Applies to LadybugDB which mirrors openCypher.
// ---------------------------------------------------------------------------

/// Escapes a raw string for safe use as a Cypher single-quoted string literal.
/// Returns the string already wrapped in single quotes.
/// ALL user-controlled values heading into Cypher must go through this helper.
pub fn cypher_str(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('\'');
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            _ => out.push(ch),
        }
    }
    out.push('\'');
    out
}

// ---------------------------------------------------------------------------
// Bulk-insert batch size.
//
// source: Kuzu/LadybugDB practitioner guidance — batching multiple CREATE
// clauses in a single Cypher query amortizes parser + planner + lock costs.
// 500 is a common sweet spot: large enough to dominate per-call overhead,
// small enough to keep the generated Cypher text under typical statement
// limits. Tunable; not derived from a paper.
// source: empirical — per-row CREATE was measured as the dominant indexing
// cost in the Fermi scalability audit of this codebase (April 2026).
pub const BULK_BATCH_SIZE: usize = 500;

// ---------------------------------------------------------------------------
// QueryResult — thin wrapper returned by execute_query
// ---------------------------------------------------------------------------

/// Result of a Cypher query: column names + row data as strings.
pub struct QueryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

// ---------------------------------------------------------------------------
// GraphStore — owns the lbug Database + Connection
// ---------------------------------------------------------------------------

pub struct GraphStore {
    // Cache of prepared UNWIND statements keyed by the exact Cypher text.
    // A fresh prepare() is ~0.5-2 ms; with one bulk call per file per label
    // the 500-file fixture produces ~4000 bulk calls so uncached prepare
    // alone costs multiple seconds. Keyed by Cypher rather than by label
    // because node rows with different property subsets generate different
    // UNWIND statements (File rows without size_bytes, etc.).
    // source: scalability_bench regression observed April 2026 when
    // prepare-per-call was introduced; caching restores linear scaling.
    // `Option` so a statement can be TAKEN OUT for the duration of an
    // execute without removing its entry: the key stays, so returning it costs
    // no allocation. Removing the entry re-allocated the key on every call,
    // which regressed the bulk-insert loop this cache exists for from zero
    // allocations after the first chunk to one alloc/dealloc pair per chunk.
    stmt_cache: RefCell<HashMap<String, Option<PreparedStatement>>>,
    conn: Connection<'static>,
    // Safety: `_db` is heap-allocated via lbug's C++ bridge (UniquePtr).
    // `Connection` borrows `Database` through a raw pointer on the C++ side,
    // not through Rust's borrow checker. Moving the Rust struct does not
    // invalidate the C++ pointer because `Database.db` is `UnsafeCell<UniquePtr>`
    // — the heap allocation is stable. lbug marks both Database and Connection
    // as Send+Sync. This self-referential pattern is safe here because:
    //   (a) `_db` is never moved out or dropped before `conn`,
    //   (b) lbug's own test suite uses the same stack-lifetime pattern,
    //   (c) struct fields drop in declaration order, so `_db` is declared LAST:
    //       the cached statements and `conn` are destroyed while the database
    //       they point into is still alive (issue #311).
    _db: Database,
}

impl GraphStore {
    /// Opens (or creates) a LadybugDB database at `path`, using the
    /// by-construction `system_config()` (test bound, prod override, or the
    /// issue #25 production default — see that function's doc comment for
    /// the precedence rule).
    ///
    /// It withdraws the graph's analysis seal first (issue #443, `seal`): a
    /// handle opened here may write, and the seal must not outlive a write.
    pub fn open_or_create(path: &Path) -> Result<Self, String> {
        crate::runtime_policy::check_write_allowed(path)?;
        release_open_handles(path)?;
        seal::withdraw(path)?;
        Self::open_or_create_with_config(path, system_config()?)
    }

    /// `open_or_create` for the read cache only: it does not release the cached
    /// handles of `path`, because it is the cache that is opening one (issue
    /// #352, see `handles`).
    pub fn open_for_cache(path: &Path) -> Result<Self, String> {
        crate::runtime_policy::check_write_allowed(path)?;
        Self::open_or_create_with_config(path, system_config()?)
    }

    /// Opens (or creates) a LadybugDB database at `path` with an explicit
    /// `SystemConfig`, bypassing `system_config()`'s env-var resolution.
    ///
    /// Since the 8 GiB-cap repeal (2026-08-14) its only caller is
    /// `open_or_create` itself, which always resolves the config through
    /// `system_config()` first — this is the seam between "decide the
    /// config" and "open with it", not an alternate entry point. The tests
    /// that once used it to open at an explicit `max_db_size` were removed
    /// with the property they pinned (see `graph_store::tests` and
    /// `graph_cache`'s amended capacity test).
    pub(crate) fn open_or_create_with_config(
        path: &Path,
        config: SystemConfig,
    ) -> Result<Self, String> {
        let db = match Database::new(path, config.clone()) {
            Ok(db) => db,
            Err(first) => {
                // issue #201: a graph left behind by a previous database with
                // the same name refuses to open forever — the only documented
                // remedy was a human `rm -rf`. Self-heal the one condition
                // where that is provably safe, and only that one.
                Self::recover_from_stale_sidecars(path, &first.to_string())?;
                Database::new(path, config).map_err(|e| {
                    crate::write_diagnostics::annotate_write_failure(
                        path,
                        &format!(
                            "lbug database open failed after quarantining stale \
                             sidecars (first attempt: {first}): {e}"
                        ),
                    )
                })?
            }
        };
        Self::from_database(db)
    }

    /// Opens an existing sealed graph without repair/recovery, writes, or
    /// checkpointing. Used for read-only evidence on independently sealed snapshots.
    pub fn open_sealed_read_only(path: &Path) -> Result<Self, String> {
        let config = system_config()?.read_only(true);
        let db = Database::new(path, config).map_err(|_| "sealed graph unavailable".to_owned())?;
        Self::from_database(db)
    }

    fn from_database(db: Database) -> Result<Self, String> {
        // Safety: see comment on the struct. The Database is heap-stable and
        // outlives the Connection because `_db` is the last field, so it drops last.
        let conn: Connection<'static> = unsafe {
            std::mem::transmute::<Connection<'_>, Connection<'static>>(
                Connection::new(&db).map_err(|e| format!("lbug connection failed: {e}"))?,
            )
        };
        Ok(GraphStore {
            stmt_cache: RefCell::new(HashMap::new()),
            conn,
            _db: db,
        })
    }

    /// Creates the full 3a schema (node tables + relationship tables).
    pub fn create_schema(&self) -> Result<(), String> {
        for ddl in node_table_ddl() {
            self.exec_ddl(&ddl)?;
        }
        for ddl in rel_table_ddl() {
            self.exec_ddl(&ddl)?;
        }
        Ok(())
    }

    /// Executes an arbitrary Cypher query and returns columns + rows.
    ///
    /// Intentionally UNBOUNDED. This is a shared internal primitive: 70+ callers
    /// (resolvers, the indexer dedup pass, `node_count`/`edge_count`, history
    /// persist) require the complete result set, and silently `.take(n)`-ing
    /// here would corrupt graph resolution rather than just trim a response.
    /// Per the bounded-I/O plan the host-cap bound belongs at the MCP response
    /// boundary, not on this primitive — see `crate::response_budget` and the
    /// LIMIT injection in `do_query_graph`, the byte-budget caps in
    /// `do_get_impact` / `do_get_processes`, and the per-relation LIMITs in
    /// `search::find_related_out` / `find_related_in`.
    pub fn execute_query(&self, cypher: &str) -> Result<QueryResult, String> {
        drain_result(&mut self.run(cypher)?)
    }

    /// Executes untrusted, user-supplied Cypher (the `query_graph` tool) under
    /// two engine-authoritative guards the lexical keyword blocklist in
    /// `query_handlers` cannot provide (fleet-watch#15):
    ///
    ///   1. Database-write enforcement via lbug's own
    ///      `PreparedStatement::is_read_only`. `prepare` parses, binds and
    ///      plans without executing; the engine then reports whether the
    ///      statement mutates the database. This catches every write and DDL
    ///      from the compiled plan rather than from a keyword scan, so a
    ///      mutation spelled in syntax the lexical layer does not enumerate is
    ///      still refused.
    ///   2. A wall-clock query timeout, so a pathological plan (e.g. an
    ///      unbounded variable-length `MATCH (a)-[*]->(b)` whose `LIMIT` caps
    ///      rows, not traversal work) cannot pin the single-threaded MCP
    ///      worker indefinitely. It is applied before `prepare` so that
    ///      binding and planning — not only execution — are bounded.
    ///
    /// SCOPE — what this guard does NOT cover. `is_read_only` answers
    /// "does this mutate the DATABASE", not "does this touch the filesystem".
    /// lbug's `StatementReadWriteAnalyzer` overrides `visitCopyFrom` but
    /// leaves `visitCopyTo`, `visitExportDatabase`, `visitImportDatabase` and
    /// `visitAttachDatabase` at the base visitor's no-op, so all four are
    /// classified read-only. Measured 2026-08-24 against lbug 0.19.1: both on
    /// this path and on a `SystemConfig::read_only(true)` handle — which
    /// reaches the SAME predicate through `ClientContext::validateTransaction`
    /// — `COPY (..) TO 'f.csv'` and `EXPORT DATABASE 'd'` execute and write
    /// the filesystem. Those statements are refused upstream by the lexical
    /// gate (`query_handlers::FORBIDDEN_CYPHER_KEYWORDS`), which is therefore
    /// load-bearing rather than redundant; the two layers cover disjoint
    /// families. Pinned by `engine_gate_does_not_cover_filesystem_writes`.
    ///
    /// Single statement only: `prepare` refuses a `;`-chained request
    /// ("We do not support prepare multiple statements"). A trailing `;` is
    /// accepted. `query_handlers` turns a chain into an explicit reason code.
    ///
    /// The timeout is scoped to this call and reset to the engine default
    /// (`0` = disabled) on every exit path, so it cannot leak onto the shared
    /// cached handle that write tools (`ingest_traces`) reuse — an aborted
    /// mid-write ingestion is the failure this ordering exists to prevent.
    ///
    /// source: lbug 0.19.1 `PreparedStatement::is_read_only` (connection.rs:56),
    /// `Connection::set_query_timeout` (connection.rs:360),
    /// `lbug-src/src/include/parser/visitor/statement_read_write_analyzer.h`,
    /// `lbug-src/src/main/client_context.cpp:520-521`.
    pub fn execute_read_only_query(
        &self,
        cypher: &str,
        timeout_ms: u64,
    ) -> Result<QueryResult, String> {
        // Bound plan+bind+execute, and reset on every exit path below.
        self.conn.set_query_timeout(timeout_ms);
        let prepared = self.prepare_read_only(cypher);
        let collected = match prepared {
            Ok(mut stmt) => self.collect_prepared(&mut stmt, cypher),
            Err(e) => Err(e),
        };
        self.conn.set_query_timeout(0);
        collected
    }

    /// Prepares `cypher` and refuses it unless the engine classifies the
    /// compiled plan as non-mutating. Split out so the timeout set/reset pair
    /// around it stays a single straight-line sequence.
    fn prepare_read_only(&self, cypher: &str) -> Result<PreparedStatement, String> {
        let stmt = self
            .conn
            .prepare(cypher)
            .map_err(|e| format!("query failed [{cypher}]: {e}"))?;
        if !stmt.is_read_only() {
            return Err("read_only_query_required: statement mutates the \
                        database (write or DDL) and is refused on the \
                        read-only query path"
                .to_string());
        }
        Ok(stmt)
    }

    /// Executes an already-prepared, parameterless statement and drains its
    /// rows into a `QueryResult`. Split out of `execute_read_only_query` so the
    /// timeout reset around it stays a single straight-line pair.
    fn collect_prepared(
        &self,
        stmt: &mut PreparedStatement,
        cypher: &str,
    ) -> Result<QueryResult, String> {
        let mut result = self
            .conn
            .execute(stmt, Vec::<(&str, Value)>::new())
            .map_err(|e| format!("query failed [{cypher}]: {e}"))?;
        drain_result_capped(&mut result, MAX_DRAINED_ROWS)
    }

    /// Executes a parameterized READ against the cached prepared statement for
    /// `cypher` and returns its rows.
    ///
    /// The read-side sibling of `run_prepared_params`: same statement cache,
    /// same binding, but it drains the result instead of discarding it. A bound
    /// value never becomes query text, so the escaping rules in `cypher_str`
    /// are not in the path at all — which is the point on a lookup whose input
    /// embeds a file path an attacker may have named.
    ///
    /// Schema identifiers (labels, relationship tables) still have to be
    /// formatted into the text: Cypher has no parameter form for them. Those
    /// come from this crate's own constants, never from a caller.
    pub fn query_prepared_params(
        &self,
        cypher: &str,
        params: Vec<(&str, Value)>,
    ) -> Result<QueryResult, String> {
        // Take / use / return, so no borrow of the cache is alive across
        // `execute` + `drain_result`. See `take_cached_stmt` for why a scoped
        // block cannot achieve this.
        let mut stmt = self.take_cached_stmt(cypher)?;
        let outcome = match self.conn.execute(&mut stmt, params) {
            Ok(mut result) => drain_result(&mut result),
            Err(e) => Err(format!("execute [{cypher}]: {e}")),
        };
        self.return_cached_stmt(cypher, stmt);
        outcome
    }

    /// Returns the total number of nodes across all node tables.
    pub fn node_count(&self) -> Result<u64, String> {
        let mut total: u64 = 0;
        for label in NODE_LABELS {
            let cypher = format!("MATCH (n:{label}) RETURN count(n)");
            match self.run(&cypher) {
                Ok(mut r) => {
                    total +=
                        count_result(r.next()).map_err(|e| format!("count of {label}: {e}"))?;
                }
                Err(_) => continue,
            }
        }
        Ok(total)
    }

    // -- private helpers ----------------------------------------------------

    fn exec_ddl(&self, ddl: &str) -> Result<(), String> {
        self.conn
            .query(ddl)
            .map_err(|e| format!("DDL failed [{ddl}]: {e}"))?;
        Ok(())
    }

    fn run(&self, cypher: &str) -> Result<lbug::QueryResult<'_>, String> {
        self.conn
            .query(cypher)
            .map_err(|e| format!("query failed [{cypher}]: {e}"))
    }

    /// Runs one UNWIND execute() against the cached prepared statement for
    /// `cypher`, preparing and inserting into the cache on first use.
    /// The cache is critical: the per-call prepare() cost dominates small
    /// bulk chunks (common when indexing small files), and caching turns
    /// the whole bulk path into a single plan-once/execute-many loop.
    fn run_prepared(&self, cypher: &str, rows: Value) -> Result<(), String> {
        self.run_prepared_params(cypher, vec![("rows", rows)])
    }

    /// Generalization of `run_prepared` for statements with more than one
    /// (or a non-`rows`-named) parameter — currently only
    /// `insert_file_content`'s named-field `CREATE`. Shares the same
    /// prepared-statement cache: identical cypher text across calls, only
    /// the bound values differ.
    fn run_prepared_params(&self, cypher: &str, params: Vec<(&str, Value)>) -> Result<(), String> {
        let mut stmt = self.take_cached_stmt(cypher)?;
        let outcome = self
            .conn
            .execute(&mut stmt, params)
            .map(|_| ())
            .map_err(|e| format!("execute [{cypher}]: {e}"));
        self.return_cached_stmt(cypher, stmt);
        outcome
    }

    /// Removes the prepared statement for `cypher` from the cache, preparing
    /// one on a miss.
    ///
    /// TAKING it out is the point. A `RefMut` held across `conn.execute` is a
    /// double-borrow panic waiting for the first call that reaches this cache
    /// from inside an execute or a drain, and this store is cached
    /// process-wide. Scoping the guard with a block cannot help: the statement
    /// borrows FROM the map, so the guard lives exactly as long as the
    /// statement does, wherever the braces go. The borrow must END, which means
    /// the statement must leave.
    fn take_cached_stmt(&self, cypher: &str) -> Result<PreparedStatement, String> {
        // Takes the VALUE out and leaves the entry, so `return_cached_stmt`
        // reuses the existing key instead of allocating a new one.
        if let Some(slot) = self.stmt_cache.borrow_mut().get_mut(cypher) {
            if let Some(cached) = slot.take() {
                return Ok(cached);
            }
        }
        self.conn
            .prepare(cypher)
            .map_err(|e| format!("prepare failed [{cypher}]: {e}"))
    }

    /// Puts the statement back so the next call plans once and executes many.
    /// Called on the failure path too: a failed execute does not invalidate the
    /// compiled plan, and dropping it would silently turn the cache off for
    /// that statement.
    fn return_cached_stmt(&self, cypher: &str, stmt: PreparedStatement) {
        let mut cache = self.stmt_cache.borrow_mut();
        match cache.get_mut(cypher) {
            // The common path after the first call: the key is already there,
            // so this is a move into an existing slot and allocates nothing.
            Some(slot) => *slot = Some(stmt),
            None => {
                cache.insert(cypher.to_string(), Some(stmt));
            }
        }
    }
}

#[cfg(test)]
mod read_only_tests;
#[cfg(test)]
mod tests;
