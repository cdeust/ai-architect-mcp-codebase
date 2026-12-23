//! Asks a decision of each row, and keeps the rows that count.

use super::over_limit;

/// The rows that count, and whether there are more of them than the limit.
#[derive(Debug, Clone)]
pub(crate) struct Selection<T> {
    pub(crate) rows: Vec<T>,
    pub(crate) is_over_limit: bool,
}

/// Asks of each row whether it counts, and keeps those that do.
pub(crate) fn select<T>(
    limit: usize,
    rows: impl IntoIterator<Item = T>,
    counts: impl Fn(&T) -> Result<bool, String>,
) -> Result<Selection<T>, String> {
    let mut selected = Vec::new();
    let mut answers = Vec::new();
    for row in rows {
        let is_counted = counts(&row)?;
        answers.push(is_counted);
        if is_counted {
            selected.push(row);
        }
    }
    Ok(Selection {
        rows: selected,
        is_over_limit: over_limit(limit, &answers),
    })
}
