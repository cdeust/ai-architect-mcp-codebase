//! The statements that run a label or a program (ADR-0070): each gives one site for each name it runs.

use super::emit::Target;
use super::reader::{program_name, Reader};
use super::words::{Kind, Word};

/// The words that follow `PERFORM` when no label does: a condition, or the first verb of the statements it repeats.
const AFTER_PERFORM: [&str; 53] = [
    "ACCEPT",
    "ADD",
    "ALLOCATE",
    "ALTER",
    "CALL",
    "CANCEL",
    "CLOSE",
    "COMPUTE",
    "CONTINUE",
    "DELETE",
    "DISPLAY",
    "DIVIDE",
    "END-PERFORM",
    "EVALUATE",
    "EXEC",
    "EXECUTE",
    "EXIT",
    "FOREVER",
    "FREE",
    "GENERATE",
    "GO",
    "GOBACK",
    "IF",
    "INITIALIZE",
    "INITIATE",
    "INSPECT",
    "INVOKE",
    "JSON",
    "MERGE",
    "MOVE",
    "MULTIPLY",
    "NEXT",
    "OPEN",
    "PERFORM",
    "READ",
    "RELEASE",
    "RETURN",
    "REWRITE",
    "SEARCH",
    "SET",
    "SORT",
    "START",
    "STOP",
    "STRING",
    "SUBTRACT",
    "TERMINATE",
    "TEST",
    "UNSTRING",
    "UNTIL",
    "VARYING",
    "WITH",
    "WRITE",
    "XML",
];

pub(super) fn is_verb(word: &Word) -> bool {
    word.kind == Kind::Name && AFTER_PERFORM.contains(&word.text.as_str())
}

impl<'w> Reader<'w> {
    pub(super) fn statement(&mut self, word: &'w Word) {
        let is_procedure = self.next_is(1, "PROCEDURE");
        match word.text.as_str() {
            "PERFORM" => self.perform(),
            // `EXIT PERFORM` leaves a loop: the next word is another statement.
            "EXIT" if self.next_is(1, "PERFORM") => self.pass(2),
            "GO" => self.go_to(),
            "ALTER" => self.alter(),
            // SORT and MERGE; XML PARSE.
            "INPUT" | "OUTPUT" | "PROCESSING" if is_procedure => {
                self.pass(2);
                self.pass_if(&["IS"]);
                self.range("perform");
            }
            "CALL" => self.call(),
            // `SET WS-PTR TO ENTRY 'NAME'` takes the address of a program instead.
            "ENTRY" if self.is_literal(1) && !self.follows("TO") => self.entry(),
            name if self.out.is_declared_function(name) => {
                self.out.site("function", &Target::at(word));
                self.pass(1);
            }
            _ => self.pass(1),
        }
    }

    fn pass_if(&mut self, words: &[&str]) {
        if words.iter().any(|word| self.next_is(0, word)) {
            self.pass(1);
        }
    }

    /// The label at the next word, with its section, and past it; `None` when the word is no name.
    fn target(&mut self) -> Option<Target> {
        let word = self.word(0).filter(|word| word.kind == Kind::Name)?;
        let mut target = Target::at(word);
        self.pass(1);
        let section = self.word(1).filter(|word| word.kind == Kind::Name);
        if let Some(section) = section.filter(|_| self.next_is(0, "OF") || self.next_is(0, "IN")) {
            target.section = section.text.clone();
            self.pass(2);
        }
        Some(target)
    }

    fn perform(&mut self) {
        self.has_read_a_statement();
        self.pass(1);
        let is_label = |word: &Word| !AFTER_PERFORM.contains(&word.text.as_str());
        if self.word(0).is_some_and(is_label) && !self.is_a_count() {
            self.range("perform");
        }
    }

    /// `PERFORM WS-COUNT OF WS-AREA (1) TIMES`: how often, not what.
    fn is_a_count(&self) -> bool {
        let mut ahead = 1;
        while self.next_is(ahead, "OF") || self.next_is(ahead, "IN") {
            ahead += 2;
        }
        if self.word(ahead).is_some_and(|word| word.is_mark("(")) {
            let rest = self.words[self.at + ahead..].iter();
            ahead += rest.take_while(|word| !word.is_mark(")")).count() + 1;
        }
        self.next_is(ahead, "TIMES")
    }

    /// `A` or `A THRU B`.
    fn range(&mut self, verb: &str) {
        let Some(start) = self.target() else {
            return;
        };
        self.out.site(verb, &start);
        if self.next_is(0, "THRU") || self.next_is(0, "THROUGH") {
            self.pass(1);
            if let Some(end) = self.target() {
                self.out.site_through(&start, &end);
            }
        }
    }

