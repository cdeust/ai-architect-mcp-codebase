//! What a statement runs (ADR-0070): the label it names, in the program that holds the statement, and the labels that
//! come with it, the paragraphs of a section and what stands between the two ends of `PERFORM A THRU B`.

use super::world::{Copied, Text, World};
use crate::ambiguity_policy::Evidence;
use crate::graph_store::callsite_reasons as reasons;

/// How many labels that a statement does not name are linked to it. source: the longest range of the tuning corpus
/// has 12 (ADR-0070); the bound keeps the edges of a file in proportion to its statements.
const MOST_IN_A_RANGE: usize = 512;

/// One row of the call sites.
pub(super) struct Site<'r> {
    pub(super) id: &'r str,
    pub(super) callee: &'r str,
    /// The section written after `OF`.
    pub(super) section: &'r str,
    /// The first label of a range of which `callee` is the last, `A` or `A OF S`.
    pub(super) start: &'r str,
    pub(super) verb: &'r str,
    pub(super) line: u64,
}

pub(super) struct Edge {
    pub(super) caller: usize,
    pub(super) target: usize,
    pub(super) evidence: Evidence,
}

/// Why a site is open: a reason of `callsite_reasons`, and its detail.
pub(super) type Open = (&'static str, String);

/// What a site runs. A site of a copied file can run another label in each program that copies it, so it has edges and
/// a reason at once when one of these programs has none.
#[derive(Default)]
pub(super) struct Answer {
    pub(super) edges: Vec<Edge>,
    pub(super) open: Option<Open>,
}

/// A site as one program sees it.
struct Seen<'w> {
    /// The place that runs the statement.
    caller: usize,
    text: Text,
    /// What the names become there.
    copied: Option<&'w Copied>,
}

impl World {
    pub(super) fn answer(&self, site: &Site) -> Answer {
        let mut answer = Answer::default();
        let all = self.seen_by(site);
        if all.is_empty() {
            let detail = "no program of the graph copies this file".to_string();
            answer.open = Some((reasons::REASON_NOT_FOUND, detail));
        }
        for seen in all {
            let caller = seen.caller;
            match self.targets(site, &seen) {
                Ok(targets) => {
                    let edges = targets.into_iter().map(|(target, evidence)| Edge {
                        caller,
                        target,
                        evidence,
                    });
                    answer.edges.extend(edges);
                }
                Err(open) => answer.open = Some(open),
            }
        }
        answer
    }

