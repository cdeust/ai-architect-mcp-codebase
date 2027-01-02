//! The first release of Java that has each part of its API. The table is that of Java 21, and a project may be compiled with
//! the API of an older one: there `ArrayList` has no `getFirst()`, and the call means the method of the project that Java 21
//! would pass over. So a part of the API that the release of the project may lack is *late*: it is a candidate, and none
//! that leaves an older one behind is certain.
use super::library::Library;
use super::members::{Candidate, Candidates};
use super::types::{ClassId, MethodId};
use super::world::World;
use crate::java_unit::CONSTRUCTOR;
use std::cell::Cell;
use std::collections::HashMap;

/// A release of Java. Zero stands for every one before 8.
pub(super) type Release = u8;

/// The releases that one type of the API and its parts come from: what has none is as old as its type.
#[derive(Debug, Default)]
pub(super) struct Ages {
    pub(super) born: Release,
    methods: HashMap<u32, Release>,
    fields: HashMap<u32, Release>,
    /// The supertypes that are older than the link to them.
    supertypes: Vec<(String, Release)>,
    /// The names of members that a later release does not have as they were, each with the last one that has.
    gone: HashMap<String, Release>,
}

impl Ages {
    /// Reads what `scripts/java_api/ApiTable.java` wrote of one type.
    pub(super) fn read(text: &str) -> Self {
        let mut found = Self::default();
        for it in text.split_ascii_whitespace() {
            let (place, age) = it.split_once('=').unwrap_or((&it[..1], &it[1..]));
            let (kind, place) = place.split_at(1);
            let Ok(age) = age.parse() else { continue };
            match (kind, place.parse()) {
                ("t", _) => found.born = age,
                ("m", Ok(index)) => drop(found.methods.insert(index, age)),
                ("f", Ok(index)) => drop(found.fields.insert(index, age)),
                ("^", _) => found.supertypes.push((place.to_owned(), age)),
                ("-", _) => drop(found.gone.insert(place.to_owned(), age)),
                _ => {}
            }
        }
        found
    }
}

thread_local! {
    /// The oldest release that may compile the file that this thread walks.
    static OLDEST: Cell<Release> = const { Cell::new(0) };
}

/// Walks a file that no older release than `oldest` compiles.
pub(super) fn with<T>(oldest: Release, walk: impl FnOnce() -> T) -> T {
    OLDEST.set(oldest);
    let found = walk();
    OLDEST.set(0);
    found
}

/// The release, where the one that compiles the file may be older. Zero: what comes from it is there.
fn late(from: Release) -> Release {
    if from > OLDEST.get() {
        from
    } else {
        0
    }
}

impl World<'_> {
    fn ages(&self, class: ClassId) -> Option<&Ages> {
        let index = (class.0 as usize).checked_sub(self.file_of.len())?;
        let library: &Library = self.library;
        Some(library.ages(index as u32))
    }

    /// The release that a type came with. Zero for one of the project.
    pub(super) fn born(&self, class: ClassId) -> Release {
        self.ages(class).map_or(0, |it| it.born)
    }

    /// The release that a method is late by, as a member of `class`.
    pub(super) fn late_method(&self, id: MethodId, class: ClassId) -> Release {
        let Some(ages) = self.ages(id.class) else {
            return 0;
        };
        let own = ages.methods.get(&id.index).unwrap_or(&ages.born);
        late((*own).max(self.linked(class, id.class)))
    }

    /// Whether the release of the project may lack this field, or have another one of its name.
    pub(super) fn is_late_field(&self, (of, index): (ClassId, usize), name: &str) -> bool {
        self.ages(of).is_some_and(|ages| {
            let own = ages.fields.get(&(index as u32)).unwrap_or(&ages.born);
            late(*own) > 0 || ages.is_gone(name)
        })
    }

    /// Whether the release of the project may lack the link from `class` to this supertype.
    pub(super) fn is_late_link(&self, class: ClassId, above: ClassId) -> bool {
        late(self.linked(class, above)) > 0
    }

    fn linked(&self, class: ClassId, above: ClassId) -> Release {
        let mut links = self.ancestry(class).late.iter();
        links.find(|it| it.0 == above).map_or(0, |it| it.1)
    }

    /// The supertypes that a type of the API has since a later release than both.
    pub(super) fn late_links(&self, class: ClassId) -> Vec<(ClassId, Release)> {
        let supertypes = self.ages(class).map_or(&[][..], |it| &it.supertypes);
        let all = supertypes.iter().filter_map(|(name, age)| {
            let found = self.library.find(name)?;
            Some((ClassId(self.file_of.len() as u32 + found), *age))
        });
        all.collect()
    }

    /// Doubts what was found in `class` when the release of the project may have there a member of the API that Java 21
    /// has no more.
    pub(super) fn doubt_gone(&self, class: ClassId, name: &str, found: &mut Candidates) {
        let all = self.ancestry(class).all.iter();
        let count = if name == CONSTRUCTOR { 1 } else { usize::MAX };
        let mut all = all.take(count).filter_map(|it| self.ages(it.0));
        if all.any(|it| it.is_gone(name)) {
            found.open = true;
            found.list.iter_mut().for_each(|it| it.may_be_hidden = true);
        }
    }

    /// Whether the release that compiles this file may lack a type that it came after.
    pub(super) fn is_late_type(&self, class: ClassId, file: u32) -> bool {
        self.born(class) > self.modules.oldest_release(file)
    }

    /// Whether an older release may bind a call to `b`, which `a`, found first, overrides or hides in Java 21. Then both
    /// are candidates: the older release has `b` alone.
    pub(super) fn is_later(&self, a: &Candidate, b: &Candidate) -> bool {
        a.late > b.late && (self.is_project(b.id.class) || a.result != b.result)
    }
}

impl Ages {
    fn is_gone(&self, name: &str) -> bool {
        self.gone.get(name).is_some_and(|last| late(last + 1) > 0)
    }
}
