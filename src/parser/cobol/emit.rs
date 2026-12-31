//! The nodes of a COBOL file, and the places its statements stand in (ADR-0070).
//!
//! A program, a function of the user, an `ENTRY`, a section and a paragraph are all `Function` nodes: each is a place
//! that a statement runs by its name. `body_kind` says which it is.

use std::collections::{BTreeSet, HashSet};

use super::replacing::NameRules;
use super::words::Word;
use crate::parser::{
    qual, ExtractedNode, ExtractedRef, LABEL_CALL_SITE, LABEL_FUNCTION, LABEL_IMPORT,
};

pub(crate) const KIND_PROGRAM: &str = "cobol_program";
pub(crate) const KIND_FUNCTION: &str = "cobol_function";
pub(crate) const KIND_ENTRY: &str = "cobol_entry";
pub(crate) const KIND_SECTION: &str = "cobol_section";
pub(crate) const KIND_PARAGRAPH: &str = "cobol_paragraph";
/// The `linkage` of a program that the programs beside it can call by its name, although another one holds it.
pub(crate) const LINKAGE_COMMON: &str = "common";

/// How deep programs can stand in each other; a deeper one is read as standing beside. source: the ids of the nodes
/// hold every level, so the bound keeps them in proportion to the file. The tuning corpus has 2 levels (ADR-0070).
const DEEPEST_PROGRAM: usize = 16;

/// A place that is open: the index of its node, and its id.
#[derive(Clone)]
struct Open {
    node: usize,
    id: String,
}

struct Program {
    open: Open,
    name: String,
    /// The functions of the user that its `REPOSITORY` paragraph names.
    functions: BTreeSet<String>,
}

/// A name that a statement runs, where it is written.
#[derive(Clone)]
pub(super) struct Target {
    pub(super) name: String,
    /// The section written after `OF`.
    pub(super) section: String,
    pub(super) line: u32,
    pub(super) column: u32,
}

impl Target {
    pub(super) fn at(word: &Word) -> Self {
        Self {
            name: word.text.clone(),
            section: String::new(),
            line: word.line,
            column: word.column,
        }
    }

    /// `NAME`, or `NAME OF SECTION`.
    fn spelled(&self) -> String {
        match self.section.as_str() {
            "" => self.name.clone(),
            section => format!("{} OF {section}", self.name),
        }
    }
}

pub(super) struct Emitted {
    pub(super) file: String,
    pub(super) nodes: Vec<ExtractedNode>,
    pub(super) refs: Vec<ExtractedRef>,
    ids: HashSet<String>,
    programs: Vec<Program>,
    section: Option<Open>,
    paragraph: Option<Open>,
}

impl Emitted {
    pub(super) fn of(file: &str) -> Self {
        Self {
            file: file.to_string(),
            nodes: Vec::new(),
            refs: Vec::new(),
            ids: HashSet::new(),
            programs: Vec::new(),
            section: None,
            paragraph: None,
        }
    }

    /// The id of the place that holds the next statement.
    fn place(&self) -> &str {
        let label = self.paragraph.as_ref().or(self.section.as_ref());
        label.map_or_else(|| self.program(), |open| &open.id)
    }

    fn program(&self) -> &str {
        let program = self.programs.last();
        program.map_or(&self.file, |program| &program.open.id)
    }

    pub(super) fn has_program(&self) -> bool {
        !self.programs.is_empty()
    }

    /// Opens a program. `is_inside` says whether the open program named `it` goes on after this one.
    pub(super) fn open_program(
        &mut self,
        kind: &'static str,
        name: &Word,
        is_inside: impl Fn(&str) -> bool,
    ) {
        let last = name.line.saturating_sub(1);
        self.close_section(last);
        while let Some(holder) = self.programs.last() {
            if is_inside(&holder.name) && self.programs.len() < DEEPEST_PROGRAM {
                break;
            }
            self.close_program(last);
        }
        let scope = self.program().to_string();
        let open = self.function(kind, name, &scope);
        self.programs.push(Program {
            open,
            name: name.text.clone(),
            functions: BTreeSet::new(),
        });
    }

    /// Marks the open program as one that its neighbours can call.
    pub(super) fn make_common(&mut self) {
        if let Some(program) = self.programs.last() {
            let linkage = ("linkage".to_string(), LINKAGE_COMMON.to_string());
            self.nodes[program.open.node].properties.push(linkage);
        }
    }

    /// Closes the program `name`, with the ones it holds; nothing when no program of the name is open.
    pub(super) fn end_program(&mut self, name: &str, line: u32) {
        self.close_section(line);
        if let Some(index) = self.programs.iter().rposition(|it| it.name == name) {
            while self.programs.len() > index {
                self.close_program(line);
            }
        }
    }

    pub(super) fn end_file(&mut self, line: u32) {
        self.close_section(line);
        while !self.programs.is_empty() {
            self.close_program(line);
        }
    }

    fn close_program(&mut self, line: u32) {
        if let Some(program) = self.programs.pop() {
            self.close(&program.open, line);
        }
    }

    fn close_section(&mut self, line: u32) {
        self.close_paragraph(line);
        if let Some(open) = self.section.take() {
            self.close(&open, line);
        }
    }

    fn close_paragraph(&mut self, line: u32) {
        if let Some(open) = self.paragraph.take() {
            self.close(&open, line);
        }
    }

    fn close(&mut self, open: &Open, line: u32) {
        let node = &mut self.nodes[open.node];
        node.end_line = node.start_line.max(u64::from(line));
    }