    /// `GO TO A`, or `GO TO A B C DEPENDING ON WS-N`.
    fn go_to(&mut self) {
        self.has_read_a_statement();
        self.pass(1);
        self.pass_if(&["TO"]);
        let Some(first) = self.target() else {
            return;
        };
        self.out.site("go", &first);
        let (at, mut others) = (self.at, Vec::new());
        while !self.next_is(0, "DEPENDING") {
            self.at += usize::from(self.word(0).is_some_and(|word| word.is_mark(",")));
            match self.target() {
                Some(other) => others.push(other),
                None => break,
            }
        }
        if self.next_is(0, "DEPENDING") {
            for other in &others {
                self.out.site("go", other);
            }
        } else {
            // What follows is the next statement.
            self.at = at;
        }
    }

    /// `ALTER A TO PROCEED TO B`: `A` holds one `GO TO`, which goes to `B` from then on.
    fn alter(&mut self) {
        self.has_read_a_statement();
        self.pass(1);
        while let Some(changed) = self.target() {
            self.pass_if(&["TO"]);
            self.pass_if(&["PROCEED"]);
            self.pass_if(&["TO"]);
            let Some(new) = self.target() else {
                return;
            };
            self.out.site("alter", &changed);
            self.out.site("go", &new);
            // Another pair goes on with `TO`; anything else is the next statement.
            if self.next_is(0, "GO") || !self.next_is(1, "TO") {
                return;
            }
        }
    }

    /// `CALL 'NAME'`, or `CALL WS-NAME`, which says nothing of what it runs.
    fn call(&mut self) {
        self.has_read_a_statement();
        let is_literal = |word: &&Word| word.kind == Kind::Literal;
        // `CALL STATIC 'NAME'` names a convention first.
        let ahead = 1 + usize::from(
            self.word(2).is_some_and(|word| is_literal(&word)) && !self.is_literal(1),
        );
        let Some(name) = self.word(ahead) else {
            return self.pass(1);
        };
        let is_joined = self.word(ahead + 1).is_some_and(|word| word.is_mark("&"));
        let literal = Some(name).filter(is_literal).filter(|_| !is_joined);
        match literal.and_then(|name| program_name(&name.text)) {
            Some(text) => {
                let target = Target {
                    name: text,
                    ..Target::at(name)
                };
                // A C function answers to the name in the case that the program writes.
                let written = name.text.trim();
                if written != target.name {
                    self.values.insert(written.to_string());
                }
                self.out.site("call", &target);
            }
            None if matches!(name.kind, Kind::Name | Kind::Literal) => {
                self.out.site("call_by_value", &Target::at(name));
            }
            None => {}
        }
        // The literals that are joined can be values of their own; the name that is called is none.
        self.pass(if is_joined { ahead } else { ahead + 1 });
    }

    fn follows(&self, name: &str) -> bool {
        let before = self.at.checked_sub(1);
        before.is_some_and(|at| self.words[at].is(name))
    }

    fn is_literal(&self, ahead: usize) -> bool {
        self.word(ahead)
            .is_some_and(|word| word.kind == Kind::Literal)
    }

    fn entry(&mut self) {
        self.has_read_a_statement();
        if let Some((literal, text)) = self
            .word(1)
            .and_then(|word| Some((word, program_name(&word.text)?)))
        {
            let name = Word {
                text,
                ..literal.clone()
            };
            self.out.entry(&name);
        }
        self.pass(2);
    }

    /// `INCLUDE` copies a file, `WHENEVER` runs a label, and `CALL` a procedure that can be a COBOL program.
    pub(super) fn sql(&mut self, text: &'w [Word]) {
        let Some((verb, rest)) = text.split_first() else {
            return;
        };
        match (verb.text.as_str(), rest.first()) {
            ("INCLUDE", Some(name)) => self.out.copy(&name.text, &Default::default(), name.line),
            ("WHENEVER", _) => {
                let is_jump = |word: &Word| matches!(word.text.as_str(), "GO" | "GOTO" | "PERFORM");
                let jump = rest.iter().position(is_jump);
                let after = jump.map_or(&[][..], |at| &rest[at + 1..]);
                let label = after
                    .iter()
                    .find(|word| word.kind == Kind::Name && !word.is("TO"));
                if let Some(label) = label {
                    self.out.site("go", &Target::at(label));
                }
            }
            ("CALL", _) => {
                let is_part = |word: &&Word| word.kind == Kind::Name || word.is_mark(".");
                let name = rest.iter().take_while(is_part).last();
                self.values
                    .extend(name.and_then(|name| program_name(&name.text)));
            }
            _ => {}
        }
    }

    /// `HANDLE CONDITION NOTFND(LABEL)`, `HANDLE AID PF3(LABEL)`, `HANDLE ABEND LABEL(LABEL)`.
    pub(super) fn cics(&mut self, text: &'w [Word]) {
        let [handle, what, options @ ..] = text else {
            return;
        };
        if !handle.is("HANDLE") {
            return;
        }
        for option in options.windows(3) {
            let is_label = !what.is("ABEND") || option[0].is("LABEL");
            if is_label && option[1].is_mark("(") && option[2].kind == Kind::Name {
                self.out.site("go", &Target::at(&option[2]));
            }
        }
    }
}
