//! What the words of a COBOL file say (ADR-0070): the divisions, the programs, the labels, `COPY` and `EXEC`. The
//! statements that run something are in `statements`.

use std::collections::{BTreeSet, HashMap};

use super::emit::{Emitted, Target, KIND_FUNCTION, KIND_PROGRAM};
use super::replacing::{rules_at, NameRules};
use super::statements::is_verb;
use super::words::{Kind, Word};

/// Where the words stand. A copied file starts in `Unknown`: it can hold a part of any division.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Division {
    Unknown,
    Identification,
    /// The text of `AUTHOR`, `REMARKS` and the like: prose, up to the next division.
    Comment,
    /// `ENVIRONMENT` and `DATA`.
    Declarations,
    Procedure,
}

/// The paragraphs of the identification division that hold prose.
const COMMENT_ENTRIES: [&str; 6] = [
    "AUTHOR",
    "DATE-COMPILED",
    "DATE-WRITTEN",
    "INSTALLATION",
    "REMARKS",
    "SECURITY",
];

/// The names that start the entries and the sections of the declarations. None can be a label.
const DECLARATION_HEADS: [&str; 20] = [
    "COMMUNICATION",
    "CONFIGURATION",
    "FD",
    "FILE",
    "FILE-CONTROL",
    "I-O-CONTROL",
    "INPUT-OUTPUT",
    "LINKAGE",
    "LOCAL-STORAGE",
    "OBJECT-COMPUTER",
    "RD",
    "REPORT",
    "REPOSITORY",
    "SCREEN",
    "SD",
    "SELECT",
    "SOURCE-COMPUTER",
    "SPECIAL-NAMES",
    "WORKING-STORAGE",
    "CD",
];

/// The words that can stand alone before a period without being a label.
const NOT_A_LABEL: [&str; 22] = [
    "CLOSE",
    "COMMIT",
    "CONTINUE",
    "COPY",
    "DECLARATIVES",
    "EJECT",
    "ELSE",
    "END",
    "END-EXEC",
    "END-IF",
    "END-PERFORM",
    "EXEC",
    "EXIT",
    "GO",
    "GOBACK",
    "RETURN",
    "ROLLBACK",
    "SKIP1",
    "SKIP2",
    "SKIP3",
    "STOP",
    "SUPPRESS",
];

pub(super) struct Reader<'w> {
    pub(super) words: &'w [Word],
    pub(super) at: usize,
    pub(super) out: Emitted,
    /// The literals of the file that can be the name of a program: `CALL` takes its name from a value.
    pub(super) values: BTreeSet<String>,
    /// The lines that the reader makes nothing of.
    pub(super) unread: Vec<(u32, u32)>,
    division: Division,
    /// Whether the next word starts a sentence.
    starts: bool,
    /// Where the procedure division of the open program starts, until something of it is read.
    start: Option<Target>,
    /// The same, while the declaratives are read: the program starts after them.
    start_after: Option<Target>,
    /// The index of the last `END PROGRAM` of each name.
    ends: HashMap<&'w str, usize>,
    has_read: bool,
}

impl<'w> Reader<'w> {
    pub(super) fn of(file: &str, words: &'w [Word]) -> Self {
        let ends = words.windows(3).enumerate().filter_map(|(at, three)| {
            let is_end = three[0].is("END") && (three[1].is("PROGRAM") || three[1].is("FUNCTION"));
            is_end.then_some((three[2].text.as_str(), at))
        });
        Self {
            words,
            at: 0,
            out: Emitted::of(file),
            values: BTreeSet::new(),
            unread: Vec::new(),
            division: Division::Unknown,
            starts: true,
            start: None,
            start_after: None,
            ends: ends.collect(),
            has_read: false,
        }
    }

    pub(super) fn read(mut self) -> Self {
        while self.at < self.words.len() {
            let before = self.at;
            self.step();
            // A step always goes on; this holds whatever one of them does with a file that ends in its middle.
            self.at = self.at.max(before + 1);
        }
        let last = self.words.last().map_or(1, |word| word.line);
        self.out.end_file(last);
        // A copied file can hold nothing but statements.
        let first = self.words.first().filter(|word| !is_verb(word));
        if let Some(first) = first.filter(|_| !self.has_read) {
            self.unread.push((first.line, last));
        }
        self
    }

