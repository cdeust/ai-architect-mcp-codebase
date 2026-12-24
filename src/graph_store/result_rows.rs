//! Boundary between fallible LadybugDB rows and the owned graph-store result.
//! A conversion error may carry source text. Do not copy it into MCP errors.
use super::{serialize::value_to_string, QueryResult};
use lbug::{ConversionError, Value};

type EngineRow = Result<Vec<Value>, ConversionError>;
const ROW_ERROR: &str = "could not decode graph result row";

/// The part of a result that one page needs.
#[derive(Clone, Copy)]
pub struct RowWindow {
    /// Rows to pass over before the page starts.
    pub skip: u64,
    /// Characters to keep. The row that reaches them is the last one kept.
    pub max_chars: usize,
    /// Puts the rows in the order of their text first. Two runs of a statement without an order of its own give its
    /// rows in two orders, and a page cut in the second would leave rows out and repeat others.
    pub by_text: bool,
}

/// The rows of one page, and how many rows the statement returned in all.
pub struct RowPage {
    pub result: QueryResult,
    pub seen: u64,
}

/// Drains all rows for internal trusted queries (resolver/clustering/indexer scans).
pub(super) fn drain_result(result: &mut lbug::QueryResult<'_>) -> Result<QueryResult, String> {
    let columns = result.get_column_names();
    let rows = collect_rows(result)?;
    Ok(QueryResult { columns, rows })
}

/// Counts every row and keeps those of `window`: a result of any size costs the memory of one page, unless its rows have
/// to be put in order, which takes them all.
pub(super) fn drain_window(
    result: &mut lbug::QueryResult<'_>,
    window: RowWindow,
) -> Result<RowPage, String> {
    let columns = result.get_column_names();
    let (rows, seen) = if window.by_text {
        let mut rows = collect_rows(result)?;
        rows.sort_unstable();
        collect_window(rows.into_iter().map(Ok), window, |cells| cells)?
    } else {
        collect_window(result, window, |row| texts(&row))?
    };
    Ok(RowPage {
        result: QueryResult { columns, rows },
        seen,
    })
}

fn texts(row: &[Value]) -> Vec<String> {
    row.iter().map(value_to_string).collect()
}

fn collect_rows(rows: impl IntoIterator<Item = EngineRow>) -> Result<Vec<Vec<String>>, String> {
    rows.into_iter()
        .map(|row| {
            row.map(|row| texts(&row))
                .map_err(|_| ROW_ERROR.to_string())
        })
        .collect()
}

/// `cells` gives the text of a row, and is asked for the rows of the window alone.
fn collect_window<R>(
    rows: impl IntoIterator<Item = Result<R, ConversionError>>,
    window: RowWindow,
    cells: impl Fn(R) -> Vec<String>,
) -> Result<(Vec<Vec<String>>, u64), String> {
    let (mut kept, mut chars, mut seen) = (Vec::new(), 0, 0);
    for row in rows {
        let row = row.map_err(|_| ROW_ERROR)?;
        if seen >= window.skip && chars <= window.max_chars {
            let cells = cells(row);
            chars += cells.iter().map(|c| c.len() + 1).sum::<usize>();
            kept.push(cells);
        }
        seen += 1;
    }
    Ok((kept, seen))
}

/// A successful COUNT query yields precisely one numeric scalar even for an
/// empty table. Keep that true zero distinct from a missing or undecodable row.
pub(super) fn count_result(row: Option<EngineRow>) -> Result<u64, &'static str> {
    let cells = row
        .ok_or("missing graph count row")?
        .map_err(|_| ROW_ERROR)?;
    match cells.as_slice() {
        [Value::UInt64(value)] => Ok(*value),
        [Value::Int64(value)] => u64::try_from(*value).map_err(|_| "negative graph count"),
        _ => Err("expected one integer graph count"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_row_never_yields_partial_results() {
        for failed in 0..3 {
            let rows = (0..3).map(|i| {
                if i == failed {
                    Err(ConversionError::Date(0))
                } else {
                    Ok(vec![Value::Int64(i)])
                }
            });
            assert_eq!(collect_rows(rows), Err(ROW_ERROR.to_string()));
        }
    }

    #[test]
    fn successful_rows_keep_columns_and_order() {
        let rows = [
            Ok(vec![Value::Int64(2), Value::Bool(true)]),
            Ok(vec![Value::Int64(1), Value::Bool(false)]),
        ];
        assert_eq!(collect_rows(rows).unwrap(), [["2", "true"], ["1", "false"]]);
        assert!(collect_rows([]).unwrap().is_empty());
    }

    #[test]
    fn count_accepts_only_one_nonnegative_scalar_and_preserves_a_real_zero() {
        for (row, n) in [
            (Value::Int64(0), 0),
            (Value::Int64(9), 9),
            (Value::UInt64(u64::MAX), u64::MAX),
        ] {
            assert_eq!(count_result(Some(Ok(vec![row]))), Ok(n));
        }
        assert_eq!(
            count_result(Some(Err(ConversionError::Date(0)))),
            Err(ROW_ERROR)
        );
        assert!(count_result(None).is_err());
        for malformed in [
            vec![],
            vec![Value::Int64(-1)],
            vec![Value::Bool(false)],
            vec![Value::Int64(0), Value::Int64(1)],
        ] {
            assert!(count_result(Some(Ok(malformed))).is_err());
        }
    }

    /// 100,501 rows were refused; the rows past them are counted and the page is still served.
    #[test]
    fn a_window_keeps_one_page_of_a_result_of_any_size() {
        let rows = || (0..200_000).map(|i| Ok(vec![Value::Int64(i)]));
        let window = |skip, max_chars| RowWindow {
            skip,
            max_chars,
            by_text: false,
        };
        let cells = |row: Vec<Value>| texts(&row);
        let (kept, seen) = collect_window(rows(), window(150_000, 20), cells).unwrap();
        assert_eq!(seen, 200_000);
        assert_eq!(kept, [["150000"], ["150001"], ["150002"]]);
        let (kept, seen) = collect_window(rows(), window(u64::MAX, 20), cells).unwrap();
        assert_eq!((kept.len(), seen), (0, 200_000));
        let broken = (0..3).map(|i| match i {
            2 => Err(ConversionError::Date(0)),
            _ => Ok(vec![Value::Int64(i)]),
        });
        assert_eq!(
            collect_window(broken, window(0, 1), cells),
            Err(ROW_ERROR.to_string())
        );
    }
}
