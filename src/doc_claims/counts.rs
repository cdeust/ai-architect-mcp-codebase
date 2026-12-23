// doc_claims::counts: "N tests", "N proof harnesses", "an enum of N variants".
//
// Test and proof counts. The graph holds every `#[test]` / `#[kani::proof]`
// function its parser saw (`Function.entry_kind`, issue #354): a LOWER bound,
// since macro output is not parsed. So a claim above the graph's count is
// `not_verifiable`, never `contradicted`. A claim is `contradicted` only when
// the declarations the harness certainly compiles and runs (the compiled
// floor) already outnumber it, and `supported` only when the floor reaches
// the claim (for "exactly N", every declaration is in the floor and there are
// N): a declaration the build may drop supports nothing. A declaration enters
// the floor when:
//   - its file is reached by a target the harness runs (`File.target_context`):
//     `cargo test` runs the tests of lib, bin and test targets, and only builds
//     examples and benches, whose `test` setting defaults to false; `cargo kani`
//     verifies the harnesses of the package's lib and bin targets, including the
//     modules only `cfg(kani)` declares (`proof`, issue #423).
//     source: The Cargo Book, "Cargo Targets" (the `test` field) and
//     "cargo test" (target selection); Kani reference, "Usage" (`cargo kani`).
//   - no `#[cfg]` other than the harness's own option (`test`, `kani`) reaches
//     it, read from the source (`parser::rust_item_gates`), nor a `cfg_attr`;
//   - it is not nested in another function (such a `#[test]` is never run,
//     rustc lint `unnameable_test_items`).
// Anything the floor cannot decide leaves it, which only ever makes a
// contradiction harder to reach.
//
// Enum variants. A parsed enum's variants are all in its declaration, so the
// count is complete once the source agrees with the graph; a variant under its
// own `#[cfg]` makes the count depend on the build, and only a claim outside
// [ungated, declared] is then contradicted. Only Rust enums are read from the
// source; another language's count can only be `supported`.
//
// These rules are not here: `rattle/doc_claims` proves them for every number, and
// this module reads what each of them asks for.

use std::collections::BTreeMap;
use std::rc::Rc;

use serde_json::{json, Value};

use super::graph::{file_of, labels_of, Entry, FileNode, Graph};
use super::repo_files::RepoFiles;
use super::symbols::{absent, name_of, query_failed, unnamed, Candidate};
use super::{graph_evidence, repo_evidence, Claim, Outcome};
use crate::decisions::doc_claims::{Compiled, File, Function, Ruling, Shape, Subject, Total};
use crate::graph_store::cypher_str;
use crate::parser::rust_item_gates::FunctionGate;

/// What a count of harness entry points counts, and what compiles them.
pub(super) struct Harness {
    entry_kind: &'static str,
    /// The `cfg` option the harness sets (`cargo test`: `test`; Kani: `kani`).
    option: &'static str,
    /// The `File.target_context` values whose targets the harness runs.
    contexts: &'static [&'static str],
}

pub(super) const TESTS: Harness = Harness {
    entry_kind: "test",
    option: "test",
    contexts: &["production", "test"],
};

pub(super) const PROOFS: Harness = Harness {
    entry_kind: "proof",
    option: "kani",
    contexts: &["production", "proof"],
};

/// The number that a claim states: exactly `number`, or at least as many.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Claimed {
    at_least: bool,
    number: u64,
}

fn parse_expected(raw: &str) -> Option<Claimed> {
    let raw = raw.trim();
    let least = raw.strip_prefix(">=");
    let number = least.unwrap_or(raw).trim().parse().ok()?;
    Some(Claimed {
        at_least: least.is_some(),
        number,
    })
}

fn bad_expected(raw: &str) -> Outcome {
    Outcome::not_verifiable(
        format!(
            "expected_not_a_count: '{raw}'; write \"N\" for exactly N or \">=N\" for at least N"
        ),
        Vec::new(),
    )
}

/// The id prefix a count scope names: the whole graph for `""` or `"."`, a
/// directory for a path ending in `/`, else one file.
fn scope_prefix(subject: &str) -> Option<String> {
    let s = subject.trim().trim_start_matches("./");
    match s {
        "" | "." => None,
        dir if dir.ends_with('/') => Some(dir.to_string()),
        file => Some(format!("{file}::")),
    }
}

