//! Database-side guards for read-only graph statements.
use super::{
    result_rows::{drain_result, drain_window, RowPage, RowWindow},
    unordered_page::Census,
    GraphStore, QueryResult,
};
use lbug::Value;

/// Engine execution timeout shared by both public graph query surfaces.
/// Applied per statement and reset on return; not a bound for the complete
/// request or a separate wall-clock deadline on the Rust-side prepare.
/// source: LadybugDB 0.23.1 client_context.cpp, executeNoLock/startTimer.
/// The 30 s ceiling is the existing provisional query_graph limit: legitimate
/// interactive queries should return well under it; recalibrate only against
/// measured legitimate workloads that exceed it.
pub(crate) const READ_QUERY_TIMEOUT_MS: u64 = 30_000;

fn with_query_timeout<T>(timeout_ms: u64, apply: impl Fn(u64), run: impl FnOnce() -> T) -> T {
    apply(timeout_ms);
    let result = run();
    apply(0);
    result
}

impl GraphStore {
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
    ///   2. The engine timeout for statement execution. Row limits do not
    ///      bound the work the engine does before returning those rows.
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
    pub fn execute_read_only_page(
        &self,
        cypher: &str,
        window: RowWindow,
        timeout_ms: u64,
    ) -> Result<RowPage, String> {
        if window.in_order {
            return self.run_read_only(cypher, Vec::new(), timeout_ms, |r| drain_window(r, window));
        }
        let (columns, census) = self.run_read_only(cypher, Vec::new(), timeout_ms, |r| {
            Ok((r.get_column_names(), Census::counted(r, window)?))
        })?;
        let seen = census.seen();
        let rows = census
            .page(|part| self.run_read_only(cypher, Vec::new(), timeout_ms, |r| part.rows_of(r)))?;
        Ok(RowPage {
            result: QueryResult { columns, rows },
            seen,
        })
    }

    /// Every row of the statement, under the same guards.
    #[cfg(test)]
    pub(crate) fn execute_read_only_query(
        &self,
        cypher: &str,
        timeout_ms: u64,
    ) -> Result<QueryResult, String> {
        self.execute_read_only_query_params(cypher, Vec::new(), timeout_ms)
    }

    /// Every row of a statement with bound parameters, under the same guards.
    /// The caller owns the statement text and any lexical admission policy.
    pub(crate) fn execute_read_only_query_params(
        &self,
        cypher: &str,
        params: Vec<(&str, Value)>,
        timeout_ms: u64,
    ) -> Result<QueryResult, String> {
        self.run_read_only(cypher, params, timeout_ms, drain_result)
    }

    fn run_read_only<T>(
        &self,
        cypher: &str,
        params: Vec<(&str, Value)>,
        timeout_ms: u64,
        drain: impl FnOnce(&mut lbug::QueryResult<'_>) -> Result<T, String>,
    ) -> Result<T, String> {
        with_query_timeout(
            timeout_ms,
            |ms| self.conn.set_query_timeout(ms),
            || {
                let mut statement = self
                    .conn
                    .prepare(cypher)
                    .map_err(|e| format!("query failed [{cypher}]: {e}"))?;
                if !statement.is_read_only() {
                    return Err("read_only_query_required: statement mutates the \
                            database (write or DDL) and is refused on the \
                            read-only query path"
                        .to_owned());
                }
                let mut result = self
                    .conn
                    .execute(&mut statement, params)
                    .map_err(|e| format!("query failed [{cypher}]: {e}"))?;
                drain(&mut result)
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[test]
    fn read_statement_timeout_is_scoped_on_success_and_error() {
        let active = Cell::new(0);
        let changes = RefCell::new(Vec::new());
        let set = |ms| {
            active.set(ms);
            changes.borrow_mut().push(ms);
        };
        for result in [Ok("rows"), Err("bind error")] {
            assert_eq!(
                with_query_timeout(READ_QUERY_TIMEOUT_MS, set, || {
                    assert_eq!(active.get(), READ_QUERY_TIMEOUT_MS);
                    result
                }),
                result
            );
            assert_eq!(active.get(), 0);
        }
        assert_eq!(
            *changes.borrow(),
            [READ_QUERY_TIMEOUT_MS, 0, READ_QUERY_TIMEOUT_MS, 0]
        );
    }

    #[test]
    fn read_statement_binds_values_and_handles_missing_parameter() {
        let dir = tempfile::tempdir().expect("query fixture");
        let store = GraphStore::open_or_create(&dir.path().join("graph")).expect("open fixture");
        let sql = "RETURN $name AS name";
        let read = || {
            store
                .execute_read_only_query_params(
                    sql,
                    vec![("name", Value::String("sample".into()))],
                    READ_QUERY_TIMEOUT_MS,
                )
                .expect("read one bound value")
        };
        assert_eq!(read().rows, [["sample"]]);
        assert!(store
            .execute_read_only_query_params(sql, Vec::new(), READ_QUERY_TIMEOUT_MS)
            .is_err());
        assert_eq!(read().rows, [["sample"]]);
    }
}
