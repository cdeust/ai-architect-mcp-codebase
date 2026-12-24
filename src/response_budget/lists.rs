//! Several lists of one answer, paged as one sequence.
//!
//! An answer with several lists used to page the first one and cut the others. Here `offset` counts entries over
//! all the lists, in the order they are given, so the pages together hold every entry of every list.

use super::bound_values_paged;
use serde_json::{json, Value};

/// The part of each list that falls on one page.
pub struct ListsPage {
    lists: Vec<PagedList>,
    pub offset: u64,
    pub total_count: usize,
    pub next_offset: Option<u64>,
}

struct PagedList {
    name: &'static str,
    items: Vec<Value>,
    total: usize,
}

impl ListsPage {
    /// precondition: each list is in the same total order on every call (see `BoundedPage`).
    /// postcondition: the items on this page serialize to `char_budget` characters at most, or to one item.
    pub fn of(
        lists: Vec<(&'static str, Vec<Value>)>,
        offset: u64,
        char_budget: usize,
    ) -> Result<Self, String> {
        let mut paged = Vec::with_capacity(lists.len());
        let mut entries = Vec::new();
        for (name, items) in lists {
            paged.push(PagedList {
                name,
                items: Vec::new(),
                total: items.len(),
            });
            entries.extend(items);
        }
        let ends = paged.iter().scan(0, |end, list| {
            *end += list.total;
            Some(*end)
        });
        let ends: Vec<usize> = ends.collect();
        let page = bound_values_paged(entries, offset, char_budget)?;
        for (index, item) in page.items.into_iter().enumerate() {
            // An item is on the page, so `offset` is an index of the list.
            let at = offset as usize + index;
            let list = ends.partition_point(|end| *end <= at);
            paged[list].items.push(item);
        }
        Ok(ListsPage {
            lists: paged,
            offset,
            total_count: page.total_count,
            next_offset: page.next_offset,
        })
    }

    /// The entries of `name` on this page.
    pub fn items(&self, name: &str) -> &[Value] {
        self.list(name).map_or(&[], |list| &list.items)
    }

    /// The entries of `name` on all the pages.
    pub fn total(&self, name: &str) -> usize {
        self.list(name).map_or(0, |list| list.total)
    }

    fn list(&self, name: &str) -> Option<&PagedList> {
        self.lists.iter().find(|list| list.name == name)
    }

    /// The fields that lead to the next page.
    pub fn write_cursor(&self, out: &mut Value) {
        let order: Vec<&str> = self.lists.iter().map(|list| list.name).collect();
        let cursor = Cursor {
            order: &order,
            offset: self.offset,
            total_count: self.total_count,
            next_offset: self.next_offset,
        };
        cursor.write(out);
    }
}

struct Cursor<'a> {
    order: &'a [&'a str],
    offset: u64,
    total_count: usize,
    next_offset: Option<u64>,
}

impl Cursor<'_> {
    fn write(&self, out: &mut Value) {
        out["offset"] = json!(self.offset);
        out["total_count"] = json!(self.total_count);
        out["truncated"] = json!(self.next_offset.is_some());
        out["paged_lists"] = json!(self.order);
        if let Some(next) = self.next_offset {
            out["next_offset"] = json!(next);
        }
    }
}

/// Leaves in `answer` the part of each list that falls on the page, and writes the cursor. A list is named by its
/// path in the answer, `report.findings` for example. The lists are in the same order on every call.
///
/// postcondition: the whole answer, with its other fields and its cursor, serializes to `char_budget` characters at
/// most, unless the page holds one item. So this is the last thing done to an answer.
pub fn page_answer(
    answer: &mut Value,
    lists: &[&'static str],
    offset: u64,
    char_budget: usize,
) -> Result<(), String> {
    let mut whole = Vec::with_capacity(lists.len());
    for name in lists {
        let list = at_path(answer, name).and_then(Value::as_array_mut);
        whole.push((*name, list.map(std::mem::take).unwrap_or_default()));
    }
    let total_count = whole.iter().map(|(_, items)| items.len()).sum();
    let longest = Cursor {
        order: lists,
        offset,
        total_count,
        // The next page starts inside the lists.
        next_offset: Some(total_count as u64),
    };
    let mut around = answer.clone();
    longest.write(&mut around);
    let room = char_budget.saturating_sub(around.to_string().len());
    let page = ListsPage::of(whole, offset, room)?;
    for name in lists {
        if let Some(list) = at_path(answer, name) {
            *list = json!(page.items(name));
        }
    }
    page.write_cursor(answer);
    Ok(())
}

fn at_path<'a>(answer: &'a mut Value, path: &str) -> Option<&'a mut Value> {
    path.split('.').try_fold(answer, |at, key| at.get_mut(key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pages_of_an_answer_together_hold_its_lists() {
        let whole = json!({ "ok": true, "report": {
            "flags": (0..1_000).collect::<Vec<_>>(), "notes": ["a", "b"], "n": 3,
        }});
        let (mut flags, mut notes) = (Vec::new(), Vec::new());
        let mut offset = Some(0);
        while let Some(at) = offset {
            let mut answer = whole.clone();
            page_answer(&mut answer, &["report.flags", "report.notes"], at, 300).unwrap();
            assert_eq!(answer["report"]["n"], 3);
            assert_eq!(answer["total_count"], 1_002);
            assert!(answer.to_string().len() <= 300, "{answer}");
            flags.extend(answer["report"]["flags"].as_array().unwrap().clone());
            notes.extend(answer["report"]["notes"].as_array().unwrap().clone());
            offset = answer["next_offset"].as_u64();
        }
        assert_eq!(json!(flags), whole["report"]["flags"]);
        assert_eq!(json!(notes), whole["report"]["notes"]);
        // An offset is the caller's: the largest that JSON gives is past the end, and no sum with it wraps.
        let mut past = whole.clone();
        page_answer(&mut past, &["report.flags"], u64::MAX, 300).unwrap();
        assert_eq!(past["report"]["flags"], json!([]));
        assert!(past.get("next_offset").is_none(), "{past}");
    }

    #[test]
    fn the_pages_together_hold_every_entry_of_every_list() {
        let list = |name: &str, n: usize| (0..n).map(|i| json!(format!("{name}{i}"))).collect();
        let lists = || {
            vec![
                ("a", list("a", 1_000)),
                ("none", vec![]),
                ("b", list("b", 7)),
                ("c", list("c", 3_000)),
            ]
        };
        let mut seen = [
            ("a", vec![]),
            ("none", vec![]),
            ("b", vec![]),
            ("c", vec![]),
        ];
        let mut offset = Some(0);
        while let Some(at) = offset {
            let page = ListsPage::of(lists(), at, 500).unwrap();
            for (name, items) in &mut seen {
                items.extend(page.items(name).to_vec());
            }
            assert_eq!((page.total("b"), page.total_count), (7, 4_007));
            let mut out = json!({});
            page.write_cursor(&mut out);
            assert_eq!(out["truncated"], page.next_offset.is_some());
            assert_eq!(out["paged_lists"], json!(["a", "none", "b", "c"]));
            offset = page.next_offset;
        }
        assert_eq!(seen.to_vec(), lists());
        let past = ListsPage::of(lists(), 9_999, 500).unwrap();
        assert_eq!((past.items("c").len(), past.next_offset), (0, None));
        assert_eq!((past.total("unknown"), past.items("unknown").len()), (0, 0));
    }
}