    pub(super) fn label(&mut self, name: &Word, is_section: bool, last_line: u32) {
        if is_section {
            self.close_section(last_line);
            let scope = self.program().to_string();
            self.section = Some(self.function(KIND_SECTION, name, &scope));
        } else {
            self.close_paragraph(last_line);
            let scope = self.place().to_string();
            self.paragraph = Some(self.function(KIND_PARAGRAPH, name, &scope));
        }
    }

    /// An `ENTRY`: a second name of the program, which runs from where it stands.
    pub(super) fn entry(&mut self, name: &Word) {
        let scope = self.program().to_string();
        let entry = self.function(KIND_ENTRY, name, &scope);
        let around = self.paragraph.as_ref().or(self.section.as_ref());
        let Some(around) = around.map(|open| &self.nodes[open.node]) else {
            return;
        };
        let target = Target {
            name: around.name.clone(),
            ..Target::at(name)
        };
        self.site_from(&entry.id, "start", &target, "");
    }

    /// The functions of the user that the open program can call without `CALL`.
    pub(super) fn declare_functions(&mut self, names: impl Iterator<Item = String>) {
        if let Some(program) = self.programs.last_mut() {
            program.functions.extend(names);
        }
    }

    pub(super) fn is_declared_function(&self, name: &str) -> bool {
        let mut programs = self.programs.iter();
        programs.any(|program| program.functions.contains(name))
    }

    /// The program runs `target` when it starts.
    pub(super) fn starts_at(&mut self, target: &Target) {
        let program = self.program().to_string();
        self.site_from(&program, "start", target, "");
    }

    /// The statement `verb`, in the place that is open, runs `target`.
    pub(super) fn site(&mut self, verb: &str, target: &Target) {
        let place = self.place().to_string();
        self.site_from(&place, verb, target, "");
    }

    /// The end of the range that a statement runs from `start`.
    pub(super) fn site_through(&mut self, start: &Target, end: &Target) {
        let place = self.place().to_string();
        self.site_from(&place, "through", end, &start.spelled());
    }

    fn site_from(&mut self, place: &str, verb: &str, target: &Target, start: &str) {
        let mut id = format!("{place}::call@{}:{}", target.line, target.column + 1);
        // The words that a `REPLACE` puts in place of one stand where that one did.
        if !self.ids.insert(id.clone()) {
            id = format!("{id}.{}", self.nodes.len());
        }
        let property = |name: &str, value: &str| (name.to_string(), value.to_string());
        self.nodes.push(ExtractedNode {
            label: LABEL_CALL_SITE.to_string(),
            name: target.name.clone(),
            qualified_name: id.clone(),
            start_line: u64::from(target.line),
            end_line: u64::from(target.line),
            visibility: String::new(),
            properties: vec![
                property("callee_name", &target.name),
                property("lsp_col", &target.column.to_string()),
                property("callee_shape", verb),
                property("receiver_hint", &target.section),
                property("receiver_hint_via", start),
            ],
        });
        self.reference("Defines", place, &id);
        self.reference("Calls", &id, &target.name);
    }

    /// `path` as it is written, and what the names of the file become once copied.
    pub(super) fn copy(&mut self, path: &str, rules: &NameRules, line: u32) {
        let id = qual(self.place(), &format!("import:{path}"));
        let id = self.own_id(id, line);
        let file = self.file.clone();
        self.reference("Defines", &file, &id);
        self.reference("Imports", &id, path);
        self.nodes.push(ExtractedNode {
            label: LABEL_IMPORT.to_string(),
            name: path.to_string(),
            qualified_name: id,
            start_line: u64::from(line),
            end_line: u64::from(line),
            visibility: String::new(),
            properties: vec![
                ("path".to_string(), path.to_string()),
                ("alias".to_string(), rules.to_string()),
            ],
        });
    }

    fn function(&mut self, kind: &'static str, name: &Word, scope: &str) -> Open {
        // `::` separates the levels of an id, so the colons of a `:TAG:` that a copy replaces cannot stay in it.
        let id = self.own_id(qual(scope, &in_an_id(&name.text)), name.line);
        let file = self.file.clone();
        self.reference("Defines", &file, &id);
        self.nodes.push(ExtractedNode {
            label: LABEL_FUNCTION.to_string(),
            name: name.text.clone(),
            qualified_name: id.clone(),
            start_line: u64::from(name.line),
            end_line: u64::from(name.line),
            visibility: String::new(),
            properties: vec![("body_kind".to_string(), kind.to_string())],
        });
        Open {
            node: self.nodes.len() - 1,
            id,
        }
    }

    /// `id`, or `id@line` when another node has it, or `id@line.n` when both are taken.
    fn own_id(&mut self, id: String, line: u32) -> String {
        if self.ids.insert(id.clone()) {
            return id;
        }
        let on_its_line = format!("{id}@{line}");
        if self.ids.insert(on_its_line.clone()) {
            return on_its_line;
        }
        format!("{on_its_line}.{}", self.nodes.len())
    }

    fn reference(&mut self, kind: &str, from: &str, to: &str) {
        self.refs.push(ExtractedRef {
            kind: kind.to_string(),
            from_qualified_name: from.to_string(),
            to_qualified_name: to.to_string(),
        });
    }
}

/// `(TAG)-INIT` for `:TAG:-INIT`.
fn in_an_id(name: &str) -> String {
    let mut is_open = false;
    let written = name.chars().map(|c| match c {
        ':' => {
            is_open = !is_open;
            if is_open {
                '('
            } else {
                ')'
            }
        }
        other => other,
    });
    written.collect()
}
