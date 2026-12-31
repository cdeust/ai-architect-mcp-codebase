//! The names that each file reads as values (`parser::value_reads`), kept on its `File` node (ADR-0068).

use std::collections::BTreeSet;

use lbug::{LogicalType, Value};

use super::{last_segment, strings, GraphStore, BULK_BATCH_SIZE};

/// The version of what the parser puts in the column. Bump it when a row of `parser::value_reads::grammars` changes
/// what is read, or when a language is added, so that a graph written before is not believed: a refresh passes over a
/// file that did not change, and one of the new language would stay without symbols. 2: the ways that the review of the
/// first form found. 3: COBOL (ADR-0070). 4: C# (ADR-0069).
const VALUE_READS_FORM: u32 = 4;
const MARKER_ID: &str = "value_reads_form";
const COLUMN: (&str, &str) = ("File", "value_reads");

impl GraphStore {
    /// Refuses a graph whose tables have no place for the names: `index_codebase` cannot write in it.
    pub(crate) fn require_value_read_column(&self) -> Result<(), String> {
        match self.node_columns_exist(&[COLUMN])? {
            true => Ok(()),
            false => Err(refusal()),
        }
    }

    /// Refuses a graph that has the names of none of its files, or of another form: a refresh reads the changed files
    /// alone, and would vouch for the others.
    pub(crate) fn require_value_reads(&self) -> Result<(), String> {
        match self.has_value_reads()? {
            true => Ok(()),
            false => Err(refusal()),
        }
    }

    pub(crate) fn has_value_reads(&self) -> Result<bool, String> {
        let is_current = self.marker_form(MARKER_ID)? == Some(VALUE_READS_FORM);
        Ok(is_current && self.node_columns_exist(&[COLUMN])?)
    }

    /// Records that the names of every parsed file are in the graph, at the end of a full index.
    pub(crate) fn write_value_reads_marker(&self) -> Result<(), String> {
        self.write_marker(MARKER_ID, VALUE_READS_FORM)
    }

    /// Writes the names of each file, one a line, each between two line ends.
    pub(crate) fn write_value_reads(
        &self,
        files: &[(String, BTreeSet<String>)],
    ) -> Result<(), String> {
        let mut rows = Vec::with_capacity(files.len());
        for (file, names) in files {
            let mut text = String::from("\n");
            for name in names {
                text.push_str(name);
                text.push('\n');
            }
            rows.push((file.clone(), text));
        }
        self.write_file_texts(COLUMN.1, &rows)
    }

    /// `(file, name as read)` for each file that reads one of `bares` as a value: alone, behind a dot (`.save`) or
    /// after a path (`Form::save`).
    pub(crate) fn value_reads_of(&self, bares: &[String]) -> Result<Vec<(String, String)>, String> {
        let query = "MATCH (f:File) WHERE any(name IN $names WHERE contains(f.value_reads, name)) \
                     RETURN f.id, f.value_reads ORDER BY f.id";
        // Every spelling ends in the bare name, then a line end.
        let ends: Vec<String> = bares.iter().map(|bare| format!("{bare}\n")).collect();
        let wanted: BTreeSet<&str> = bares.iter().map(String::as_str).collect();
        let mut found = Vec::new();
        for row in self.held_rows(query, vec![("names", strings(&ends))])? {
            let [file, names] = row.as_slice() else {
                continue;
            };
            let named = names.lines().filter(|name| {
                // A selector of Objective-C keeps its colons (`add:to:`), as the name of its method does.
                wanted.contains(last_segment(name))
            });
            found.extend(named.map(|name| (file.clone(), name.to_string())));
        }
        Ok(found)
    }

    /// Sets the text column `column` of the `File` nodes `(id, text)`, by typed batches and primary key like the other
    /// writes of the graph.
    pub(super) fn write_file_texts(
        &self,
        column: &'static str,
        rows: &[(String, String)],
    ) -> Result<(), String> {
        let cypher =
            format!("UNWIND $rows AS row MATCH (f:File {{id: row.id}}) SET f.{column} = row.text");
        let fields = ["id", "text"].map(|name| (name.to_owned(), LogicalType::String));
        let row_type = LogicalType::Struct {
            fields: fields.into(),
        };
        let value = |(id, text): &(String, String)| {
            Value::Struct(vec![
                ("id".to_owned(), Value::String(id.clone())),
                ("text".to_owned(), Value::String(text.clone())),
            ])
        };
        for chunk in rows.chunks(BULK_BATCH_SIZE) {
            let values = chunk.iter().map(value).collect();
            self.run_prepared(&cypher, Value::List(row_type.clone(), values))?;
        }
        Ok(())
    }
}

fn refusal() -> String {
    format!(
        "graph lacks the names that files read as values (form {VALUE_READS_FORM}); full reindex required \
         (index_codebase with full: true)"
    )
}