pub(super) fn entry_count(
    graph: &Graph,
    files: &mut RepoFiles,
    claim: &Claim,
    harness: Harness,
) -> Result<Outcome, String> {
    let Some(claimed) = parse_expected(&claim.expected) else {
        return Ok(bad_expected(&claim.expected));
    };
    let prefix = scope_prefix(&claim.subject);
    let scope = prefix
        .as_ref()
        .map(|p| format!(" AND f.id STARTS WITH {}", cypher_str(p)))
        .unwrap_or_default();
    let query = format!(
        "MATCH (f:Function) WHERE f.entry_kind = {}{scope} RETURN f.id, coalesce(f.start_line, 0) \
         ORDER BY f.id",
        cypher_str(harness.entry_kind)
    );
    let entries = graph.entries(harness.entry_kind, &prefix.unwrap_or_default());
    let entries = match entries {
        Ok(entries) => entries,
        Err(e) => return Ok(query_failed(&e, Vec::new())),
    };
    let declared = entries.len() as u64;
    let (floor, excluded) = compiled_floor(graph, files, entries, &harness)?;
    let ids: Vec<&String> = entries.iter().map(|(id, _)| id).collect();
    let evidence = vec![
        graph_evidence(&query, json!({ "declared": declared, "ids": ids })),
        json!({
            "source": "graph+repository",
            "compiled_floor": floor,
            "left_out_of_floor": excluded,
            "epistemic": "lower-bound: the graph misses declarations its parser cannot see",
        }),
    ];
    let (ruling, reason) = rule_on_count(claimed, declared, floor)?;
    Ok(Outcome::of(ruling, reason, evidence))
}

/// What a claimed count gets, if `declared` are in the graph and `floor` of
/// them surely run.
fn rule_on_count(
    Claimed { at_least, number }: Claimed,
    declared: u64,
    floor: u64,
) -> Result<(Ruling, Option<String>), String> {
    let total = Total {
        at_least,
        below_surely_run: floor > number,
        above_surely_run: number > floor,
        below_declared: declared > number,
        above_declared: number > declared,
    };
    let ruling = total.decide()?;
    let range = format!("declared {declared}, compiled floor {floor}, claimed {number}");
    let reason = match ruling {
        Ruling::Supported => None,
        Ruling::Contradicted => Some(format!("floor_exceeds_claim: {range}")),
        Ruling::MoreMayExist => Some(format!(
            "lower_bound: {range}; more may exist than the graph holds"
        )),
        _ => Some(format!(
            "build_dependent: {range}; it depends on what the build compiles"
        )),
    };
    Ok((ruling, reason))
}

/// The count of `entries` the harness certainly compiles and runs, and why each
/// other one was left out.
fn compiled_floor(
    graph: &Graph,
    files: &mut RepoFiles,
    entries: &[Entry],
    harness: &Harness,
) -> Result<(u64, BTreeMap<String, u64>), String> {
    let mut by_file: BTreeMap<&str, Vec<u64>> = BTreeMap::new();
    for (id, line) in entries {
        by_file.entry(file_of(id)).or_default().push(*line);
    }
    let mut floor = 0;
    let mut excluded: BTreeMap<String, u64> = BTreeMap::new();
    for (path, lines) in by_file {
        let build = Build::read(graph, files, path, harness);
        let of_file = build.cells.decide()?;
        for line in lines {
            let (answer, detail) = match of_file {
                Compiled::Counted => look_at_function(&build.gates, line, harness)?,
                other => (other, build.detail.as_str()),
            };
            match word_exclusion(answer, detail) {
                None => floor += 1,
                Some(reason) => *excluded.entry(reason).or_insert(0) += 1,
            }
        }
    }
    Ok((floor, excluded))
}

/// What is known of how one file is built. Each part is read only if those
/// before it leave the answer open: `rattle/doc_claims` proves that the rest
/// changes nothing.
#[derive(Default)]
struct Build {
    cells: File,
    /// What the reason names, such as the condition of a file that has one.
    detail: String,
    gates: Rc<[FunctionGate]>,
}

