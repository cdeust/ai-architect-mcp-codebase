//! Read the explicit source references of a text: every one of them, whatever their number (#646, #14).
//!
//! The scan reads each word once and each lookup is by hash, so its cost follows the length of the text.
use super::matching::{MatchMode, MIN_TOKEN_LEN};
use super::paths::is_path;
use crate::decisions::prd_reference::{Token, Word};
use std::collections::{HashMap, HashSet};

pub(super) fn clean(raw: &str) -> String {
    let token = raw.trim_start_matches(|c: char| !c.is_alphanumeric() && !"_./$@".contains(c));
    // `@scope/name` is a package; any other `@` is a decorator or a mention of the word after it.
    let token = if token.contains('/') {
        token
    } else {
        token.trim_start_matches('@')
    };
    let token = token.strip_prefix("./").unwrap_or(token);
    if let Some((name, _)) = token.split_once('(') {
        return format!("{name}()");
    }
    let bare = token.trim_end_matches(|c: char| !c.is_alphanumeric() && !"_$".contains(c));
    // `lib/` is a directory; without its slash it would read as a plain word.
    if token[bare.len()..].starts_with('/') && !bare.is_empty() && !bare.contains('/') {
        return format!("{bare}/");
    }
    bare.to_owned()
}

fn explicit(token: &str) -> bool {
    is_path(token)
        || token.contains('/')
        || token.contains("::")
        || token.ends_with("()")
        || token.contains('_')
        || token
            .as_bytes()
            .windows(2)
            .any(|p| p[0].is_ascii_lowercase() && p[1].is_ascii_uppercase())
}

/// Values in the order of their first mention, each once.
#[derive(Default)]
pub(super) struct Distinct {
    values: Vec<String>,
    seen: HashSet<String>,
}

impl Distinct {
    pub(super) fn add(&mut self, value: &str) {
        if self.seen.insert(value.to_owned()) {
            self.values.push(value.to_owned());
        }
    }
    pub(super) fn values(&self) -> &[String] {
        &self.values
    }
    pub(super) fn into_values(self) -> Vec<String> {
        self.values
    }
}

#[derive(Default)]
pub(super) struct References {
    /// The words of the search, in lower case.
    pub(super) words: Distinct,
    pub(super) requests: Vec<Request>,
    /// The position of each request, by its token.
    position: HashMap<String, usize>,
    pub(super) paths: Distinct,
    /// Spelled as code, but neither a name nor a path: a member access, a package, an expression.
    pub(super) unread: Distinct,
}

pub(super) struct Request {
    pub(super) token: String,
    pub(super) paths: Distinct,
    pub(super) ambiguous_scope: bool,
    pub(super) mode: MatchMode,
}

impl Request {
    fn new(token: &str, mode: MatchMode) -> Self {
        Self {
            token: token.into(),
            paths: Distinct::default(),
            ambiguous_scope: false,
            mode,
        }
    }
    fn target(&self) -> &str {
        self.token.trim_end_matches("()")
    }
    pub(super) fn name(&self) -> &str {
        self.target().rsplit("::").next().unwrap_or_default()
    }
    pub(super) fn qualified(&self) -> Option<&str> {
        self.target().contains("::").then_some(self.target())
    }
    pub(super) fn is_call(&self) -> bool {
        self.token.ends_with("()")
    }
    fn is_name(&self) -> bool {
        let name = self.name();
        !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || "_$".contains(c))
    }
}

impl References {
    /// Scan all clauses. Do not lose a later path to an earlier prose word.
    pub fn scan(title: &str, description: &str) -> Result<Self, String> {
        let mut refs = Self::default();
        for line in title.lines().chain(description.lines()) {
            let mut clause = Distinct::default();
            for raw in line.split_whitespace() {
                let quoted = raw.trim_matches(|c: char| c.is_ascii_punctuation() && c != '`');
                let verbatim = quoted.starts_with('`') && quoted.ends_with('`');
                // Whitespace before '(' also introduces prose asides.
                refs.add(&clean(raw), verbatim, &mut clause)?;
                if raw.ends_with(['.', '!', '?', ';', ',']) {
                    refs.scope(&std::mem::take(&mut clause));
                }
            }
            refs.scope(&clause);
        }
        Ok(refs)
    }

    fn add(&mut self, token: &str, verbatim: bool, clause: &mut Distinct) -> Result<(), String> {
        let mode = if verbatim {
            MatchMode::Verbatim
        } else {
            MatchMode::ExactName
        };
        let request = Request::new(token, mode);
        let read = Token {
            verbatim,
            explicit: explicit(token),
            is_long_enough: token.len() >= MIN_TOKEN_LEN,
            is_empty: token.is_empty(),
            is_a_path: is_path(token),
            is_a_name: request.is_name(),
        };
        match read.decide()? {
            Word::Skipped => {}
            Word::Plain => self.words.add(&token.to_ascii_lowercase()),
            Word::Path => {
                clause.add(token);
                self.paths.add(token);
            }
            Word::Name => {
                clause.add(token);
                self.cite(request)?;
            }
            Word::NotAName => self.unread.add(token),
        }
        Ok(())
    }

    /// Each name once, with the best evidence of all its mentions.
    fn cite(&mut self, request: Request) -> Result<(), String> {
        if let Some(&at) = self.position.get(&request.token) {
            return self.requests[at].mode.raise(request.mode);
        }
        self.position
            .insert(request.token.clone(), self.requests.len());
        self.requests.push(request);
        Ok(())
    }

    // Bind only paths in the same clause. Repeated mentions accumulate
    // alternatives, so two actual homonyms leave the request ambiguous.
    fn scope(&mut self, clause: &Distinct) {
        let mut paths = clause.values().iter().filter(|p| is_path(p));
        let (Some(path), other) = (paths.next(), paths.next()) else {
            return;
        };
        for token in clause.values() {
            let Some(&at) = self.position.get(token) else {
                continue;
            };
            match other {
                None => self.requests[at].paths.add(path),
                Some(_) => self.requests[at].ambiguous_scope = true,
            }
        }
    }

    /// The names the text cites, or its words when it cites none.
    pub fn lexical(self) -> Vec<String> {
        if self.requests.is_empty() {
            return self.words.into_values();
        }
        let mut names = Distinct::default();
        for r in &self.requests {
            names.add(r.name());
        }
        names.into_values()
    }
}
