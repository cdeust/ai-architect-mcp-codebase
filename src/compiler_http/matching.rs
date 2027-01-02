//! Resolve the two candidate sets, then render the matched evidence.
use super::inputs::JavaRoutes;
use super::{
    candidates::{self, ClientKey, HandlerKey},
    indexed_blob, route, scoped, span, AngularRow, CandidateReads, Expected, FileManifest,
    GraphStore, JavaRow, Match, Refusal,
};
use std::collections::{BTreeMap, BTreeSet};

struct PendingMatch<'a> {
    fact: AngularRow,
    client: ClientKey,
    handler: Option<(HandlerKey, &'a JavaRow)>,
}

pub(super) struct PreparedMatches<'a> {
    pending: Vec<PendingMatch<'a>>,
    requested_handlers: BTreeSet<HandlerKey>,
}

pub(super) fn prepare<'a>(
    rows: Vec<AngularRow>,
    java: &'a JavaRoutes,
    manifest: &FileManifest,
    expected: Expected<'_>,
) -> Result<PreparedMatches<'a>, Refusal> {
    let mut seen = BTreeSet::new();
    let mut pending = Vec::new();
    let mut requested_handlers = BTreeSet::new();
    for fact in rows {
        let client = client_key(&fact, &mut seen, manifest, expected)?;
        let route = (fact.verb, fact.path.clone());
        let handler = java.get(&route).map(|(file, row)| {
            let handler = handler_key(file, row);
            requested_handlers.insert(handler.clone());
            (handler, row)
        });
        pending.push(PendingMatch {
            fact,
            client,
            handler,
        });
    }
    Ok(PreparedMatches {
        pending,
        requested_handlers,
    })
}

fn client_key(
    fact: &AngularRow,
    seen: &mut BTreeSet<(String, u64, u64)>,
    manifest: &FileManifest,
    expected: Expected<'_>,
) -> Result<ClientKey, Refusal> {
    let site = &fact.site;
    if !scoped(&site.blob.file, expected.frontend) {
        return Err(Refusal::OutsideScope);
    }
    if site.line == 0
        || !route(&fact.path)
        || !seen.insert((site.blob.file.clone(), site.start, site.end))
    {
        return Err(Refusal::InvalidDocument);
    }
    let size = indexed_blob(manifest, &site.blob.file, &site.blob.sha256)?;
    span(site.start, site.end, size)?;
    let signatures = fact
        .evidence
        .iter()
        .filter(|e| e.kind == "http-client-signature")
        .count();
    if signatures != 1 {
        return Err(Refusal::WrongInput);
    }
    for e in &fact.evidence {
        let b = &e.blob;
        if e.kind == "http-client-signature" {
            if !scoped(&b.file, "node_modules/@angular/common")
                || b.sha256 != expected.http_declaration_sha256
            {
                return Err(Refusal::WrongInput);
            }
        } else {
            indexed_blob(manifest, &b.file, &b.sha256)?;
        }
    }
    Ok(ClientKey {
        file: site.blob.file.clone(),
        line: site.line,
        start: site.start,
        end: site.end,
    })
}

fn handler_key(file: &str, java: &JavaRow) -> HandlerKey {
    HandlerKey {
        file: file.to_owned(),
        owner: java.owner.rsplit_once('.').map_or_else(
            || format!(":{}", java.owner),
            |(package, name)| format!("{}:{name}", crate::parser::java_package_key(package)),
        ),
        method: java.method.clone(),
        start_line: java.start_line,
        end_line: java.end_line,
    }
}

impl PreparedMatches<'_> {
    pub(super) fn resolve(
        self,
        graph: &GraphStore,
    ) -> Result<(Vec<Match>, CandidateReads), Refusal> {
        let mut metrics = CandidateReads::default();
        let client_ids = candidates::clients(
            graph,
            self.pending
                .iter()
                .map(|item| item.client.clone())
                .collect(),
            &mut metrics,
        )?;
        let handler_ids = candidates::handlers(graph, self.requested_handlers, &mut metrics)?;
        Ok((render(self.pending, &client_ids, &handler_ids)?, metrics))
    }
}

fn render(
    pending: Vec<PendingMatch<'_>>,
    client_ids: &BTreeMap<ClientKey, String>,
    handler_ids: &BTreeMap<HandlerKey, String>,
) -> Result<Vec<Match>, Refusal> {
    let mut matches = Vec::new();
    for PendingMatch {
        fact,
        client,
        handler: selected,
    } in pending
    {
        let Some((handler, java)) = selected else {
            continue;
        };
        matches.push(Match {
            client_id: client_ids.get(&client).ok_or(Refusal::MissingNode)?.clone(),
            handler_id: handler_ids
                .get(&handler)
                .ok_or(Refusal::MissingNode)?
                .clone(),
            client_line: client.line,
            handler_start_line: java.start_line,
            verb: fact.verb,
            path: fact.path,
            client_utf8: [client.start, client.end],
            handler_utf8: [java.utf8_start, java.utf8_end_exclusive],
            javac_error_count: java.javac_error_count,
        });
    }
    // A total order: the answer goes out in pages.
    matches.sort_by(|a, b| (&a.client_id, &a.handler_id).cmp(&(&b.client_id, &b.handler_id)));
    Ok(matches)
}
