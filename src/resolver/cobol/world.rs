//! The programs of the graph, their labels, and the copied files whose labels they hold (ADR-0070).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use super::copies::Copy;
use super::LANGUAGE;
use crate::graph_store::{cypher_str, GraphStore};
use crate::language_provider::extract_file_prefix_or_self;
use crate::parser::cobol::{
    NameRules, KIND_ENTRY, KIND_FUNCTION, KIND_PARAGRAPH, KIND_PROGRAM, KIND_SECTION,
    LINKAGE_COMMON,
};

/// How many copies deep a file is followed, and how many copies one program is given. source: the tuning corpus has
/// 2 and 16 (ADR-0070); the bounds keep the time of files that copy each other in proportion to their number.
const DEEPEST_COPY: usize = 16;
const MOST_COPIES: usize = 4096;

/// A node that a statement can run, or that holds one.
pub(super) struct Place {
    pub(super) id: String,
    pub(super) name: String,
    kind: String,
    is_common: bool,
    pub(super) line: u64,
    pub(super) file: String,
    /// The place that holds this one: the section of a paragraph, the program of a section.
    pub(super) holder: Option<usize>,
    /// The nearest program that holds this one, itself for a program.
    pub(super) program: Option<usize>,
    /// Which label of its text it is, from 0.
    pub(super) order: usize,
}

impl Place {
    fn is_program(&self) -> bool {
        self.kind == KIND_PROGRAM || self.kind == KIND_FUNCTION
    }

    fn is_label(&self) -> bool {
        self.kind == KIND_SECTION || self.kind == KIND_PARAGRAPH
    }

    pub(super) fn is_section(&self) -> bool {
        self.kind == KIND_SECTION
    }

    pub(super) fn is_entry(&self) -> bool {
        self.kind == KIND_ENTRY
    }
}

/// A file as one program holds it.
pub(super) struct Copied {
    pub(super) file: String,
    pub(super) program: usize,
    /// Where the program copies it: the statements of the file before its first label run there.
    pub(super) place: usize,
    /// What `REPLACING` does to its names, the innermost copy first.
    rules: Vec<Rc<NameRules>>,
}

impl Copied {
    pub(super) fn renamed(&self, name: &str) -> String {
        let rules = self.rules.iter();
        rules.fold(name.to_string(), |name, rules| rules.renamed(&name))
    }
}

/// The text that labels stand in: a program without the ones it holds, or a file outside every program.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Text {
    Program(usize),
    File(String),
}

#[derive(Default)]
pub(super) struct World {
    pub(super) places: Vec<Place>,
    by_id: HashMap<String, usize>,
    /// The labels of each text, in order.
    texts: HashMap<Text, Vec<usize>>,
    /// The same, by name.
    named: HashMap<(Text, String), Vec<usize>>,
    /// What each place holds, in order: the paragraphs of a section, the programs of a program.
    held: HashMap<usize, Vec<usize>>,
    /// The files with labels or statements that the programs copy, by program and by file.
    copied: Vec<Copied>,
    copied_by: HashMap<usize, Vec<usize>>,
    copiers: HashMap<String, Vec<usize>>,
    /// The files that each program copies and the graph does not hold.
    missing: HashMap<usize, BTreeSet<String>>,
    /// The programs and entries that `CALL` names from any file, and the functions of the user.
    programs: HashMap<String, Vec<usize>>,
    functions: HashMap<String, Vec<usize>>,
}

/// A copy of a program that is still to be followed.
struct ToFollow {
    copy: Rc<Copy>,
    place: usize,
    rules: Vec<Rc<NameRules>>,
    /// The files that lead to it.
    through: Vec<String>,
}

impl World {
    /// `with_statements` are the files that hold a site.
    pub(super) fn load(
        store: &GraphStore,
        copies: Vec<Copy>,
        with_statements: &HashSet<String>,
    ) -> Result<Self, String> {
        let mut world = Self::default();
        world.load_places(store)?;
        world.follow_copies(copies, with_statements);
        Ok(world)
    }

