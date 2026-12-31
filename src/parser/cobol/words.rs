//! From the lines of a COBOL file to its words (ADR-0070): the reference format, comments, continued lines, literals.
//!
//! source: ISO/IEC 1989:2014, reference format and lexical elements; IBM Enterprise COBOL for z/OS 6.4
//! Language Reference, "Reference format" (columns 1-6 sequence, 7 indicator, 8-11 Area A, 12-72 Area B).

/// What a word is. A name also stands for a verb, a reserved word or a number: the reader decides by its place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Name,
    Literal,
    /// A literal that no quote closes.
    OpenLiteral,
    Period,
    /// The `==` around a pseudo-text.
    Fence,
    Mark,
}

#[derive(Debug, Clone)]
pub(super) struct Word {
    pub(super) kind: Kind,
    /// Upper case for a name, since COBOL names have no case; the content for a literal.
    pub(super) text: String,
    /// From 1.
    pub(super) line: u32,
    /// From 0.
    pub(super) column: u32,
}

impl Word {
    pub(super) fn is(&self, name: &str) -> bool {
        self.kind == Kind::Name && self.text == name
    }

    pub(super) fn is_mark(&self, mark: &str) -> bool {
        self.kind == Kind::Mark && self.text == mark
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    Fixed,
    Free,
}

/// The first column of the text of a fixed line, and the one after its last. The columns after are for a label.
const TEXT_START: usize = 7;
const TEXT_END: usize = 72;
const INDICATOR: usize = 6;
/// A longer run of letters is no name. source: `word-length` of GnuCOBOL: 31 in cobol2014.conf, 63 in default.conf; the
/// bound keeps the ids of a file that is no program in proportion to its size.
pub(super) const LONGEST_NAME: usize = 255;
const TAB_STOP: usize = 8;

/// The words of a file, in order.
pub(super) fn words_of(source: &str) -> Vec<Word> {
    let mut form = written_form(source);
    let mut reading = Reading::default();
    for (index, raw) in source.lines().enumerate() {
        let line = expanded(raw.trim_end_matches(['\r', '\u{1a}']));
        if let Some(ordered) = ordered_form(&line) {
            form = ordered;
            continue;
        }
        if is_directive(&line) || (reading.words.is_empty() && is_compiler_options(&line)) {
            continue;
        }
        reading.line = index as u32 + 1;
        match form {
            Form::Free => reading.free_line(&line),
            Form::Fixed => reading.fixed_line(&line),
        }
    }
    reading.words
}

fn expanded(raw: &str) -> Vec<char> {
    let mut line = Vec::with_capacity(raw.len());
    for c in raw.chars() {
        match c {
            '\t' => line.resize((line.len() / TAB_STOP + 1) * TAB_STOP, ' '),
            other => line.push(other),
        }
    }
    line
}

/// The format that nothing but the lines tells. A file is in the fixed one when at least four lines of five have an
/// indicator in column 7 and no word of the program before it: the first words of a free line stand there.
fn written_form(source: &str) -> Form {
    let lines = source.lines().map(expanded);
    let written = lines.filter(|line| line.iter().any(|c| !c.is_whitespace()));
    let (mut all, mut fixed) = (0, 0);
    for line in written {
        all += 1;
        fixed += usize::from(looks_fixed(&line));
    }
    if fixed * 5 >= all * 4 {
        Form::Fixed
    } else {
        Form::Free
    }
}

fn looks_fixed(line: &[char]) -> bool {
    let Some(indicator) = line.get(INDICATOR) else {
        return line.iter().all(|c| c.is_whitespace() || c.is_ascii_digit());
    };
    if !matches!(indicator, ' ' | '*' | '-' | '/' | '$' | 'D' | 'd') {
        return false;
    }
    let area: String = line[..INDICATOR].iter().collect();
    // A number of a line fills the columns from the first one. What starts after a blank is the text of a free line.
    if area.starts_with(' ') && !area.trim().is_empty() {
        return false;
    }
    let letters = area.chars().take_while(char::is_ascii_alphabetic).count();
    let is_word = letters >= 3
        && area
            .chars()
            .nth(letters)
            .is_none_or(|c| c == '.' || c == ' ');
    let is_text = is_word && *indicator != '*';
    !(is_text || area.starts_with("*>"))
}

/// `>>SOURCE FORMAT IS FREE` and `$SET SOURCEFORMAT"FREE"`.
fn ordered_form(line: &[char]) -> Option<Form> {
    if !is_directive(line) {
        return None;
    }
    let text: String = line.iter().collect::<String>().to_ascii_uppercase();
    if !text.contains("SOURCE") {
        return None;
    }
    if text.contains("FREE") {
        return Some(Form::Free);
    }
    text.contains("FIXED").then_some(Form::Fixed)
}

/// A line for the compiler: `>>` anywhere, `$` in the indicator column or before.
fn is_directive(line: &[char]) -> bool {
    let Some(start) = line.iter().position(|c| !c.is_whitespace()) else {
        return false;
    };
    let text = &line[start..];
    let numbered = line.get(INDICATOR..).unwrap_or(&[]);
    text.starts_with(&['>', '>'])
        || numbered.starts_with(&['>', '>'])
        || numbered.starts_with(&['$'])
        || (text.starts_with(&['$']) && start <= INDICATOR)
}

/// The `CBL` and `PROCESS` lines that stand before a program.
fn is_compiler_options(line: &[char]) -> bool {
    let text: String = line.iter().collect();
    let first = text.split_whitespace().next().unwrap_or("");
    first.eq_ignore_ascii_case("CBL") || first.eq_ignore_ascii_case("PROCESS")
}

#[derive(Default)]
struct Reading {
    words: Vec<Word>,
    line: u32,
}

/// The text of one line.
struct Text<'a> {
    chars: &'a [char],
    /// The column of the first character.
    from: usize,
}

