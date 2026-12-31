//! The replacements that `COPY ... REPLACING` and `REPLACE` ask for (ADR-0070).
//!
//! source: ISO/IEC 1989:2014, COPY and REPLACE statements: the first operand that matches wins, text words are
//! compared without case, and `LEADING` and `TRAILING` replace a part of a word.

use super::words::{Kind, Word, LONGEST_NAME};

/// How many rules of one statement are kept. source: the longest statement of the tuning corpus has 3 (ADR-0070); the
/// bound keeps the time of a file that is no program in proportion to its size.
const MOST_RULES: usize = 256;
/// How many words a file may have once replaced, for the same reason: twice as many as `MAX_PARSE_BYTES` can hold.
const MOST_WORDS: usize = 1_048_576;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Whole,
    Leading,
    Trailing,
}

#[derive(Debug, Clone)]
pub(super) struct Rule {
    part: Part,
    from: Vec<Word>,
    to: Vec<Word>,
}

/// The rules that start at `at`, and where the words after them start.
pub(super) fn rules_at(words: &[Word], mut at: usize) -> (Vec<Rule>, usize) {
    let mut rules = Vec::new();
    while let Some(word) = words.get(at).filter(|word| word.kind != Kind::Period) {
        let part = match word.text.as_str() {
            "LEADING" => Part::Leading,
            "TRAILING" => Part::Trailing,
            _ => Part::Whole,
        };
        let (from, by) = operand(words, at + usize::from(part != Part::Whole));
        if !words.get(by).is_some_and(|word| word.is("BY")) {
            break;
        }
        let (to, next) = operand(words, by + 1);
        if rules.len() < MOST_RULES && !from.is_empty() {
            rules.push(Rule { part, from, to });
        }
        at = next;
        while words.get(at).is_some_and(|word| word.is_mark(",")) {
            at += 1;
        }
    }
    (rules, at)
}

/// One operand: a pseudo-text, or a name with its qualifiers and subscripts, or one word.
fn operand(words: &[Word], at: usize) -> (Vec<Word>, usize) {
    let Some(first) = words.get(at) else {
        return (Vec::new(), at);
    };
    if first.kind == Kind::Fence {
        let inside = words[at + 1..]
            .iter()
            .take_while(|word| word.kind != Kind::Fence);
        let end = at + 1 + inside.count();
        return (words[at + 1..end].to_vec(), end + 1);
    }
    let mut end = at + 1;
    if first.kind == Kind::Name {
        while words
            .get(end)
            .is_some_and(|word| word.is("OF") || word.is("IN"))
        {
            end += 2;
        }
        if words.get(end).is_some_and(|word| word.is_mark("(")) {
            let inside = words[end..].iter().take_while(|word| !word.is_mark(")"));
            end += inside.count() + 1;
        }
    }
    let end = end.min(words.len());
    (words[at..end].to_vec(), end)
}

/// The words of a file once its `REPLACE` statements are applied, without the statements.
pub(super) fn replaced(words: Vec<Word>) -> Vec<Word> {
    if !words.iter().any(|word| word.is("REPLACE")) {
        return words;
    }
    let mut out: Vec<Word> = Vec::with_capacity(words.len());
    let mut rules = Vec::new();
    let mut at = 0;
    while at < words.len() {
        if let Some((ordered, next)) = replace_statement(&words, at) {
            rules = ordered;
            at = next;
            continue;
        }
        at += match rules.iter().find_map(|rule| rule.applied(&words[at..])) {
            Some((text, used)) if out.len() + text.len() <= MOST_WORDS => {
                out.extend(text);
                used
            }
            _ => {
                out.push(words[at].clone());
                1
            }
        };
    }
    out
}

/// The rules of the `REPLACE` statement at `at`, and where the words after it start.
fn replace_statement(words: &[Word], at: usize) -> Option<(Vec<Rule>, usize)> {
    let next = words.get(at + 1).filter(|_| words[at].is("REPLACE"))?;
    let (rules, end) = match next.text.as_str() {
        "OFF" => (Vec::new(), at + 2),
        "==" | "LEADING" | "TRAILING" => rules_at(words, at + 1),
        _ => return None,
    };
    let period = usize::from(words.get(end).is_some_and(|word| word.kind == Kind::Period));
    Some((rules, end + period))
}

