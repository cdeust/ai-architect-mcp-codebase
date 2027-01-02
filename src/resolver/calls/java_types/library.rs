//! The public Java API, from the table that `scripts/java_api/ApiTable.java` writes: one line for each type, its name and
//! its declaration without bodies, and the releases that its parts came with. A type is read when a program names it, by the reader that reads the project.
use super::ages::Ages;
use crate::java_unit::{lower, GraphIds, Unit};
use std::collections::HashMap;
use std::sync::OnceLock;

const TABLE: &[u8] = include_bytes!("java_api.tsv.zst");

pub(super) struct Library {
    text: String,
    /// The place of each type in `types`.
    names: HashMap<String, u32>,
    types: Vec<Entry>,
}

struct Entry {
    /// The bytes of its declaration in `text`.
    start: usize,
    end: usize,
    name_start: usize,
    /// The bytes of the ages of its parts.
    ages_end: usize,
    unit: OnceLock<Unit>,
    ages: OnceLock<Ages>,
}

impl Library {
    pub(super) fn load() -> Result<Self, String> {
        let bytes = zstd::decode_all(TABLE).map_err(|e| format!("Java API table: {e}"))?;
        let text = String::from_utf8(bytes).map_err(|e| format!("Java API table: {e}"))?;
        let (mut names, mut types, mut at) = (HashMap::new(), Vec::new(), 0);
        for line in text.split_inclusive('\n') {
            let parts = line.split_once('\t');
            if let Some((name, rest)) = parts {
                let declared = rest.split('\t').next().unwrap_or(rest).trim_end();
                let start = at + name.len() + 1;
                names.insert(name.to_owned(), types.len() as u32);
                types.push(Entry {
                    start,
                    end: start + declared.len(),
                    name_start: at,
                    ages_end: at + line.trim_end().len(),
                    unit: OnceLock::new(),
                    ages: OnceLock::new(),
                });
            }
            at += line.len();
        }
        Ok(Self { text, names, types })
    }

    pub(super) fn find(&self, name: &str) -> Option<u32> {
        self.names.get(name).copied()
    }

    pub(super) fn len(&self) -> usize {
        self.types.len()
    }

    pub(super) fn name(&self, index: u32) -> &str {
        let entry = &self.types[index as usize];
        &self.text[entry.name_start..entry.start - 1]
    }

    /// The declaration of one type, alone in its unit.
    pub(super) fn unit(&self, index: u32) -> &Unit {
        let entry = &self.types[index as usize];
        entry
            .unit
            .get_or_init(|| read(&self.text[entry.start..entry.end]).unwrap_or_default())
    }

    pub(super) fn ages(&self, index: u32) -> &Ages {
        let entry = &self.types[index as usize];
        let read = || Ages::read(&self.text[entry.end..entry.ages_end]);
        entry.ages.get_or_init(read)
    }
}

fn read(source: &str) -> Option<Unit> {
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_java::LANGUAGE.into())
        .ok()?;
    let tree = parser.parse(source, None)?;
    Some(lower(source, tree.root_node(), &GraphIds::default()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table is data of this crate: each line of it must give one type that the reader reads in full.
    #[test]
    fn every_line_of_the_table_is_one_declaration() {
        let library = Library::load().unwrap();
        assert!(library.len() > 4000, "{} types", library.len());
        for index in 0..library.len() as u32 {
            let unit = library.unit(index);
            let name = library.name(index);
            assert_eq!(unit.types.len(), 1, "{name}");
            let decl = &unit.types[0];
            assert!(name.ends_with(decl.name.as_ref()), "{name}");
            let broken = crate::java_unit::Mods::BROKEN;
            assert!(!decl.mods.has(broken), "{name}");
            assert!(decl.methods.iter().all(|it| !it.mods.has(broken)), "{name}");
        }
    }
}
