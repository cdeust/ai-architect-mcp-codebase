//! Resolve explicit source references independently of lexical rank (#646, #14).
use super::matching::{MatchMode, MAX_TOKENS, MIN_TOKEN_LEN};
use crate::graph_store::{community_of, process_names, GraphStore, SymbolMatch};
use crate::search::{SearchResult, SEARCHABLE_LABELS};
use lbug::{LogicalType, Value};

pub(super) fn clean(raw: &str) -> String {
    let token = raw.trim_start_matches(|c: char| !c.is_alphanumeric() && !"_./$".contains(c));
    let token = token.strip_prefix("./").unwrap_or(token);
    if let Some((name, _)) = token.split_once('(') {
        return format!("{name}()");
    }
    token
        .trim_end_matches(|c: char| !c.is_alphanumeric() && !"_$".contains(c))
        .to_owned()
}

fn is_path(token: &str) -> bool {
    !token.ends_with("()")
        && !token.contains("::")
        && (token.contains('/')
            || token.rsplit_once('.').is_some_and(|(stem, ext)| {
                !stem.is_empty()
                    && ext.starts_with(char::is_alphabetic)
                    && ext.chars().all(char::is_alphanumeric)
            }))
}

fn explicit(token: &str) -> bool {
    is_path(token)
        || token.contains("::")
        || token.ends_with("()")
        || token.contains('_')
        || token
            .as_bytes()
            .windows(2)
            .any(|p| p[0].is_ascii_lowercase() && p[1].is_ascii_uppercase())
}

#[derive(Default)]
pub(super) struct References {
    tokens: Vec<String>,
    words: Vec<String>,
    requests: Vec<Request>,
    paths: Vec<String>,
}

struct Request {
    token: String,
    paths: Vec<String>,
    ambiguous_scope: bool,
    mode: MatchMode,
}

impl Request {
    fn target(&self) -> &str {
        self.token.trim_end_matches("()")
    }
    fn name(&self) -> &str {
        self.target().rsplit("::").next().unwrap_or_default()
    }
    fn qualified(&self) -> Option<&str> {
        self.target().contains("::").then_some(self.target())
    }
}

fn distinct(out: &mut Vec<String>, value: &str) {
    if !out.iter().any(|s| s == value) {
        out.push(value.into());
    }
}

impl References {
    /// Scan all clauses. Do not lose a later path to an earlier prose word.
    /// On reference overflow, abstain rather than resolve a partial scope.
    pub fn scan(title: &str, description: &str) -> Self {
        let mut refs = Self::default();
        for line in title.lines().chain(description.lines()) {
            let mut clause = Vec::new();
            for raw in line.split_whitespace() {
                let quoted = raw.trim_matches(|c: char| c.is_ascii_punctuation() && c != '`');
                let verbatim = quoted.starts_with('`') && quoted.ends_with('`');
                // Whitespace before '(' also introduces prose asides.
                if !refs.add(clean(raw), verbatim, &mut clause) {
                    return Self::default();
                }
                if raw.ends_with(['.', '!', '?', ';', ',']) {
                    refs.scope(&clause);
                    clause.clear();
                }
            }
            refs.scope(&clause);
        }
        refs
    }

    /// Compatibility for Rust callers that already supply a single token group.
    pub fn from_tokens(verbatim: &[String], natural: &[String]) -> Self {
        let mut refs = Self::default();
        let mut clause = Vec::new();
        for token in verbatim.iter().chain(natural) {
            if !refs.add(token.clone(), verbatim.contains(token), &mut clause) {
                return Self::default();
            }
        }
        refs.scope(&clause);
        refs
    }

    fn add(&mut self, token: String, verbatim: bool, clause: &mut Vec<String>) -> bool {
        if !verbatim && !explicit(&token) {
            if token.len() >= MIN_TOKEN_LEN && self.words.len() < MAX_TOKENS {
                distinct(&mut self.words, &token.to_ascii_lowercase());
            }
            return true;
        }
        if token.is_empty() {
            return true;
        }
        distinct(&mut self.tokens, &token);
        if self.tokens.len() > MAX_TOKENS {
            return false;
        }
        distinct(clause, &token);
        if is_path(&token) {
            distinct(&mut self.paths, &token);
            return true;
        }
        let mode = if verbatim {
            MatchMode::Verbatim
        } else {
            MatchMode::ExactName
        };
        if let Some(req) = self.requests.iter_mut().find(|r| r.token == token) {
            if verbatim {
                req.mode = mode;
            }
        } else {
            let req = Request {
                token,
                paths: Vec::new(),
                ambiguous_scope: false,
                mode,
            };
            if !req.name().is_empty()
                && req
                    .name()
                    .chars()
                    .all(|c| c.is_alphanumeric() || "_$".contains(c))
            {
                self.requests.push(req);
            }
        }
        true
    }

    // Bind only paths in the same clause. Repeated mentions accumulate
    // alternatives, so two actual homonyms leave the request ambiguous.
    fn scope(&mut self, clause: &[String]) {
        let paths: Vec<_> = clause.iter().filter(|p| is_path(p)).collect();
        for r in &mut self.requests {
            if clause.contains(&r.token) {
                match paths.as_slice() {
                    [] => {}
                    [path] => distinct(&mut r.paths, path),
                    _ => r.ambiguous_scope = true,
                }
            }
        }
    }