    fn load_places(&mut self, store: &GraphStore) -> Result<(), String> {
        let query = format!(
            "MATCH (f:Function) WHERE f.language = {} \
             RETURN f.id, f.name, f.body_kind, f.linkage, f.start_line ORDER BY f.id",
            cypher_str(LANGUAGE)
        );
        for row in store.held_rows(&query, Vec::new())? {
            let Ok([id, name, kind, linkage, line]) = <[String; 5]>::try_from(row) else {
                continue;
            };
            self.by_id.insert(id.clone(), self.places.len());
            self.places.push(Place {
                file: extract_file_prefix_or_self(&id),
                id,
                name,
                kind,
                is_common: linkage == LINKAGE_COMMON,
                line: line.parse().unwrap_or(0),
                holder: None,
                program: None,
                order: 0,
            });
        }
        // The id of a place starts with that of its holder, which the order of the ids puts before it.
        for at in 0..self.places.len() {
            let holder = self.places[at]
                .id
                .rsplit_once("::")
                .map(|(it, _)| it.to_string());
            let holder = holder.and_then(|holder| self.around(&holder));
            let around = holder.and_then(|holder| self.places[holder].program);
            let place = &mut self.places[at];
            place.holder = holder;
            place.program = if place.is_program() { Some(at) } else { around };
        }
        let mut in_order: Vec<usize> = (0..self.places.len()).collect();
        in_order.sort_by_key(|at| (self.places[*at].line, *at));
        for at in in_order {
            self.keep_in_order(at);
        }
        Ok(())
    }

    fn keep_in_order(&mut self, at: usize) {
        let place = &self.places[at];
        if let Some(holder) = place.holder {
            self.held.entry(holder).or_default().push(at);
        }
        let name = place.name.clone();
        if place.is_label() {
            let text = self.text_of(at);
            let order = self.texts.entry(text.clone()).or_default();
            self.places[at].order = order.len();
            order.push(at);
            self.named.entry((text, name)).or_default().push(at);
        } else if place.kind == KIND_FUNCTION {
            self.functions.entry(name).or_default().push(at);
        } else if place.is_entry() || place.holder.is_none() {
            self.programs.entry(name).or_default().push(at);
        }
    }

    /// The place `id`, or the nearest one around it.
    pub(super) fn around(&self, id: &str) -> Option<usize> {
        let mut id = Some(id);
        while let Some(at) = id {
            if let Some(found) = self.by_id.get(at) {
                return Some(*found);
            }
            id = at.rsplit_once("::").map(|(around, _)| around);
        }
        None
    }

    pub(super) fn text_of(&self, label: usize) -> Text {
        let place = &self.places[label];
        let program = place.program.map(Text::Program);
        program.unwrap_or_else(|| Text::File(place.file.clone()))
    }

    /// The labels named `name` that `text` itself holds.
    pub(super) fn labels_named(&self, text: Text, name: &str) -> &[usize] {
        let found = self.named.get(&(text, name.to_string()));
        found.map_or(&[], Vec::as_slice)
    }

    pub(super) fn labels_of(&self, text: &Text) -> &[usize] {
        self.texts.get(text).map_or(&[], Vec::as_slice)
    }