    /// The programs that hold the statement: the one around it, or those that copy its file.
    fn seen_by(&self, site: &Site) -> Vec<Seen<'_>> {
        let place = site
            .id
            .rsplit_once("::call@")
            .map_or("", |(place, _)| place);
        let around = self.around(place);
        let program = around.and_then(|at| self.places[at].program);
        if let Some((caller, program)) = around.zip(program) {
            return vec![Seen {
                caller,
                text: Text::Program(program),
                copied: None,
            }];
        }
        let file = around.map_or(place, |at| &self.places[at].file);
        let copiers = self.copiers_of(file).map(|copied| Seen {
            caller: around.unwrap_or(copied.place),
            text: Text::Program(copied.program),
            copied: Some(copied),
        });
        let mut all: Vec<Seen> = copiers.collect();
        if let Some(caller) = around.filter(|_| all.is_empty()) {
            all.push(Seen {
                caller,
                text: Text::File(file.to_string()),
                copied: None,
            });
        }
        all
    }

    fn targets(&self, site: &Site, seen: &Seen) -> Result<Vec<(usize, Evidence)>, Open> {
        match site.verb {
            "call" => self.program(site, seen).map(|found| vec![found]),
            "function" => {
                let all = self.functions_named(site.callee);
                self.one_of(all, seen).map(|found| vec![found])
            }
            "call_by_value" => {
                let detail = "program_name_in_a_value".to_string();
                Err((reasons::REASON_INDIRECT_CALL, detail))
            }
            "start" => {
                let first = self.started(site, seen)?;
                Ok(self.with_its_paragraphs((first, Evidence::SameFileUnique)))
            }
            "through" => {
                let (start, section) = site.start.split_once(" OF ").unwrap_or((site.start, ""));
                let start = self.label(start, section, seen);
                let end = self.label(site.callee, site.section, seen)?;
                Ok(self.range(start.ok().map(|(start, _)| start), end))
            }
            _ => {
                let found = self.label(site.callee, site.section, seen)?;
                Ok(self.with_its_paragraphs(found))
            }
        }
    }

    /// The label where a program or an `ENTRY` starts: the first one after the head of the program, the one around the
    /// `ENTRY`.
    fn started(&self, site: &Site, seen: &Seen) -> Result<usize, Open> {
        let labels = self.labels_named(seen.text.clone(), site.callee);
        let line = |at: &&usize| self.places[**at].line;
        let found = match self.places[seen.caller].is_entry() {
            true => labels.iter().rfind(|at| line(at) <= site.line),
            false => labels.iter().find(|at| line(at) >= site.line),
        };
        found.copied().ok_or_else(|| not_found(None))
    }

    /// The label `name` of `section` as the program of `seen` knows it: in its own text, then in what it copies.
    fn label(&self, name: &str, section: &str, seen: &Seen) -> Result<(usize, Evidence), Open> {
        // A label that stands in the same copied file has the same new name.
        if let Some(copied) = seen.copied {
            let own = self.labels_named(Text::File(copied.file.clone()), name);
            if let Ok(found) = self.chosen(own.to_vec(), section, seen) {
                return Ok((found, Evidence::SameFileUnique));
            }
        }
        let renamed = |name: &str| seen.copied.map_or(name.to_string(), |it| it.renamed(name));
        let (name, section) = (renamed(name), renamed(section));
        let own = self.labels_named(seen.text.clone(), &name).to_vec();
        if !own.is_empty() {
            let found = self.chosen(own, &section, seen)?;
            return Ok((found, Evidence::SameFileUnique));
        }
        let Text::Program(program) = seen.text else {
            return Err(not_found(None));
        };
        match self.copied_labels(program, &name, &section).as_slice() {
            [] => Err(not_found(self.missing_copies(program))),
            [only] => Ok((*only, Evidence::ImportMatch)),
            several => Err((reasons::REASON_AMBIGUOUS, several.len().to_string())),
        }
    }

    /// The labels that `program` copies and that have this name there.
    fn copied_labels(&self, program: usize, name: &str, section: &str) -> Vec<usize> {
        let mut found = Vec::new();
        for copied in self.copied_by(program) {
            let labels = self.labels_of(&Text::File(copied.file.clone())).iter();
            let is_it = |at: &&usize| {
                copied.renamed(&self.places[**at].name) == name
                    && (section.is_empty() || self.copied_section(copied, **at) == section)
            };
            found.extend(labels.filter(is_it).copied());
        }
        found.sort_unstable();
        found.dedup();
        found
    }

    /// The section of a copied label: the one of its file, else the one that copies the file.
    fn copied_section(&self, copied: &Copied, label: usize) -> String {
        let own = self.section_of(label).map(|name| copied.renamed(name));
        own.or_else(|| self.section_of(copied.place).map(str::to_string))
            .unwrap_or_default()
    }

    /// The one label that a name means among `labels`: the one of `section` when it is written, else the one of the
    /// section around the statement. source: ISO/IEC 1989:2014, qualification of a paragraph-name.
    fn chosen(&self, mut labels: Vec<usize>, section: &str, seen: &Seen) -> Result<usize, Open> {
        if !section.is_empty() {
            labels.retain(|at| self.section_of(*at) == Some(section));
        }
        if labels.len() > 1 {
            let near = self.section_of(seen.caller);
            let is_near = |at: &&usize| self.section_of(**at) == near;
            let mut around = labels.iter().filter(is_near);
            if let (Some(only), None) = (around.next(), around.next()) {
                return Ok(*only);
            }
        }
        match labels.as_slice() {
            [] => Err(not_found(None)),
            [only] => Ok(*only),
            several => Err((reasons::REASON_AMBIGUOUS, several.len().to_string())),
        }
    }

    /// The name of the section that holds a paragraph, or of the section itself.
    fn section_of(&self, place: usize) -> Option<&str> {
        let holder = self.places[place].holder;
        let mut around = [Some(place), holder].into_iter().flatten();
        let section = around.find(|at| self.places[*at].is_section());
        section.map(|at| self.places[at].name.as_str())
    }

    fn with_its_paragraphs(&self, (label, evidence): (usize, Evidence)) -> Vec<(usize, Evidence)> {
        let mut all = vec![(label, evidence)];
        if self.places[label].is_section() {
            let paragraphs = self.held_by(label).take(MOST_IN_A_RANGE);
            all.extend(paragraphs.map(|at| (at, Evidence::RunThrough)));
        }
        all
    }

    /// The labels that stand after `start` up to `end`, which is one of them. The site of the start has its own edges.
    fn range(&self, start: Option<usize>, end: (usize, Evidence)) -> Vec<(usize, Evidence)> {
        let mut all = self.with_its_paragraphs(end);
        let text = self.text_of(end.0);
        if let Some(start) = start.filter(|start| self.text_of(*start) == text) {
            let (first, last) = (self.places[start].order + 1, self.places[end.0].order);
            let between = self.labels_of(&text).get(first..last).unwrap_or(&[]);
            let between = between.iter().take(MOST_IN_A_RANGE);
            all.extend(between.map(|at| (*at, Evidence::RunThrough)));
        }
        all
    }

    /// The program that `CALL 'NAME'` runs: one that the caller holds, else the one of that name in the repository.
    fn program(&self, site: &Site, seen: &Seen) -> Result<(usize, Evidence), Open> {
        if let Text::Program(caller) = seen.text {
            if let Some(inside) = self.program_inside(caller, site.callee) {
                return Ok((inside, Evidence::SameFileUnique));
            }
        }
        self.one_of(self.programs_named(site.callee), seen)
    }

    /// The only one of `all`, or the only one that stands in the file of the caller.
    fn one_of(&self, all: &[usize], seen: &Seen) -> Result<(usize, Evidence), Open> {
        if let [only] = all {
            return Ok((*only, Evidence::UniqueGlobal));
        }
        let file = &self.places[seen.caller].file;
        let mut here = all.iter().filter(|at| self.places[**at].file == *file);
        match (here.next(), here.next()) {
            (Some(only), None) => Ok((*only, Evidence::SameFileUnique)),
            _ if all.is_empty() => Err((reasons::REASON_UNKNOWN_CALLEE, String::new())),
            _ => Err((reasons::REASON_AMBIGUOUS, all.len().to_string())),
        }
    }
}

fn not_found(missing_copies: Option<String>) -> Open {
    let detail = missing_copies.map(|names| format!("copied files not in the graph: {names}"));
    (reasons::REASON_NOT_FOUND, detail.unwrap_or_default())
}
