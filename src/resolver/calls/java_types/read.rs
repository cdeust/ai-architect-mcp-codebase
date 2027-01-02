//! The facts of the graph, read under one budget: the graph may come from somebody else.
use super::parallel::in_parallel;
use super::world::File;
use crate::graph_store::java_units::Row;
use crate::graph_store::GraphStore;
use crate::java_unit::{length, unpack, Budget};

pub(super) struct Read {
    pub(super) files: Vec<File>,
    /// The files whose row is not one that the index writes, or is past the budget.
    pub(super) refused: Vec<String>,
}

/// The rows are counted before they are read, and expanded to nothing before they are kept.
pub(super) fn read(store: &GraphStore, mut budget: Budget) -> Result<Read, String> {
    let rows = store.java_unit_rows()?;
    let (mut files, mut refused) = (Vec::new(), Vec::new());
    let mut left = rows.as_slice();
    while !left.is_empty() {
        let (batch, rest) = left.split_at(budget.batch(left.iter().map(|it| it.size)));
        if batch.is_empty() {
            refused.push(&left[0]);
            left = &left[1..];
            continue;
        }
        let units = store.java_units(batch)?;
        let lengths = in_parallel(units.len(), |index| length(&units[index]))?;
        let count = budget.take(&lengths);
        let read = in_parallel(count, |index| unpack(&units[index]))?;
        for (row, unit) in batch.iter().zip(read) {
            match unit {
                Some(unit) => files.push(File {
                    path: row.file.clone(),
                    unit,
                }),
                None => refused.push(row),
            }
        }
        left = rest;
        if count < batch.len() {
            let past = batch[count..].iter().chain(rest);
            let before = refused.len();
            refused.extend(past);
            eprintln!(
                "[ai-architect-mcp-codebase] {}",
                budget.refusal(refused.len() - before)
            );
            break;
        }
    }
    let path = |it: &Row| it.file.clone();
    let refused = refused.into_iter().map(path).collect();
    Ok(Read { files, refused })
}
