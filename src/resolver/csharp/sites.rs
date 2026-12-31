//! The edge of each C# call, or why it has none (ADR-0069).

use super::members::{Created, Found, Here, Value};
use super::overloads::Call;
use super::world::{MethodId, World};
use super::written::Shape;
use super::{count, Count};
use crate::ambiguity_policy::{confidence_for, resolution_label, Evidence};
use crate::graph_store::callsite_reasons as reasons;
use crate::graph_store::{call_rel_table, call_site_rel_table, GraphStore};
use crate::resolver::{extract_caller_from_callsite_id, EdgeBuffer};

/// What a call was found to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Answer {
    /// A node of the graph: its label, its id, and what led to it.
    Runs(&'static str, String, Evidence),
    /// Nothing decided: a reason of `callsite_reasons`, and its detail.
    Open(&'static str, String),
}

/// One row of the call sites.
pub(super) struct Site<'r> {
    pub(super) id: &'r str,
    pub(super) callee: &'r str,
    /// The chain of the value the call is made on.
    pub(super) on: &'r str,
    pub(super) shape: &'r str,
}

pub(super) fn resolve(
    store: &GraphStore,
    world: &World,
    buf: &mut EdgeBuffer,
) -> Result<Count, String> {
    let query = "MATCH (s:CallSite) WHERE s.language = 'csharp' \
                 RETURN s.id, s.callee_name, s.receiver_hint, s.callee_shape ORDER BY s.id";
    let rows = store.held_rows(query, Vec::new())?;
    let mut counted = Count::default();
    let mut resolved: Vec<&str> = Vec::new();
    let mut open = Vec::new();
    for row in &rows {
        let site = Site {
            id: &row[0],
            callee: &row[1],
            on: &row[2],
            shape: &row[3],
        };
        let outcome = match world.answer(&site) {
            Answer::Runs(label, target, evidence) => {
                staged(world, buf, &site, (label, &target, evidence))
            }
            Answer::Open(reason, detail) => Err((reason, detail)),
        };
        match outcome {
            Ok(()) => {
                resolved.push(site.id);
                count(&mut counted, ("Calls", site.id, site.callee), Ok(()));
            }
            Err((reason, detail)) => {
                count(
                    &mut counted,
                    ("Calls", site.id, site.callee),
                    Err(reason.to_string()),
                );
                open.push((site.id.to_string(), reason, detail));
            }
        }
    }
    store.mark_nodes_resolved("CallSite", &resolved)?;
    store.clear_callsite_reasons(&resolved)?;
    store.write_callsite_reasons(&open)?;
    Ok(counted)
}

/// Adds the edge of the caller and that of the site; `Err` when the schema has no table for the two labels.
fn staged(
    world: &World,
    buf: &mut EdgeBuffer,
    site: &Site,
    (label, target, evidence): (&str, &str, Evidence),
) -> Result<(), (&'static str, String)> {
    let caller = extract_caller_from_callsite_id(site.id);
    let caller_label = if world.functions.contains_key(&caller) {
        "Function"
    } else {
        "Method"
    };
    let table = call_rel_table(caller_label, label);
    let table =
        table.ok_or_else(|| (reasons::REASON_NOT_FOUND, format!("no_rel_table:{label}")))?;
    let (confidence, method) = (confidence_for(evidence), resolution_label(evidence));
    buf.add(&table, &caller, target, confidence, method);
    if let Some(table) = call_site_rel_table(label) {
        buf.add(table, site.id, target, confidence, method);
    }
    Ok(())
}

impl World {
    /// The method that the call `site` runs, by the rules of the language.
    pub(super) fn answer(&self, site: &Site) -> Answer {
        let here = self.here(&extract_caller_from_callsite_id(site.id));
        let shape = Shape::parse(site.shape);
        let call = Call {
            arguments: self.arguments(&here, &shape.arguments),
            generics: shape
                .generics
                .iter()
                .map(|it| self.written(&here, it))
                .collect(),
        };
        match shape.form {
            "direct" => self.outcome(
                self.direct_call(&here, site.callee, &call),
                site,
                Evidence::ReceiverBound,
            ),
            "group" => self.outcome(
                self.method_group(&here, site.callee),
                site,
                Evidence::ReceiverBound,
            ),
            "member" => {
                let value = self.value(&here, site.on);
                let found = self.member_call(&here, &value, site.callee, &call);
                self.outcome(found, site, evidence_of(site.on))
            }
            _ => match self.value(&here, site.on) {
                Value::Of(of) => {
                    self.created(self.creation(&here, &of, &call), evidence_of(site.on))
                }
                _ => open(reasons::REASON_NO_RECEIVER_TYPE),
            },
        }
    }

    /// The code of the member `caller`.
    pub(super) fn here(&self, caller: &str) -> Here {
        let mut functions = Vec::new();
        let mut within = Some(caller);
        let mut method = None;
        while let Some(at) = within.filter(|it| !self.by_node.contains_key(*it)) {
            method = method.or_else(|| self.by_method_node.get(at).copied());
            functions.push(at.to_string());
            within = at.rsplit_once("::").map(|(outer, _)| outer);
        }
        Here {
            place: self.place_around(caller),
            functions,
            method,
        }
    }

    fn outcome(&self, found: Found, site: &Site, evidence: Evidence) -> Answer {
        match found {
            Found::One(bound) => self.runs(bound.id, evidence),
            Found::Function(id) => Answer::Runs("Function", id, Evidence::SameFileUnique),
            Found::Several(all) => Answer::Open(reasons::REASON_AMBIGUOUS, all.len().to_string()),
            Found::Delegate(_) => {
                Answer::Open(reasons::REASON_INDIRECT_CALL, "delegate".to_string())
            }
            Found::Outside => {
                Answer::Open(reasons::REASON_EXTERNAL_CALLEE, "library_type".to_string())
            }
            Found::NoReceiver => open(reasons::REASON_NO_RECEIVER_TYPE),
            Found::Nothing if self.method_names.contains(site.callee) => {
                open(reasons::REASON_NOT_FOUND)
            }
            Found::Nothing => open(reasons::REASON_UNKNOWN_CALLEE),
        }
    }

    fn created(&self, created: Created, evidence: Evidence) -> Answer {
        match created {
            Created::Constructor(bound) => self.runs(bound.id, evidence),
            Created::Type(id) => {
                Answer::Runs("Struct", self.types[id].nodes[0].0.clone(), evidence)
            }
            Created::Several(all) => Answer::Open(reasons::REASON_AMBIGUOUS, all.len().to_string()),
            Created::Outside => {
                Answer::Open(reasons::REASON_EXTERNAL_CALLEE, "library_type".to_string())
            }
            Created::Unknown => open(reasons::REASON_NO_RECEIVER_TYPE),
        }
    }

    fn runs(&self, id: MethodId, evidence: Evidence) -> Answer {
        let id = &self.methods[id].id;
        // A primary constructor is written in the head of its type.
        let label = if self.by_node.contains_key(id) {
            "Struct"
        } else {
            "Method"
        };
        Answer::Runs(label, id.clone(), evidence)
    }
}

fn open(reason: &'static str) -> Answer {
    Answer::Open(reason, String::new())
}

/// What the type of the value rests on: the type around, a written type, or what another method returns.
fn evidence_of(chain: &str) -> Evidence {
    match chain {
        "this" | "base" => Evidence::ReceiverBound,
        _ if chain.contains('(') => Evidence::ReceiverReturnType,
        _ => Evidence::ReceiverLocalBinding,
    }
}