    pub(super) fn held_by(&self, place: usize) -> impl Iterator<Item = usize> + '_ {
        self.held.get(&place).into_iter().flatten().copied()
    }

    pub(super) fn copied_by(&self, program: usize) -> impl Iterator<Item = &Copied> {
        let copied = self.copied_by.get(&program).into_iter().flatten();
        copied.map(|at| &self.copied[*at])
    }

    pub(super) fn copiers_of(&self, file: &str) -> impl Iterator<Item = &Copied> {
        let copiers = self.copiers.get(file).into_iter().flatten();
        copiers.map(|at| &self.copied[*at])
    }

    /// The files that `program` copies and the graph does not hold, one after the other.
    pub(super) fn missing_copies(&self, program: usize) -> Option<String> {
        let names = self.missing.get(&program)?.iter().map(String::as_str);
        Some(names.collect::<Vec<_>>().join(", "))
    }

    pub(super) fn functions_named(&self, name: &str) -> &[usize] {
        self.functions.get(name).map_or(&[], Vec::as_slice)
    }

    pub(super) fn programs_named(&self, name: &str) -> &[usize] {
        self.programs.get(name).map_or(&[], Vec::as_slice)
    }

    /// The program that `CALL name` names in `caller` before any program outside: one that it holds, or a `COMMON` one
    /// that a program around it holds. source: ISO/IEC 1989:2014, scope of program-names.
    pub(super) fn program_inside(&self, caller: usize, name: &str) -> Option<usize> {
        let mut around = Some(caller);
        while let Some(holder) = around {
            let mut inside = self.held_by(holder);
            let found = inside.find(|at| {
                let place = &self.places[*at];
                let is_seen = place.is_common || holder == caller;
                place.kind == KIND_PROGRAM && place.name == name && is_seen
            });
            if found.is_some() {
                return found;
            }
            let outer = self.places[holder].holder;
            around = outer.and_then(|outer| self.places[outer].program);
        }
        None
    }

    fn follow_copies(&mut self, copies: Vec<Copy>, with_statements: &HashSet<String>) {
        let mut in_files: HashMap<String, Vec<Rc<Copy>>> = HashMap::new();
        let mut in_programs: Vec<(usize, ToFollow)> = Vec::new();
        for copy in copies.into_iter().map(Rc::new) {
            let place = self.around(&copy.place);
            let program = place.and_then(|place| self.places[place].program);
            match place.zip(program) {
                Some((place, program)) => in_programs.push((
                    program,
                    ToFollow {
                        copy,
                        place,
                        rules: Vec::new(),
                        through: Vec::new(),
                    },
                )),
                None => {
                    let file = extract_file_prefix_or_self(&copy.place);
                    in_files.entry(file).or_default().push(copy);
                }
            }
        }
        let mut counts: HashMap<usize, usize> = HashMap::new();
        for (program, first) in in_programs {
            let mut to_follow = vec![first];
            while let Some(next) = to_follow.pop() {
                let count = counts.entry(program).or_default();
                *count += 1;
                if *count > MOST_COPIES {
                    break;
                }
                let Some(copied) = self.follow(program, next, &in_files, &mut to_follow) else {
                    continue;
                };
                let has_labels = self.texts.contains_key(&Text::File(copied.file.clone()));
                if has_labels || with_statements.contains(&copied.file) {
                    self.keep_copied(copied);
                }
            }
        }
    }

    /// What `program` copies by `next`, whose own copies go to `to_follow`; `None` when the graph lacks the file, or
    /// when following it leads nowhere new.
    fn follow(
        &mut self,
        program: usize,
        next: ToFollow,
        in_files: &HashMap<String, Vec<Rc<Copy>>>,
        to_follow: &mut Vec<ToFollow>,
    ) -> Option<Copied> {
        let ToFollow {
            copy,
            place,
            mut rules,
            mut through,
        } = next;
        let Some(file) = copy.file.clone() else {
            let missing = self.missing.entry(program).or_default();
            missing.insert(copy.path.clone());
            return None;
        };
        if through.contains(&file) || through.len() >= DEEPEST_COPY {
            return None;
        }
        rules.insert(0, Rc::new(copy.rules.clone()));
        through.push(file.clone());
        for inner in in_files.get(&file).into_iter().flatten() {
            to_follow.push(ToFollow {
                copy: inner.clone(),
                // A copy under a label of the file runs in that label.
                place: self.around(&inner.place).unwrap_or(place),
                rules: rules.clone(),
                through: through.clone(),
            });
        }
        Some(Copied {
            file,
            program,
            place,
            rules,
        })
    }

    fn keep_copied(&mut self, copied: Copied) {
        let at = self.copied.len();
        self.copied_by.entry(copied.program).or_default().push(at);
        let copiers = self.copiers.entry(copied.file.clone()).or_default();
        copiers.push(at);
        self.copied.push(copied);
    }
}