impl Reading {
    fn free_line(&mut self, line: &[char]) {
        let start = line.iter().position(|c| !c.is_whitespace());
        if start.is_some_and(|at| line[at] != '*') {
            let text = Text {
                chars: line,
                from: 0,
            };
            self.scan(&text, 0);
        }
    }

    fn fixed_line(&mut self, line: &[char]) {
        // Librarian writes its own copy statement in the sequence area.
        if line.starts_with(&['-', 'I', 'N', 'C', ' ']) {
            let text = Text {
                chars: line,
                from: 0,
            };
            return self.scan(&text, 0);
        }
        let Some(indicator) = line.get(INDICATOR) else {
            return;
        };
        // `D` marks a line that a compiler leaves out unless it is told to debug.
        if matches!(indicator, '*' | '/' | 'D' | 'd') {
            return;
        }
        let end = line.len().min(TEXT_END);
        let text = Text {
            chars: line.get(TEXT_START..end).unwrap_or(&[]),
            from: TEXT_START,
        };
        let start = match indicator {
            '-' => self.continued(&text),
            _ => 0,
        };
        self.scan(&text, start);
    }

    /// Joins the start of a continued line to the last word, and says where the rest of the line starts.
    fn continued(&mut self, text: &Text) -> usize {
        let blank = text.chars.iter().take_while(|c| c.is_whitespace()).count();
        let rest = &text.chars[blank..];
        let Some(last) = self.words.last_mut() else {
            return 0;
        };
        match last.kind {
            Kind::OpenLiteral => {
                let quote = rest.first().copied().filter(|c| is_quote(*c));
                let start = usize::from(quote.is_some());
                let (content, used, is_closed) = literal(&rest[start..], quote.unwrap_or('\''));
                last.text.push_str(&content);
                if is_closed {
                    last.kind = Kind::Literal;
                }
                blank + start + used
            }
            Kind::Name => {
                let length = name_length(rest);
                if last.text.len() + length <= LONGEST_NAME {
                    let part: String = rest[..length].iter().collect();
                    last.text.push_str(&part.to_uppercase());
                }
                blank + length
            }
            _ => 0,
        }
    }

    fn scan(&mut self, text: &Text, start: usize) {
        let mut at = start;
        while let Some(&c) = text.chars.get(at) {
            let rest = &text.chars[at..];
            if c.is_whitespace() {
                at += 1;
                continue;
            }
            // The second one is a comment of the SQL between `EXEC SQL` and `END-EXEC`.
            if rest.starts_with(&['*', '>']) || rest.starts_with(&['-', '-', ' ']) {
                return;
            }
            let (kind, word, length) = next_word(rest);
            let column = text.from + at;
            self.words.push(Word {
                kind,
                text: word,
                line: self.line,
                column: column as u32,
            });
            at += length;
        }
    }
}