    pub fn tokens(mut self) -> Vec<String> {
        self.tokens
            .extend(self.words.into_iter().take(MAX_TOKENS - self.tokens.len()));
        self.tokens
    }

    pub fn lexical(&self) -> Vec<String> {
        let mut names = Vec::new();
        for r in &self.requests {
            distinct(&mut names, r.name());
        }
        if names.is_empty() {
            self.words.clone()
        } else {
            names
        }
    }

    pub fn resolve(&self, store: &GraphStore) -> Result<Vec<(SearchResult, MatchMode)>, String> {
        let mut hits = Vec::new();
        for r in &self.requests {
            if r.qualified().is_none()
                && (r.ambiguous_scope || (r.paths.is_empty() && self.paths.len() > 1))
            {
                continue;
            }
            let paths = if r.paths.is_empty() {
                &self.paths
            } else {
                &r.paths
            };
            let scope = r.qualified().map_or(Scope::Files(paths), Scope::Qualified);
            let mut rows = Vec::new();
            for &label in SEARCHABLE_LABELS {
                rows.extend(declarations(store, label, r.name(), scope)?);
                if rows.len() > 1 {
                    break;
                }
            }
            if rows.len() > 1 {
                continue;
            }
            if r.token.ends_with("()") && r.qualified().is_none() && !paths.is_empty() {
                match call_owner(store, r.name(), paths)? {
                    CallOwner::Absent => {}
                    CallOwner::Unique(owner) if rows.is_empty() => {
                        hits.push((owner.hit(store), MatchMode::ExactName));
                        continue;
                    }
                    // More than one owner or a competing declaration must
                    // never be interpreted as absence of call evidence.
                    _ => continue,
                }
            }
            if let Some(row) = rows.pop() {
                hits.push((row.hit(store), r.mode));
            }
        }
        Ok(hits)
    }
}

struct Declaration {
    id: String,
    qn: String,
    name: String,
    label: &'static str,
}

impl Declaration {
    fn hit(self, store: &GraphStore) -> SearchResult {
        let identity = SymbolMatch::Id(&self.id);
        SearchResult {
            file_path: self.qn.split("::").next().unwrap_or_default().into(),
            qualified_name: self.qn,
            name: self.name,
            label: self.label.into(),
            // Same exact equality as search::substring::term_score.
            score: 1.0,
            community_id: community_of(store, self.label, identity).map(|c| c.id),
            process_names: process_names(store, self.label, identity),
            start_line: None,
            end_line: None,
        }
    }
}

fn strings(paths: &[String]) -> Value {
    Value::List(
        LogicalType::String,
        paths.iter().map(|s| Value::String(s.clone())).collect(),
    )
}

#[derive(Clone, Copy)]
enum Scope<'a> {
    Qualified(&'a str),
    Files(&'a [String]),
}

// Two rows suffice to disprove uniqueness. Never use a ranked top-k to
// decide whether another declaration exists outside that window.
fn declarations(
    store: &GraphStore,
    label: &'static str,
    name: &str,
    scope: Scope<'_>,
) -> Result<Vec<Declaration>, String> {
    let mut params = vec![("name", Value::String(name.into()))];
    let scope = match scope {
        Scope::Qualified(qn) => {
            params.push(("qn", Value::String(qn.into())));
            "AND n.qualified_name = $qn"
        }
        Scope::Files([]) => "",
        Scope::Files(paths) => {
            params.push(("paths", strings(paths)));
            "AND split_part(n.qualified_name, '::', 1) IN $paths"
        }
    };
    let query = format!(
        "MATCH (n:{label}) WHERE n.name = $name {scope} RETURN n.id,n.qualified_name LIMIT 2"
    );
    let rows = store.query_prepared_params(&query, params)?.rows;
    Ok(rows
        .into_iter()
        .map(|r| Declaration {
            id: r[0].clone(),
            qn: r[1].clone(),
            name: name.into(),
            label,
        })
        .collect())
}

enum CallOwner {
    Absent,
    Unique(Declaration),
    Ambiguous,
}

/// A cited call can identify a local constant containing it. Verify the
/// TypeScript call-site owner (TsConventions::call_entry) against an actual
/// declaration. This asserts neither a local API nor a resolved call edge.
fn call_owner(store: &GraphStore, name: &str, paths: &[String]) -> Result<CallOwner, String> {
    let rows = store
        .query_prepared_params(
            "MATCH (c:CallSite) WHERE c.language = 'typescript' AND c.callee_name = $name AND split_part(c.id,'::',1) IN $paths
         RETURN DISTINCT split_part(c.id,'::call@',1) LIMIT 2",
            vec![
                ("name", Value::String(name.into())),
                ("paths", strings(paths)),
            ],
        )?
        .rows;
    let qn = match rows.as_slice() {
        [] => return Ok(CallOwner::Absent),
        [row] => &row[0],
        _ => return Ok(CallOwner::Ambiguous),
    };
    let Some((_, symbol)) = qn.rsplit_once("::") else {
        return Ok(CallOwner::Ambiguous);
    };
    let owners = declarations(store, "Constant", symbol, Scope::Qualified(qn))?;
    let mut owners = owners.into_iter();
    Ok(match (owners.next(), owners.next()) {
        (Some(owner), None) => CallOwner::Unique(owner),
        _ => CallOwner::Ambiguous,
    })
}
