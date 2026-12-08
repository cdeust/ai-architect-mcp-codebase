//! Boundary between fallible LadybugDB rows and the owned graph-store result.
//! A conversion error may carry source text. Do not copy it into MCP errors.
use super::{serialize::value_to_string, QueryResult};
use lbug::{ConversionError, Value};

type EngineRow = Result<Vec<Value>, ConversionError>;
const ROW_ERROR: &str = "could not decode graph result row";

pub(super) fn drain_result(result: &mut lbug::QueryResult<'_>) -> Result<QueryResult, String> {
    let columns = result.get_column_names();
    let rows = collect_rows(result)?;
    Ok(QueryResult { columns, rows })
}

fn collect_rows(rows: impl IntoIterator<Item = EngineRow>) -> Result<Vec<Vec<String>>, String> {
    rows.into_iter()
        .map(|row| {
            Ok(row
                .map_err(|_| ROW_ERROR)?
                .iter()
                .map(value_to_string)
                .collect())
        })
        .collect()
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
}