impl Build {
    fn read(graph: &Graph, files: &mut RepoFiles, path: &str, harness: &Harness) -> Self {
        let mut build = Self::default();
        build.cells.rust_source = path.ends_with(".rs");
        if build.cells.rust_source {
            let missing = graph.missing_file_column;
            build.cells.columns_recorded = missing.is_none();
            build.detail = missing.unwrap_or_default().into();
        }
        if build.cells.columns_recorded {
            build.read_node(graph.file_node(path), harness);
        }
        if build.cells.target_run && !build.cells.gated {
            build.read_source(files, path);
        }
        build
    }

    fn read_node(&mut self, node: Option<&FileNode>, harness: &Harness) {
        let Some(node) = node else {
            return;
        };
        let (context, gate) = (node.target_context.as_str(), node.cfg_gate.as_str());
        self.cells.in_graph = true;
        self.cells.target_run = harness.contexts.contains(&context);
        self.cells.gated = harness.is_gated_by(gate);
        self.detail = match (self.cells.target_run, context) {
            (true, _) => gate.into(),
            (false, "") => "none".into(),
            (false, _) => context.into(),
        };
    }

    fn read_source(&mut self, files: &mut RepoFiles, path: &str) {
        let gates = match files.function_gates(path) {
            Ok(gates) => gates.map_err(|_| "source_parse_failed".to_string()),
            Err(e) => Err(format!("source_unreadable({})", e.0)),
        };
        self.cells.source_read = gates.is_ok();
        match gates {
            Ok(gates) => self.gates = gates,
            Err(why) => self.detail = why,
        }
    }
}

impl Harness {
    /// Whether `gate` is a build condition that the harness doesn't set itself.
    fn is_gated_by(&self, gate: &str) -> bool {
        !gate.is_empty() && gate != self.option
    }
}

/// Whether the function at `line` surely runs, and its build condition. The
/// gates are sorted by line.
fn look_at_function<'a>(
    gates: &'a [FunctionGate],
    line: u64,
    harness: &Harness,
) -> Result<(Compiled, &'a str), String> {
    let first = gates.partition_point(|it| it.line < line);
    let found = gates.get(first).filter(|it| it.line == line);
    let cells = found.map_or_else(Function::default, |it| Function {
        at_line: true,
        nested: it.nested,
        conditional: it.cfg_attr,
        gated: harness.is_gated_by(&it.gate),
    });
    Ok((cells.decide()?, found.map_or("", |it| it.gate.as_str())))
}

/// Why a function is not in the floor, or `None` if it is.
fn word_exclusion(answer: Compiled, detail: &str) -> Option<String> {
    Some(match answer {
        Compiled::Counted => return None,
        Compiled::NotRust => "not_rust_source".into(),
        Compiled::GraphTooOld => format!("graph_without_file_{detail}"),
        Compiled::FileUnknown => "file_not_in_graph".into(),
        Compiled::TargetNotRun => format!("target_not_run_by_harness({detail})"),
        Compiled::FileGated => format!("file_gated({detail})"),
        Compiled::SourceUnread => detail.into(),
        Compiled::NotAtLine => "not_at_graph_line".into(),
        Compiled::Nested => "nested_function".into(),
        Compiled::Conditional => "cfg_attr".into(),
        Compiled::Gated => format!("gated({detail})"),
    })
}

pub(super) fn variant_count(
    graph: &Graph,
    files: &mut RepoFiles,
    claim: &Claim,
) -> Result<Outcome, String> {
    let Some(claimed) = parse_expected(&claim.expected) else {
        return Ok(bad_expected(&claim.expected));
    };
    let (enum_node, mut evidence) = match single_enum(graph, claim)? {
        Ok(found) => found,
        Err(outcome) => return Ok(outcome),
    };
    let query = format!(
        "MATCH (e:Enum)-[:HasVariant_Enum_Variant]->(v:Variant) WHERE e.id = {} RETURN v.name \
         ORDER BY v.name",
        cypher_str(&enum_node.id)
    );
    let names = match graph.variants(&enum_node.id) {
        Ok(names) => names,
        Err(e) => return Ok(query_failed(&e, evidence)),
    };
    let declared = names.len() as u64;
    evidence.push(graph_evidence(&query, json!({ "variants": names })));
    let source = if enum_node.language == "rust" {
        match rust_gated_variants(files, &enum_node.id, enum_node.start_line, declared) {
            Ok((gated, location)) => {
                evidence.push(repo_evidence(
                    &location,
                    json!({ "variants": declared, "with_their_own_cfg": gated }),
                ));
                Source::Agrees { gated }
            }
            Err(why) => Source::Disagrees(why),
        }
    } else {
        Source::Unread(enum_node.language)
    };
    let (ruling, reason) = rule_on_variants(claimed, declared, &source)?;
    Ok(Outcome::of(ruling, reason, evidence))
}