/// The word that starts `rest`, and how many characters it takes. `rest` is not empty.
fn next_word(rest: &[char]) -> (Kind, String, usize) {
    let c = rest[0];
    if is_quote(c) {
        return quoted(&rest[1..], c, 1);
    }
    if rest.starts_with(&['=', '=']) {
        return (Kind::Fence, "==".to_string(), 2);
    }
    // Panvalet and Librarian write their own copy statement.
    let head: String = rest.iter().take("++INCLUDE".len()).collect();
    let mut copies = ["++INCLUDE", "-INC "].into_iter();
    if let Some(copy) = copies.find(|copy| starts_with(&head, copy)) {
        return (Kind::Name, "COPY".to_string(), copy.trim_end().len());
    }
    let length = name_length(rest);
    if length == 0 || length > LONGEST_NAME {
        let ends = rest.get(1).is_none_or(|next| next.is_whitespace());
        let kind = if c == '.' && ends {
            Kind::Period
        } else {
            Kind::Mark
        };
        return (kind, c.to_string(), length.max(1));
    }
    let name: String = rest[..length].iter().collect::<String>().to_uppercase();
    // `X'0D'`, `N"..."` and `Z'NAME'`: one literal, with its prefix.
    if let Some(&quote) = rest.get(length).filter(|c| is_quote(**c)) {
        if matches!(
            name.as_str(),
            "X" | "N" | "Z" | "G" | "B" | "H" | "U" | "BX" | "NX" | "UX"
        ) {
            let (kind, content, used) = quoted(&rest[length + 1..], quote, length + 1);
            // The digits of a coded literal are no name.
            let content = if name == "Z" {
                content
            } else {
                format!("{name}'{content}")
            };
            return (kind, content, used);
        }
    }
    (Kind::Name, name, length)
}

fn starts_with(text: &str, start: &str) -> bool {
    let head = text.get(..start.len());
    head.is_some_and(|head| head.eq_ignore_ascii_case(start))
}

fn quoted(after: &[char], quote: char, before: usize) -> (Kind, String, usize) {
    let (content, used, is_closed) = literal(after, quote);
    let kind = if is_closed {
        Kind::Literal
    } else {
        Kind::OpenLiteral
    };
    (kind, content, before + used)
}

/// The content of a literal up to its quote, how many characters it takes with the quote, and whether it has one. A
/// quote written twice stands for itself.
fn literal(after: &[char], quote: char) -> (String, usize, bool) {
    let mut content = String::new();
    let mut at = 0;
    while let Some(&c) = after.get(at) {
        at += 1;
        if c == quote {
            if after.get(at) != Some(&quote) {
                return (content, at, true);
            }
            at += 1;
        }
        content.push(c);
    }
    (content, at, false)
}

fn is_quote(c: char) -> bool {
    c == '\'' || c == '"'
}

fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '$' | '#' | '@' | '\u{fffd}')
}

/// How many characters of `rest` make one name or one number: `WS-TOTAL`, `1000-INIT`, `12.5`, `:TAG:-NAME`.
fn name_length(rest: &[char]) -> usize {
    let mut at = 0;
    while let Some(&c) = rest.get(at) {
        let next = rest.get(at + 1).copied();
        let goes_on = match c {
            '-' => at > 0,
            '.' | ',' => {
                let is_number = rest[..at].iter().all(char::is_ascii_digit);
                at > 0 && is_number && next.is_some_and(|c| c.is_ascii_digit())
            }
            ':' => match tag_length(&rest[at..]) {
                0 => return at,
                tag => {
                    at += tag;
                    continue;
                }
            },
            other => is_name_char(other),
        };
        if !goes_on {
            break;
        }
        at += 1;
    }
    at
}

/// The length of `:TAG:`, the usual placeholder of a copy text; 0 when the colon starts none.
fn tag_length(rest: &[char]) -> usize {
    let inside = rest[1..]
        .iter()
        .take_while(|c| is_name_char(**c) || **c == '-');
    let inside = inside.count();
    match rest.get(inside + 1) {
        Some(':') if inside > 0 => inside + 2,
        _ => 0,
    }
}