    pub(super) fn word(&self, ahead: usize) -> Option<&'w Word> {
        self.words.get(self.at + ahead)
    }

    pub(super) fn next_is(&self, ahead: usize, name: &str) -> bool {
        self.word(ahead).is_some_and(|word| word.is(name))
    }

    fn is_period(&self, ahead: usize) -> bool {
        self.word(ahead)
            .is_some_and(|word| word.kind == Kind::Period)
    }

    /// The line of the last word read.
    fn line_before(&self) -> u32 {
        let before = self.at.checked_sub(1);
        before.map_or(1, |at| self.words[at].line)
    }

    fn step(&mut self) {
        let word = &self.words[self.at];
        let is_prose = self.division == Division::Comment;
        // `DIVISION` is reserved, and the entry before it can lack its period.
        if word.kind == Kind::Name && self.next_is(1, "DIVISION") {
            return self.enter_division(word);
        }
        if self.starts && self.header(word) {
            return;
        }
        match word.text.as_str() {
            _ if is_prose || word.kind != Kind::Name => {
                if !is_prose {
                    self.value(word);
                }
                self.pass(1);
            }
            "COPY" if self.word(1).is_some_and(|word| word.kind != Kind::Period) => self.copy(),
            "EXEC" | "EXECUTE" => self.embedded(),
            "FUNCTION" if self.division == Division::Declarations => self.repository(),
            _ if self.runs_statements() => self.statement(word),
            _ => self.pass(1),
        }
    }

    fn runs_statements(&self) -> bool {
        matches!(self.division, Division::Unknown | Division::Procedure)
    }

    /// Goes past `count` words that say nothing here.
    pub(super) fn pass(&mut self, count: usize) {
        self.at += count;
        let last = self.words.get(self.at.wrapping_sub(1));
        self.starts = last.is_some_and(|word| word.kind == Kind::Period);
        if !self.starts && self.division == Division::Procedure {
            self.start = None;
        }
    }

    /// Goes past the end of the sentence.
    fn pass_sentence(&mut self) {
        let rest = self.words.get(self.at..).unwrap_or(&[]);
        let length = rest.iter().take_while(|word| word.kind != Kind::Period);
        self.at += length.count() + 1;
        self.starts = true;
    }

    /// Keeps a literal that can be the name of a program, or reports the one that no quote closes.
    fn value(&mut self, word: &Word) {
        match word.kind {
            Kind::Literal => self.values.extend(program_name(&word.text)),
            Kind::OpenLiteral => self.unread.push((word.line, word.line)),
            _ => {}
        }
    }

    /// Reads what starts a part of the file; false when `word` starts none.
    fn header(&mut self, word: &'w Word) -> bool {
        if word.kind != Kind::Name {
            return false;
        }
        match word.text.as_str() {
            "PROGRAM-ID" => self.program(KIND_PROGRAM),
            "FUNCTION-ID" => self.program(KIND_FUNCTION),
            "END" if self.next_is(1, "PROGRAM") || self.next_is(1, "FUNCTION") => {
                let name = self.word(2).map_or("", |name| &name.text);
                self.out.end_program(name, word.line);
                self.start = None;
                self.division = Division::Unknown;
                self.pass_sentence();
            }
            "END" if self.next_is(1, "DECLARATIVES") => {
                self.start = self.start_after.take();
                self.pass_sentence();
            }
            "DECLARATIVES" if self.runs_statements() => {
                self.start_after = self.start.take();
                self.pass_sentence();
            }
            name if COMMENT_ENTRIES.contains(&name) && self.is_in_identification() => {
                self.division = Division::Comment;
                self.at += 1;
            }
            name if DECLARATION_HEADS.contains(&name) && self.can_declare() => {
                self.has_read = true;
                self.division = Division::Declarations;
                self.at += 1;
                self.starts = false;
            }
            name if is_level_number(name) => {
                self.has_read = true;
                return false;
            }
            _ => return self.label(word),
        }
        true
    }

    fn can_declare(&self) -> bool {
        !matches!(self.division, Division::Comment | Division::Procedure)
    }

    fn is_in_identification(&self) -> bool {
        matches!(self.division, Division::Identification | Division::Comment)
    }

    fn enter_division(&mut self, word: &'w Word) {
        self.has_read = true;
        self.division = match word.text.as_str() {
            "IDENTIFICATION" | "ID" => Division::Identification,
            "PROCEDURE" => Division::Procedure,
            _ => Division::Declarations,
        };
        let starts = self.division == Division::Procedure && self.out.has_program();
        self.start = starts.then(|| Target::at(word));
        self.pass_sentence();
    }

    /// `PROGRAM-ID. NAME IS INITIAL COMMON PROGRAM.`
    fn program(&mut self, kind: &'static str) {
        self.at += 1 + usize::from(self.is_period(1));
        let name = self
            .word(0)
            .filter(|word| matches!(word.kind, Kind::Name | Kind::Literal));
        let Some(name) = name else {
            self.unread.push((self.line_before(), self.line_before()));
            return;
        };
        self.has_read = true;
        self.division = Division::Identification;
        let name = Word {
            text: name.text.trim().to_uppercase(),
            ..name.clone()
        };
        let (at, ends) = (self.at, &self.ends);
        let goes_on = |holder: &str| ends.get(holder).is_some_and(|end| *end > at);
        self.out.open_program(kind, &name, goes_on);
        let clauses = self.words[self.at..].iter();
        let mut clauses = clauses.take_while(|word| word.kind != Kind::Period);
        if clauses.any(|word| word.is("COMMON")) {
            self.out.make_common();
        }
        self.pass_sentence();
    }

    /// `NAME.` or `NAME SECTION.` where statements stand; false when `word` is no label.
    fn label(&mut self, word: &'w Word) -> bool {
        let is_section = self.next_is(1, "SECTION");
        let is_alone = is_section || self.is_period(1);
        let is_label = is_alone && !NOT_A_LABEL.contains(&word.text.as_str());
        if !is_label || !self.runs_statements() {
            return false;
        }
        self.has_read = true;
        self.out.label(word, is_section, self.line_before());
        if let Some(start) = self.start.take() {
            let first = Target {
                name: word.text.clone(),
                ..start
            };
            self.out.starts_at(&first);
        }
        self.pass_sentence();
        true
    }

    /// `COPY NAME OF LIBRARY REPLACING ... .`
    fn copy(&mut self) {
        self.has_read = true;
        let started = self.starts;
        let line = self.words[self.at].line;
        self.at += 1;
        let path = self.copied_name();
        if self.next_is(0, "OF") || self.next_is(0, "IN") {
            self.at += 2;
        }
        while self.next_is(0, "SUPPRESS") || self.next_is(0, "PRINTING") {
            self.at += 1;
        }
        let mut rules = Vec::new();
        if self.next_is(0, "REPLACING") {
            (rules, self.at) = rules_at(self.words, self.at + 1);
        }
        self.out.copy(&path, &NameRules::of(&rules), line);
        // What the program starts with can stand in the copied text.
        self.start = None;
        // The copied text ends its own sentence.
        self.starts = started || self.is_period(0);
        self.at += usize::from(self.is_period(0));
    }

    /// `NAME`, `NAME.cpy` or `'dir/name.cpy'`.
    fn copied_name(&mut self) -> String {
        let mut path = self.word(0).map_or("", |word| &word.text).to_string();
        self.at += 1;
        if self.word(0).is_some_and(|word| word.is_mark(".")) {
            path = format!("{path}.{}", self.word(1).map_or("", |word| &word.text));
            self.at += 2;
        }
        path.trim().to_string()
    }

    /// The functions that the `REPOSITORY` paragraph names; those of the language come with `INTRINSIC`.
    fn repository(&mut self) {
        let rest = self.words[self.at + 1..].iter();
        let names = rest.take_while(|word| word.kind == Kind::Name && !word.is("FUNCTION"));
        let names: Vec<String> = names.map(|word| word.text.clone()).collect();
        let count = names.len();
        if names.last().is_none_or(|last| last != "INTRINSIC") {
            let names = names.into_iter().filter(|name| name != "AS");
            self.out.declare_functions(names);
        }
        self.pass(1 + count);
    }

    /// `EXEC SQL ... END-EXEC` and the like.
    fn embedded(&mut self) {
        let started = self.starts;
        let rest = &self.words[self.at..];
        let Some(length) = rest.iter().position(|word| word.is("END-EXEC")) else {
            let lines = (rest[0].line, rest[rest.len() - 1].line);
            self.unread.push(lines);
            self.at = self.words.len();
            return;
        };
        self.has_read = true;
        let body = &rest[1..length];
        for word in body {
            self.value(word);
        }
        match body.split_first() {
            Some((kind, text)) if kind.is("SQL") => self.sql(text),
            Some((kind, text)) if kind.is("CICS") => self.cics(text),
            _ => {}
        }
        self.start = None;
        self.at += length + 1;
        self.starts = started;
    }

    /// Something of the procedure division was understood here.
    pub(super) fn has_read_a_statement(&mut self) {
        self.has_read = true;
    }
}

/// The number that starts the description of a data item: `01.` is no label.
fn is_level_number(name: &str) -> bool {
    name.len() <= 2 && name.bytes().all(|b| b.is_ascii_digit())
}

/// The name of the program that a value can hold: `CALL` compares it without the blanks that fill the item.
pub(super) fn program_name(value: &str) -> Option<String> {
    /// source: a program name has 8 characters on z/OS; GnuCOBOL takes 63 (`word-length` of default.conf).
    const LONGEST: usize = 63;
    let name = value.trim_end();
    let is_name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '$' | '#' | '@');
    let has_letter = name.bytes().any(|b| b.is_ascii_alphabetic());
    let fits = name.len() <= LONGEST && has_letter && name.chars().all(is_name);
    fits.then(|| name.to_ascii_uppercase())
}