/// The one enum that the claim's subject names, with the lookup's evidence, or
/// the outcome that ends the claim (empty subject, absent, ambiguous).
fn single_enum(
    graph: &Graph,
    claim: &Claim,
) -> Result<Result<(Candidate, Vec<Value>), Outcome>, String> {
    let subject = claim.subject.as_str();
    if name_of(subject, 0)? == Subject::Unnamed {
        return Ok(Err(unnamed()));
    }
    let mut found = match graph.lookup(subject, labels_of(&claim.kind)) {
        Ok(found) => found,
        Err(e) => return Ok(Err(query_failed(&e, Vec::new()))),
    };
    let matches = found.candidates.len();
    match (name_of(subject, matches)?, found.candidates.pop()) {
        (Subject::One, Some(only)) => Ok(Ok((only, found.evidence))),
        (Subject::Ambiguous, Some(last)) => {
            found.candidates.push(last);
            let reason = format!(
                "ambiguous_subject: {matches} enums match ({} distinct); name one, or a #[cfg] \
                 twin, by its id",
                found.distinct_items().len()
            );
            Ok(Err(Outcome::not_verifiable(reason, found.evidence)))
        }
        _ => absent(graph, subject, found.evidence).map(Err),
    }
}

/// What the source says of an enum of the graph.
enum Source {
    /// It declares as many variants, `gated` of them under their own `#[cfg]`:
    /// every build has all the others.
    Agrees {
        gated: u64,
    },
    Disagrees(String),
    /// Nothing reads the source of this language.
    Unread(String),
}

/// What a claimed count of variants gets, if `declared` are in the graph.
fn rule_on_variants(
    claimed: Claimed,
    declared: u64,
    source: &Source,
) -> Result<(Ruling, Option<String>), String> {
    let Claimed { at_least, number } = claimed;
    let ungated = match source {
        Source::Agrees { gated } => declared - gated,
        Source::Disagrees(_) | Source::Unread(_) => declared,
    };
    let shape = Shape {
        language_read: !matches!(source, Source::Unread(_)),
        source_agrees: matches!(source, Source::Agrees { .. }),
        at_least,
        below_in_every_build: ungated > number,
        above_in_every_build: number > ungated,
        below_declared: declared > number,
        above_declared: number > declared,
    };
    let ruling = shape.decide()?;
    let sign = if at_least { ">=" } else { "" };
    let range = format!("{ungated} ungated of {declared} declared, claimed {sign}{number}");
    let reason = match (ruling, source) {
        (Ruling::Supported, _) => None,
        (Ruling::Contradicted, _) => Some(format!("variant_count_differs: {range}")),
        (_, Source::Agrees { .. }) => Some(format!("build_dependent: {range}")),
        (_, Source::Disagrees(why)) => Some(why.clone()),
        (_, Source::Unread(language)) => Some(format!(
            "variant_completeness_not_established: '{language}' enums are not read from \
             source; the graph holds {declared}"
        )),
    };
    Ok((ruling, reason))
}

/// How many variants of the Rust enum at `line` of the enum's file carry their
/// own `#[cfg]`, once the source agrees with the graph on how many there are.
fn rust_gated_variants(
    files: &mut RepoFiles,
    enum_id: &str,
    line: u64,
    declared: u64,
) -> Result<(u64, String), String> {
    let file = file_of(enum_id);
    let location = format!("{file}:{line}");
    let shapes = files
        .enum_shapes(file)
        .map_err(|e| format!("source_unreadable: {}: {}", file, e.0))?
        .map_err(|e| format!("source_parse_failed: {e}"))?;
    let shape = shapes
        .iter()
        .find(|s| s.line == line)
        .ok_or_else(|| format!("source_changed_since_indexing: no enum at {location}"))?;
    if shape.variants as u64 != declared {
        return Err(format!(
            "graph_and_source_disagree: the source declares {} variants at {location}, the graph \
             holds {declared}",
            shape.variants
        ));
    }
    Ok((shape.gated_variants as u64, location))
}

#[cfg(test)]
#[path = "counts_tests.rs"]
mod tests;