impl Rule {
    /// The words that stand for the start of `words`, and how many of these they replace.
    fn applied(&self, words: &[Word]) -> Option<(Vec<Word>, usize)> {
        let first = words.first()?;
        let same = |(a, b): (&Word, &Word)| a.kind == b.kind && a.text == b.text;
        let is_whole = self.part == Part::Whole && words.len() >= self.from.len();
        if is_whole && words.iter().zip(&self.from).all(same) {
            let here = |word: &Word| Word {
                line: first.line,
                column: first.column,
                ..word.clone()
            };
            return Some((self.to.iter().map(here).collect(), self.from.len()));
        }
        if first.kind != Kind::Name {
            return None;
        }
        let text = self.of_names()?.renamed(&first.text)?;
        let renamed = Word {
            text,
            ..first.clone()
        };
        Some((vec![renamed], 1))
    }

    /// The rule as far as it can change a name; `None` when it replaces several words.
    fn of_names(&self) -> Option<NameRule> {
        let word = |words: &[Word]| match words {
            [] => Some(String::new()),
            [one] if one.kind == Kind::Name => Some(one.text.clone()),
            // The end of a name is no name: `TRAILING ==-OLD==`.
            [dash, end] if dash.is_mark("-") && end.kind == Kind::Name => {
                Some(format!("-{}", end.text))
            }
            _ => None,
        };
        let from = word(&self.from).filter(|from| !from.is_empty())?;
        let to = word(&self.to)?;
        Some(NameRule {
            part: self.part,
            from,
            to,
        })
    }
}

/// What a rule does to one name.
#[derive(Debug, Clone, PartialEq, Eq)]
struct NameRule {
    part: Part,
    from: String,
    to: String,
}

impl NameRule {
    fn renamed(&self, name: &str) -> Option<String> {
        let (from, to) = (self.from.as_str(), self.to.as_str());
        // `:TAG:` stands between two colons, which makes it a word of its own in `:TAG:-NAME`.
        let is_tag = from.len() > 2 && from.starts_with(':') && from.ends_with(':');
        let changed = match self.part {
            Part::Whole if name == from => to.to_string(),
            Part::Whole if is_tag && name.contains(from) => name.replace(from, to),
            Part::Whole => return None,
            Part::Leading => format!("{to}{}", name.strip_prefix(from)?),
            Part::Trailing => format!("{}{to}", name.strip_suffix(from)?),
        };
        (changed.len() <= LONGEST_NAME).then_some(changed)
    }
}

/// What the `REPLACING` of a `COPY` does to the names of the copied file, written on the `Import` node by the reader
/// and read by the resolver: `:TAG:=WS; leading OLD=NEW`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct NameRules(Vec<NameRule>);

impl NameRules {
    pub(super) fn of(rules: &[Rule]) -> Self {
        Self(rules.iter().filter_map(Rule::of_names).collect())
    }

    pub(crate) fn read(text: &str) -> Self {
        let rules = text.split("; ").filter_map(|rule| {
            let (from, to) = rule.split_once('=')?;
            let (part, from) = match from.split_once(' ') {
                Some(("leading", from)) => (Part::Leading, from),
                Some(("trailing", from)) => (Part::Trailing, from),
                _ => (Part::Whole, from),
            };
            Some(NameRule {
                part,
                from: from.to_string(),
                to: to.to_string(),
            })
        });
        Self(rules.collect())
    }

    pub(crate) fn renamed(&self, name: &str) -> String {
        let renamed = self.0.iter().find_map(|rule| rule.renamed(name));
        renamed.unwrap_or_else(|| name.to_string())
    }
}

impl std::fmt::Display for NameRules {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (index, rule) in self.0.iter().enumerate() {
            let before = if index > 0 { "; " } else { "" };
            let part = match rule.part {
                Part::Whole => "",
                Part::Leading => "leading ",
                Part::Trailing => "trailing ",
            };
            write!(f, "{before}{part}{}={}", rule.from, rule.to)?;
        }
        Ok(())
    }
}
